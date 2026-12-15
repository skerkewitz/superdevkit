//! The Map Lab's API: a level file checked as the build checks it, with the look of every cell, and a
//! picture's pixels, both with the kit's converter (the crate superdevkit-map, the Java of
//! `superdevkit map` in Rust). The page draws what it gets; it chooses no look itself.
//!
//! | Request | Does |
//! | --- | --- |
//! | `POST /api/map/looks` | `{"path", "text"}`: the build's mistake in the level file at `path` (with `text`, in that text rather than the file's), its pictures, and the look of every cell of every level the build takes |
//! | `GET /api/map/picture?path=` | a PNG of the project: its size, its palette when it has one, and its pixels (base64: a colour number a pixel, or red, green, blue and alpha) |

use std::path::Path as FsPath;

use axum::Json;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use superdevkit_map::{CellLook, Files, Sheet, check, is_c_name, png, root_of};

use crate::AppState;
use crate::sound::{base64, path_error, refuse};

#[derive(Deserialize)]
pub struct LooksRequest {
    path: String,
    text: Option<String>,
}

#[derive(Serialize, Debug)]
pub struct SheetAnswer {
    name: String,
    /// its path as the level file has it
    file: String,
    width: usize,
    height: usize,
    /// its pieces as large as a cell
    blocks: i32,
    /// whether it has a palette of 16 colours the build takes
    palette: bool,
}

#[derive(Serialize, Debug)]
pub struct LookAnswer {
    kind: usize,
    sheet: Option<String>,
    /// the palette of the kind, before a level puts another in its place
    palette: Option<String>,
    block: Option<i32>,
    x: bool,
    y: bool,
    /// the 8 x 8 tiles of the cell in reading order, for `tiles` and `edges`
    tiles: Option<Vec<Option<i32>>>,
}

#[derive(Serialize, Debug)]
pub struct LevelAnswer {
    width: usize,
    height: usize,
    /// a number into `looks` a cell, row by row
    cells: Vec<Vec<usize>>,
}

#[derive(Serialize, Debug)]
pub struct LooksAnswer {
    /// whether the file, its pictures and kinds could be read; if not, there are no looks and `errors` says why
    read: bool,
    /// the build's mistake; empty when it would make the header
    errors: Vec<String>,
    /// the name of the header: the file's in `[levels]`, or its file name
    name: String,
    /// whether superdevkit.toml lists the file under `[levels]`
    listed: bool,
    cell: i32,
    sheets: Vec<SheetAnswer>,
    looks: Vec<LookAnswer>,
    /// none for a level whose rows the build refuses
    levels: Vec<Option<LevelAnswer>>,
}

pub async fn looks(State(state): State<AppState>, Json(q): Json<LooksRequest>) -> Response {
    let file = match state.project.existing(&q.path) {
        Ok(e) => e.real,
        Err(e) => return path_error(e),
    };
    let text = match q.text {
        Some(t) => t,
        None => match std::fs::read_to_string(&file) {
            Ok(t) => t,
            Err(e) => return path_error(e.into()),
        },
    };
    let work = tokio::task::spawn_blocking(move || looks_of(&state, &file, &q.path, &text));
    match work.await {
        Ok(a) => Json(a).into_response(),
        Err(e) => refuse(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

/// The level file `real` (at `rel` in the project) with the text `text`.
fn looks_of(state: &AppState, real: &FsPath, rel: &str, text: &str) -> LooksAnswer {
    let project = state.project.root();
    let listed = state.project.map_files().into_iter().find(|(f, _)| f == rel);
    let name = match &listed {
        Some((_, n)) => n.clone(),
        None => {
            let last = rel.rsplit('/').next().unwrap_or(rel);
            let stem = last.strip_suffix(".map.json").unwrap_or(last);
            if is_c_name(stem) { stem.to_owned() } else { "map".to_owned() }
        }
    };
    // the pictures' paths start at the folder of superdevkit.toml, which the messages name from the project's
    let root = root_of(real);
    let shown = state.project.relative(&root).unwrap_or_default();
    let files = Files { root: &root, shown: FsPath::new(&shown), inside: Some(project) };
    let c = check(text, FsPath::new(rel), &name, files);
    let mut a = LooksAnswer {
        read: c.looks.is_some(),
        errors: c.header.err().map(|f| f.0).into_iter().collect(),
        name,
        listed: listed.is_some(),
        cell: 0,
        sheets: vec![],
        looks: vec![],
        levels: vec![],
    };
    if let Some(l) = c.looks {
        a.cell = l.cell;
        a.sheets = l.sheets.into_iter().map(sheet).collect();
        a.looks = l.looks.into_iter().map(look).collect();
        a.levels = l.levels.into_iter().map(|l| l.map(|l| LevelAnswer { width: l.width, height: l.height, cells: l.cells })).collect();
    }
    a
}

fn sheet(s: Sheet) -> SheetAnswer {
    SheetAnswer { name: s.name, file: s.file, width: s.width, height: s.height, blocks: s.blocks, palette: s.colours.is_some() }
}

fn look(l: CellLook) -> LookAnswer {
    LookAnswer { kind: l.kind, sheet: l.sheet, palette: l.palette, block: l.block, x: l.mirror_x, y: l.mirror_y, tiles: l.tiles }
}

#[derive(Deserialize)]
pub struct PictureRequest {
    path: String,
}

#[derive(Serialize)]
pub struct PictureAnswer {
    width: usize,
    height: usize,
    /// red, green, blue and alpha of each colour, for an indexed picture
    palette: Option<Vec<[u8; 4]>>,
    /// base64: a byte a pixel (its colour) for an indexed picture, else four (red, green, blue, alpha)
    pixels: String,
}

pub async fn picture(State(state): State<AppState>, Query(q): Query<PictureRequest>) -> Response {
    let real = match state.project.existing(&q.path) {
        Ok(e) => e.real,
        Err(e) => return path_error(e),
    };
    let work = tokio::task::spawn_blocking(move || png::read_file(&real, FsPath::new(&q.path)));
    match work.await {
        Ok(Ok(img)) => {
            let pixels = base64(if img.indexed() { &img.indices } else { &img.rgba });
            Json(PictureAnswer { width: img.width, height: img.height, palette: img.palette, pixels }).into_response()
        }
        Ok(Err(why)) => refuse(StatusCode::UNPROCESSABLE_ENTITY, why),
        Err(e) => refuse(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}
