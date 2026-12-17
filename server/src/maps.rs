//! The Map Lab's API: a level file checked as the build checks it, with the look of every cell, and a
//! picture's pixels, both with the kit's converter (the crate superdevkit-map, the Java of
//! `superdevkit map` in Rust). The page draws what it gets; it chooses no look itself.
//!
//! | Request | Does |
//! | --- | --- |
//! | `POST /api/map/looks` | `{"path", "text"}`: the build's mistake in the level file at `path` (with `text`, in that text rather than the file's), its pictures, and the look of every cell of every level the build takes |
//! | `GET /api/map/files` | every level file of the project (`*.map.json`, not in `build/` or a hidden folder), with the name of its header and whether `[levels]` lists it |
//! | `GET /api/map/picture?path=` | a PNG of the project, or the sheet of a sprite file (its shown layers flattened, ADR-6HFKQTGA): its size, its palette when it has one, and its pixels (base64: a colour number a pixel, or red, green, blue and alpha) |

use std::path::Path as FsPath;

use axum::Json;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use superdevkit_map::{CellLook, Files, Sheet, check, is_c_name, png, root_of, sprite};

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
    /// each kind as a cell of its own, for the list of kinds
    kinds: Vec<LookAnswer>,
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

/// The name of the header of the level file at `rel`, and whether `[levels]` lists it.
fn name_of(listed: &[(String, String)], rel: &str) -> (String, bool) {
    if let Some((_, n)) = listed.iter().find(|(f, _)| f == rel) {
        return (n.clone(), true);
    }
    let last = rel.rsplit('/').next().unwrap_or(rel);
    let stem = last.strip_suffix(".map.json").unwrap_or(last);
    (if is_c_name(stem) { stem.to_owned() } else { "map".to_owned() }, false)
}

/// The level file `real` (at `rel` in the project) with the text `text`.
fn looks_of(state: &AppState, real: &FsPath, rel: &str, text: &str) -> LooksAnswer {
    let project = state.project.root();
    let (name, listed) = name_of(&state.project.map_files(), rel);
    // the pictures' paths start at the folder of superdevkit.toml, which the messages name from the project's
    let root = root_of(real);
    let shown = state.project.relative(&root).unwrap_or_default();
    let files = Files { root: &root, shown: FsPath::new(&shown), inside: Some(project) };
    let c = check(text, FsPath::new(rel), &name, files);
    let mut a = LooksAnswer {
        read: c.looks.is_some(),
        errors: c.header.err().map(|f| f.0).into_iter().collect(),
        name,
        listed,
        cell: 0,
        sheets: vec![],
        looks: vec![],
        levels: vec![],
        kinds: vec![],
    };
    if let Some(l) = c.looks {
        a.cell = l.cell;
        a.sheets = l.sheets.into_iter().map(sheet).collect();
        a.looks = l.looks.into_iter().map(look).collect();
        a.kinds = l.kinds.into_iter().map(look).collect();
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

#[derive(Serialize)]
pub struct MapFile {
    path: String,
    /// the name of its header
    name: String,
    /// whether superdevkit.toml lists it under `[levels]`
    listed: bool,
}

/// Folders where no level file is looked for: what the build makes, and packages.
pub(crate) const SKIPPED: &[&str] = &["build", "node_modules", "target"];

pub async fn files(State(state): State<AppState>) -> Response {
    let work = tokio::task::spawn_blocking(move || {
        let mut found = vec![];
        level_files(state.project.root(), "", &mut found);
        found.sort();
        let listed = state.project.map_files();
        found
            .into_iter()
            .map(|path| {
                let (name, listed) = name_of(&listed, &path);
                MapFile { path, name, listed }
            })
            .collect::<Vec<_>>()
    });
    match work.await {
        Ok(f) => Json(f).into_response(),
        Err(e) => refuse(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

/// The level files below `dir` (at `rel` in the project); not in hidden folders, nor through links.
fn level_files(dir: &FsPath, rel: &str, found: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Ok(kind) = e.file_type() else { continue };
        let path = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
        if kind.is_dir() && !name.starts_with('.') && !SKIPPED.contains(&name.as_str()) {
            level_files(&e.path(), &path, found);
        } else if kind.is_file() && name.ends_with(".map.json") {
            found.push(path);
        }
    }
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
    let project = state.project.clone();
    let work = tokio::task::spawn_blocking(move || {
        if !sprite::is_sprite(&q.path) {
            return png::read_file(&real, FsPath::new(&q.path));
        }
        // a sprite file's sheet; its layers' paths start at the project's folder
        let text = std::fs::read_to_string(&real).map_err(|e| format!("{}: {e}", q.path))?;
        let s = sprite::read(&text, FsPath::new(&q.path))?;
        sprite::flatten(&s, |layer| {
            let real = project.existing(layer).map_err(|_| format!("no such picture: {layer}"))?.real;
            png::read_file(&real, FsPath::new(layer))
        })
    });
    match work.await {
        Ok(Ok(img)) => {
            let pixels = base64(if img.indexed() { &img.indices } else { &img.rgba });
            Json(PictureAnswer { width: img.width, height: img.height, palette: img.palette, pixels }).into_response()
        }
        Ok(Err(why)) => refuse(StatusCode::UNPROCESSABLE_ENTITY, why),
        Err(e) => refuse(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}
