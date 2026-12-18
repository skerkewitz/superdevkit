//! superdevkit studio's server: a small web server on 127.0.0.1 that serves the studio's pages
//! (`studio/`, a React app) and a REST API on the files of one project folder, the folder with the
//! `superdevkit.toml` it was started in. It never reaches above that folder (paths.rs), and only the
//! page it opened may talk to it (guard.rs). It builds and runs the game with the kit's command
//! (jobs.rs), serves the web build under /game/, converts sound effects for the BRR Lab (sound.rs)
//! levels for the Map Lab (maps.rs) and checks the asset files for the Game view (game.rs) and lists the assets for the asset view (assets.rs). README.md says how to run it.

pub mod api;
pub mod assets;
pub mod game;
pub mod guard;
pub mod jobs;
pub mod maps;
pub mod paths;
pub mod explorer;
pub mod pixels;
pub mod sound;
pub mod watch;

use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::http::StatusCode;
use axum::routing::{get, post};
use tokio::sync::broadcast;
use tower_http::services::{ServeDir, ServeFile};

pub use paths::Project;

/// A server-sent event for the open pages: its name and its data as JSON.
#[derive(Clone, Debug)]
pub struct ServerEvent {
    pub name: &'static str,
    pub data: String,
}

impl ServerEvent {
    pub fn new(name: &'static str, data: &impl serde::Serialize) -> ServerEvent {
        ServerEvent { name, data: serde_json::to_string(data).expect("data as JSON") }
    }
}

/// What the handlers share.
#[derive(Clone)]
pub struct AppState {
    pub project: Arc<Project>,
    /// the secret of the address the server printed (guard.rs)
    pub token: Arc<str>,
    /// the port the server listens on, for the check of `Host`
    pub port: u16,
    /// what the open pages are told: the paths that changed on disk (watch.rs), the jobs (jobs.rs)
    pub events: broadcast::Sender<ServerEvent>,
    /// building and running the game
    pub jobs: Arc<jobs::Jobs>,
    /// whether `Host` and `Origin` are checked (guard.rs); off, the token alone guards the API
    pub check_host: bool,
    /// the samples the BRR Lab converted (sound.rs)
    pub conversions: Arc<sound::Conversions>,
}

impl AppState {
    /// The state of a server; `superdevkit` is the kit's command (jobs::find_command).
    pub fn new(project: Project, token: String, port: u16, superdevkit: Option<PathBuf>) -> AppState {
        // (a job prints quickly: room for its lines until a page has read them)
        let events = broadcast::channel(1024).0;
        let jobs = Arc::new(jobs::Jobs::new(superdevkit, project.root(), events.clone()));
        AppState {
            project: Arc::new(project),
            token: token.into(),
            port,
            events,
            jobs,
            check_host: true,
            conversions: Arc::default(),
        }
    }
}

/// The largest file the API takes (a picture, a song).
const MAX_BODY: usize = 64 * 1024 * 1024;

/// The server's routes: the API, and the studio's pages from `web` (the folder Vite builds, with
/// index.html for every other path, as an app with its own routes needs).
pub fn app(state: AppState, web: Option<PathBuf>) -> Router {
    let api = Router::new()
        .route("/project", get(api::project))
        .route("/dirs", get(api::list_root))
        .route("/dirs/{*path}", get(api::list).post(api::make_dir))
        .route("/files/{*path}", get(api::read_file).put(api::write_file))
        .route("/entries/{*path}", axum::routing::delete(api::delete))
        .route("/move", post(api::rename))
        .route("/events", get(api::events))
        .route("/jobs", get(api::current_job).post(api::start_job))
        .route("/jobs/stop", post(api::stop_job))
        .route("/sfx/sample", post(sound::sample))
        .route("/sfx/check", post(sound::check))
        .route("/map/looks", post(maps::looks))
        .route("/map/files", get(maps::files))
        .route("/map/picture", get(maps::picture))
        .route("/game/check", post(game::check_files))
        .route("/pixels/files", get(pixels::files))
        .route("/assets", get(assets::list))
        .route("/explorer", get(explorer::overview))
        .route("/explorer/function", get(explorer::function))
        .fallback(|| async { (StatusCode::NOT_FOUND, axum::Json(serde_json::json!({ "error": "no such request" }))) });
    let router = Router::new()
        .nest("/api", api)
        .route("/game", get(|| async { axum::response::Redirect::permanent("/game/") }))
        .route("/game/", get(api::game_index))
        .route("/game/{*path}", get(api::game_file));
    let router = match web {
        Some(dir) => {
            let index = dir.join("index.html");
            router.fallback_service(ServeDir::new(dir).fallback(ServeFile::new(index)))
        }
        None => router.fallback(|| async {
            (StatusCode::NOT_FOUND, "The studio's pages are not built: npm run build in studio/ (studio/README.md).\n")
        }),
    };
    router
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .layer(axum::middleware::from_fn_with_state(state.clone(), guard::check))
        .with_state(state)
}

/// How the studio is started.
pub struct Config {
    pub project: PathBuf,
    /// the folder with the built pages, None for the API alone
    pub web: Option<PathBuf>,
    /// 0 for any free port
    pub port: u16,
    /// ask the files every second instead of being told of changes (watch.rs)
    pub poll: bool,
    /// check `Host` and `Origin` (guard.rs); off for a browser that reaches the port through a
    /// tunnel or proxy under another address
    pub check_host: bool,
    /// the kit's `superdevkit` command, None if none was found (jobs::find_command)
    pub superdevkit: Option<PathBuf>,
}

/// A server, bound and ready: its address with the token, and the future that serves until the process ends.
pub struct Studio {
    pub url: String,
    listener: tokio::net::TcpListener,
    router: Router,
    _watcher: Box<dyn notify::Watcher + Send>,
}

impl Studio {
    /// Opens the project and binds the port.
    pub async fn bind(config: Config) -> Result<Studio, String> {
        let project = Project::open(&config.project)?;
        let listener = tokio::net::TcpListener::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, config.port)))
            .await
            .map_err(|e| format!("port {}: {e}", config.port))?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let token = guard::new_token();
        let url = format!("http://127.0.0.1:{port}/?token={token}");
        let mut state = AppState::new(project, token, port, config.superdevkit);
        state.check_host = config.check_host;
        let watcher = watch::start(state.project.clone(), state.events.clone(), config.poll)
            .map_err(|e| format!("watching {}: {e}", state.project.root().display()))?;
        let router = app(state, config.web);
        Ok(Studio { url, listener, router, _watcher: watcher })
    }

    /// Serves until the process ends.
    pub async fn serve(self) -> std::io::Result<()> {
        axum::serve(self.listener, self.router).await
    }
}
