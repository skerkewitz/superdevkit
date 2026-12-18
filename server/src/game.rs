//! The API of the asset files' pages and the Game view: the project's asset files checked as the build checks
//! them, with the texts the pages have not saved yet in place of the files, and what the pages' menus offer; both
//! with the kit's asset compiler (the crate superdevkit-game). The pages show what they get; they decide nothing
//! the build decides.
//!
//! | Request | Does |
//! | --- | --- |
//! | `POST /api/game/check` | `{"texts": {path: text}}`: the asset files of `[assets]`, the build's first mistake in them (with each text in place of its file), and the menus: the library's entries, the level files' kinds of cell and types of object, the pictures, the songs, the joypad's buttons |

use std::collections::BTreeMap;
use std::path::PathBuf;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use superdevkit_game::{Input, LevelFile, Menus, check, files, menus};

use crate::AppState;
use crate::sound::refuse;

#[derive(Deserialize)]
pub struct CheckRequest {
    #[serde(default)]
    texts: BTreeMap<String, String>,
}

#[derive(Serialize, Debug)]
pub struct EntryAnswer {
    name: String,
    kind: &'static str,
    asks: Vec<String>,
    text: String,
    from: String,
}

#[derive(Serialize, Debug)]
pub struct MapAnswer {
    name: String,
    file: String,
    cells: Vec<String>,
    objects: Vec<String>,
}

#[derive(Serialize, Debug)]
pub struct MenusAnswer {
    entries: Vec<EntryAnswer>,
    maps: Vec<MapAnswer>,
    graphics: Vec<String>,
    songs: Vec<String>,
    buttons: Vec<String>,
}

#[derive(Serialize, Debug)]
pub struct CheckAnswer {
    /// the asset files, by their paths in the project
    files: Vec<String>,
    /// the build's first mistake, as it prints it (`path:line: text`); None when the files are good
    error: Option<String>,
    menus: MenusAnswer,
}

pub async fn check_files(State(state): State<AppState>, Json(request): Json<CheckRequest>) -> Response {
    let work = tokio::task::spawn_blocking(move || answer(&state, request));
    match work.await {
        Ok(a) => Json(a).into_response(),
        Err(e) => refuse(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

fn answer(state: &AppState, request: CheckRequest) -> CheckAnswer {
    let project = &state.project;
    let root = project.root().to_path_buf();
    let folders = project.asset_folders();
    let maps: Vec<LevelFile> = project.map_files().into_iter().map(|(file, name)| LevelFile { file, name }).collect();
    let library: Option<PathBuf> =
        project.kit_folder().or_else(|| state.jobs.installation()).map(|home| home.join("lib").join("include"));
    let includes = project.include_dirs();
    let graphics = project.graphic_names();
    let songs = project.song_names();
    let texts: Vec<(String, String)> = request.texts.into_iter().collect();
    let input = Input {
        root: &root,
        folders: &folders,
        maps: &maps,
        library: library.as_deref().filter(|l| l.is_dir()),
        includes: &includes,
        graphics: &graphics,
        songs: &songs,
        texts: &texts,
    };
    let (found, error) = if folders.is_empty() {
        (vec![], Some("superdevkit.toml: no [assets] folders, where the asset files are".to_string()))
    } else {
        match files(&input) {
            Ok(found) => (found, check(&input).err().map(|e| e.0)),
            Err(e) => (vec![], Some(e.0)),
        }
    };
    CheckAnswer { files: found, error, menus: menus_answer(menus(&input)) }
}

fn menus_answer(m: Menus) -> MenusAnswer {
    MenusAnswer {
        entries: m
            .entries
            .into_iter()
            .map(|e| EntryAnswer { name: e.name, kind: e.kind, asks: e.asks, text: e.text, from: e.from })
            .collect(),
        maps: m.maps.into_iter().map(|x| MapAnswer { name: x.name, file: x.file, cells: x.cells, objects: x.objects }).collect(),
        graphics: m.graphics,
        songs: m.songs,
        buttons: m.buttons,
    }
}
