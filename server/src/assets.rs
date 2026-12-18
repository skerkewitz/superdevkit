//! The asset view's list (ADR-6HJ8MJZV): every asset of the project with the assets it names,
//! which the page shows as "uses" and, read the other way, as "used by". The asset files and the level files
//! are read by the kit's asset compiler (the crate superdevkit-game, `assets`), which knows where a file names
//! another; the server adds what `superdevkit.toml` and the folder have besides: the pictures, the songs, the
//! sound effects' file and Aseprite's files.
//!
//! | Request | Does |
//! | --- | --- |
//! | `GET /api/assets` | `{"folders", "assets": [{"kind", "name", "path", "uses", "picture", "cell"}]}`: the folders of `[assets]`, where a new asset file goes, and every asset |

use std::path::PathBuf;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use superdevkit_game::{Input, LevelFile, Other};

use crate::AppState;
use crate::pixels::{is_aseprite, walk};
use crate::sound::refuse;

#[derive(Serialize, Debug)]
pub struct AssetAnswer {
    kind: &'static str,
    name: String,
    path: String,
    uses: Vec<String>,
    picture: Option<String>,
    cell: Option<u32>,
}

#[derive(Serialize, Debug)]
pub struct AssetsAnswer {
    folders: Vec<String>,
    assets: Vec<AssetAnswer>,
}

pub async fn list(State(state): State<AppState>) -> Response {
    let work = tokio::task::spawn_blocking(move || answer(&state));
    match work.await {
        Ok(a) => Json(a).into_response(),
        Err(e) => refuse(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

fn answer(state: &AppState) -> AssetsAnswer {
    let project = &state.project;
    let root = project.root().to_path_buf();
    let folders = project.asset_folders();
    let maps: Vec<LevelFile> = project.map_files().into_iter().map(|(file, name)| LevelFile { file, name }).collect();
    let library: Option<PathBuf> =
        project.kit_folder().or_else(|| state.jobs.installation()).map(|home| home.join("lib").join("include"));
    let includes = project.include_dirs();
    let graphics = project.graphic_names();
    let songs = project.song_names();
    let input = Input {
        root: &root,
        folders: &folders,
        maps: &maps,
        library: library.as_deref().filter(|l| l.is_dir()),
        includes: &includes,
        graphics: &graphics,
        songs: &songs,
        texts: &[],
    };
    let assets = superdevkit_game::assets(&input, &others(state));
    AssetsAnswer {
        folders,
        assets: assets
            .into_iter()
            .map(|a| AssetAnswer { kind: a.kind, name: a.name, path: a.path, uses: a.uses, picture: a.picture, cell: a.cell })
            .collect(),
    }
}

/// What the project has besides its asset files and level files: every PNG of its folder (named when it is a
/// picture of `[graphics]`), the songs of `[sound] music`, the sound effects' file and Aseprite's files.
fn others(state: &AppState) -> Vec<Other> {
    let project = &state.project;
    let mut found = vec![];
    walk(project.root(), "", &mut found);
    found.sort();
    let graphics = project.graphic_files();
    let mut out: Vec<Other> = found
        .iter()
        .filter(|p| p.to_ascii_lowercase().ends_with(".png"))
        .map(|p| Other { kind: "picture", name: graphics.iter().find(|(_, f)| f == p).map(|(n, _)| n.clone()), path: p.clone() })
        .collect();
    out.extend(project.song_files().into_iter().map(|(name, path)| Other { kind: "song", name: Some(name), path }));
    if let Some(sfx) = project.sfx_file().filter(|f| project.root().join(f).is_file()) {
        out.push(Other { kind: "sfx", name: None, path: sfx });
    }
    out.extend(found.iter().filter(|p| is_aseprite(p)).map(|p| Other { kind: "aseprite", name: None, path: p.clone() }));
    out
}
