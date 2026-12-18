//! The pixel art editor's list of what it draws (ADR-6HE1YR61): the project's sprite files and its PNGs, each with its
//! size and whether it has a palette, which the editor needs to draw on it, and Aseprite's files, which it
//! imports (ADR-6HE5WV09). The pixels themselves come from
//! `GET /api/map/picture`, and the editor writes the files with `PUT /api/files`.

use std::path::Path as FsPath;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Serialize;

use crate::AppState;
use crate::maps::SKIPPED;
use crate::sound::refuse;

#[derive(Serialize, Debug, PartialEq, Eq)]
pub struct Picture {
    path: String,
    width: u32,
    height: u32,
    /// whether it has a palette: the editor draws only on such a picture
    indexed: bool,
}

#[derive(Serialize)]
pub struct PixelFiles {
    /// the folders of `[assets]`, where a new sprite file goes so that the build takes it
    folders: Vec<String>,
    sprites: Vec<String>,
    pictures: Vec<Picture>,
    /// Aseprite's files (`.aseprite`, `.ase`)
    aseprite: Vec<String>,
}

pub async fn files(State(state): State<AppState>) -> Response {
    let work = tokio::task::spawn_blocking(move || {
        let root = state.project.root();
        let mut found = vec![];
        walk(root, "", &mut found);
        found.sort();
        let sprites = found.iter().filter(|p| p.ends_with(".sprite.json")).cloned().collect();
        let pictures = found
            .iter()
            .filter(|p| p.to_ascii_lowercase().ends_with(".png"))
            .filter_map(|p| {
                let (width, height, indexed) = header(&std::fs::read(root.join(p)).ok()?)?;
                Some(Picture { path: p.clone(), width, height, indexed })
            })
            .collect();
        let aseprite = found.iter().filter(|p| is_aseprite(p)).cloned().collect();
        PixelFiles { folders: state.project.asset_folders(), sprites, pictures, aseprite }
    });
    match work.await {
        Ok(f) => Json(f).into_response(),
        Err(e) => refuse(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

/// The sprite files and PNGs below `dir` (at `rel` in the project); not in hidden folders, what the build makes
/// or packages, nor through links.
pub(crate) fn walk(dir: &FsPath, rel: &str, found: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Ok(kind) = e.file_type() else { continue };
        let path = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
        if kind.is_dir() && !name.starts_with('.') && !SKIPPED.contains(&name.as_str()) {
            walk(&e.path(), &path, found);
        } else if kind.is_file() && (name.ends_with(".sprite.json") || name.to_ascii_lowercase().ends_with(".png") || is_aseprite(&name)) {
            found.push(path);
        }
    }
}

pub(crate) fn is_aseprite(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.ends_with(".aseprite") || n.ends_with(".ase")
}

/// A PNG's width, height and whether it has a palette (colour type 3), from its chunks before the pixels.
fn header(data: &[u8]) -> Option<(u32, u32, bool)> {
    if data.len() < 33 || &data[..8] != b"\x89PNG\r\n\x1a\n" || &data[12..16] != b"IHDR" {
        return None;
    }
    let u32_at = |p: usize| Some(u32::from_be_bytes(data.get(p..p + 4)?.try_into().ok()?));
    Some((u32_at(16)?, u32_at(20)?, data[25] == 3))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_header_of_a_png() {
        let catchme = FsPath::new(env!("CARGO_MANIFEST_DIR")).join("../examples/studio/catchme/assets");
        assert_eq!(header(&std::fs::read(catchme.join("sprites.png")).unwrap()), Some((128, 48, true)));
        assert_eq!(header(b"not a png at all, not a png at all"), None);
    }
}
