//! The REST API on the project's files. Paths are relative to the project folder, with `/` between
//! the names (paths.rs says which are allowed):
//!
//! | Request | Does |
//! | --- | --- |
//! | `GET /api/project` | `{"name", "folder", "desktop", "superdevkit", "sfx"}`: the project's name, its folder's, the desktop target, whether the game can be built, the sound effects' file |
//! | `GET /api/dirs` and `GET /api/dirs/<path>` | the folder's entries, `[{"name", "dir", "size"}]`, folders first |
//! | `POST /api/dirs/<path>` | makes the folder (its parent must exist) |
//! | `GET /api/files/<path>` | the file's bytes |
//! | `PUT /api/files/<path>` | writes the body as the file, in one step (a new file, or over an old one) |
//! | `DELETE /api/entries/<path>` | removes the file, or the folder with all it holds |
//! | `POST /api/move` | `{"from", "to"}`: renames or moves; nothing may be at `to` |
//! | `GET /api/events` | server-sent events: `change`, with the paths that changed on disk; `job-start`, `job-line`, `job-end` |
//! | `GET /api/jobs` | the current or last job (jobs.rs), with its output; `null` before the first |
//! | `POST /api/jobs` | `{"command", "target", "debug"}`: starts `superdevkit build|run TARGET`; 409 while one runs |
//! | `POST /api/jobs/stop` | stops the running job and what it started; 404 if none runs |
//! | `POST /api/sfx/sample`, `POST /api/sfx/check` | the BRR Lab's conversions (sound.rs) |
//! | `GET /game/<path>` | the project's web build, `build/web` (no token: a page loads its own files) |
//!
//! An error answers with `{"error": "..."}` and 400 (a path that is no path), 403 (outside the
//! project), 404, 409 (something is already there) or 500.

use std::convert::Infallible;
use std::io::Write;
use std::time::Duration;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{StatusCode, header};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use futures_util::Stream;
use serde::{Deserialize, Serialize};
use tokio_stream::StreamExt;
use tokio_stream::wrappers::BroadcastStream;

use crate::jobs::{JobError, JobInfo, JobRequest};
use crate::paths::{PathError, is_hidden};
use crate::{AppState, ServerEvent};

/// An error of the API, as its answer.
pub struct ApiError(PathError);

impl From<PathError> for ApiError {
    fn from(e: PathError) -> Self {
        ApiError(e)
    }
}

impl From<std::io::Error> for ApiError {
    fn from(e: std::io::Error) -> Self {
        ApiError(e.into())
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = match self.0 {
            PathError::Invalid(_) | PathError::Root => StatusCode::BAD_REQUEST,
            PathError::Outside => StatusCode::FORBIDDEN,
            PathError::NotFound => StatusCode::NOT_FOUND,
            PathError::Exists => StatusCode::CONFLICT,
            PathError::Io(_) => StatusCode::INTERNAL_SERVER_ERROR,
        };
        (status, Json(serde_json::json!({ "error": self.0.to_string() }))).into_response()
    }
}

type Result<T> = std::result::Result<T, ApiError>;

#[derive(Serialize)]
pub struct ProjectInfo {
    name: String,
    folder: String,
    /// this machine's desktop target, linux or win64
    desktop: &'static str,
    /// whether the kit's command was found, so that the game can be built
    superdevkit: bool,
    /// the sound effects' file (`[sound] sfx`), for the BRR Lab
    sfx: Option<String>,
}

pub async fn project(State(state): State<AppState>) -> Json<ProjectInfo> {
    Json(ProjectInfo {
        name: state.project.name(),
        folder: state.project.folder_name(),
        desktop: crate::jobs::desktop_target(),
        superdevkit: state.jobs.has_command(),
        sfx: state.project.sfx_file(),
    })
}

#[derive(Serialize)]
pub struct Entry {
    name: String,
    dir: bool,
    size: u64,
}

pub async fn list_root(state: State<AppState>) -> Result<Json<Vec<Entry>>> {
    list(state, Path(String::new())).await
}

pub async fn list(State(state): State<AppState>, Path(rel): Path<String>) -> Result<Json<Vec<Entry>>> {
    let dir = state.project.existing(&rel)?;
    if !dir.real.is_dir() {
        return Err(PathError::Invalid("a file, not a folder".into()).into());
    }
    let mut entries = Vec::new();
    for item in std::fs::read_dir(&dir.real)? {
        let item = item?;
        if is_hidden(&item.path(), state.project.root()) {
            continue;
        }
        // (a link counts as what it leads to; a broken one as a file of size 0)
        let meta = std::fs::metadata(item.path()).ok();
        entries.push(Entry {
            name: item.file_name().to_string_lossy().into_owned(),
            dir: meta.as_ref().is_some_and(|m| m.is_dir()),
            size: meta.as_ref().filter(|m| m.is_file()).map_or(0, |m| m.len()),
        });
    }
    entries.sort_by(|a, b| b.dir.cmp(&a.dir).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    Ok(Json(entries))
}

pub async fn make_dir(State(state): State<AppState>, Path(rel): Path<String>) -> Result<StatusCode> {
    let path = state.project.new_entry(&rel)?;
    std::fs::create_dir(path)?;
    Ok(StatusCode::CREATED)
}

pub async fn read_file(State(state): State<AppState>, Path(rel): Path<String>) -> Result<Response> {
    let file = state.project.existing(&rel)?;
    if file.real.is_dir() {
        return Err(PathError::Invalid("a folder, not a file".into()).into());
    }
    let bytes = std::fs::read(&file.real)?;
    Ok(([(header::CONTENT_TYPE, content_type(&rel)), (header::CACHE_CONTROL, "no-store")], bytes).into_response())
}

pub async fn write_file(State(state): State<AppState>, Path(rel): Path<String>, body: Bytes) -> Result<StatusCode> {
    // an old file is written where its link leads; a new one is made
    let (target, status) = match state.project.existing(&rel) {
        Ok(file) if file.real.is_dir() => return Err(PathError::Invalid("a folder, not a file".into()).into()),
        Ok(file) => (file.real, StatusCode::NO_CONTENT),
        Err(PathError::NotFound) => (state.project.new_entry(&rel)?, StatusCode::CREATED),
        Err(e) => return Err(e.into()),
    };
    write_atomically(&target, &body)?;
    Ok(status)
}

/// Writes a file in one step: into a new file beside it, then renamed over it, so that the build or an
/// agent never reads half a file.
fn write_atomically(target: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    let folder = target.parent().expect("a file in the project has a folder");
    let name = target.file_name().expect("a file has a name").to_string_lossy();
    let temp = folder.join(format!(".{name}.{}{TEMP_SUFFIX}", &crate::guard::new_token()[..8]));
    let result = (|| {
        let mut file = std::fs::File::create(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        std::fs::rename(&temp, target)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result
}

/// The end of the name of a file being written (the watcher leaves these out).
pub const TEMP_SUFFIX: &str = ".studio-tmp";

pub async fn delete(State(state): State<AppState>, Path(rel): Path<String>) -> Result<StatusCode> {
    let entry = state.project.existing(&rel)?;
    if entry.is_root(&state.project) {
        return Err(PathError::Root.into());
    }
    // a link is removed itself, not what it leads to
    let meta = entry.path.symlink_metadata()?;
    if meta.is_dir() {
        std::fs::remove_dir_all(&entry.path)?;
    } else {
        std::fs::remove_file(&entry.path)?;
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
pub struct Move {
    from: String,
    to: String,
}

pub async fn rename(State(state): State<AppState>, Json(m): Json<Move>) -> Result<StatusCode> {
    let from = state.project.existing(&m.from)?;
    if from.is_root(&state.project) {
        return Err(PathError::Root.into());
    }
    let to = state.project.new_entry(&m.to)?;
    if from.real.is_dir() && to.starts_with(&from.real) {
        return Err(PathError::Invalid("a folder cannot go into itself".into()).into());
    }
    std::fs::rename(&from.path, &to)?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn events(State(state): State<AppState>) -> Sse<impl Stream<Item = std::result::Result<Event, Infallible>>> {
    let stream = BroadcastStream::new(state.events.subscribe()).map(|event| {
        // a reader that fell behind lost events: `lost` tells it to read the files and the job again
        let event = event.unwrap_or_else(|_| ServerEvent::new("lost", &serde_json::Value::Null));
        Ok(Event::default().event(event.name).data(event.data))
    });
    Sse::new(stream).keep_alive(KeepAlive::new().interval(Duration::from_secs(15)))
}

pub async fn current_job(State(state): State<AppState>) -> Json<Option<JobInfo>> {
    Json(state.jobs.current())
}

pub async fn start_job(State(state): State<AppState>, Json(request): Json<JobRequest>) -> Response {
    match state.jobs.start(&request) {
        Ok(job) => (StatusCode::ACCEPTED, Json(job)).into_response(),
        Err(e) => {
            let (status, why) = match e {
                JobError::Invalid(why) => (StatusCode::BAD_REQUEST, why),
                JobError::Busy => (StatusCode::CONFLICT, "a job is running: stop it first".to_string()),
                JobError::NoCommand(why) => (StatusCode::SERVICE_UNAVAILABLE, why),
            };
            (status, Json(serde_json::json!({ "error": why }))).into_response()
        }
    }
}

pub async fn stop_job(State(state): State<AppState>) -> Result<StatusCode> {
    if state.jobs.stop() { Ok(StatusCode::NO_CONTENT) } else { Err(PathError::NotFound.into()) }
}

/// The web build's page.
pub async fn game_index(state: State<AppState>) -> Result<Response> {
    game_file(state, Path(String::from("index.html"))).await
}

/// A file of the web build, `build/web/<path>`, never cached: a new build is there with a reload.
pub async fn game_file(State(state): State<AppState>, Path(rel): Path<String>) -> Result<Response> {
    let file = state.project.existing(&format!("{GAME}/{rel}")).map_err(|e| match e {
        PathError::NotFound if rel == "index.html" => PathError::Io("no web build yet: build web first".into()),
        e => e,
    })?;
    if file.real.is_dir() {
        return Err(PathError::NotFound.into());
    }
    let bytes = std::fs::read(&file.real)?;
    Ok(([(header::CONTENT_TYPE, content_type(&rel)), (header::CACHE_CONTROL, "no-store")], bytes).into_response())
}

/// Where the web build is, in the project.
const GAME: &str = "build/web";

/// The type a file is served with, by its extension.
fn content_type(rel: &str) -> &'static str {
    let ext = rel.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "c" | "h" | "s" | "inc" | "txt" | "md" | "toml" | "cfg" | "ld" => "text/plain; charset=utf-8",
        "json" => "application/json",
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "png" => "image/png",
        "gif" => "image/gif",
        "jpg" | "jpeg" => "image/jpeg",
        "svg" => "image/svg+xml",
        "bmp" => "image/bmp",
        "webp" => "image/webp",
        "wav" => "audio/wav",
        "wasm" => "application/wasm",
        "data" => "application/octet-stream",
        _ => "application/octet-stream",
    }
}
