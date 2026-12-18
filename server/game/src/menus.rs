//! What the studio's pages of the asset files offer in their menus: the entries of the library with what they do, the
//! formulas' own names, the level files' kinds of cell and types of object, the pictures, the songs and the
//! joypad's buttons. Read leniently: a file that cannot be read leaves out what it would add, since the view
//! asks while the files are being written. The asset files' own names (kinds, states, fields, variables,
//! animations) are the view's to read from the files it edits.

use std::path::{Path, PathBuf};

use superdevkit_json::{self as json, V};

use crate::{Input, asset_files, library, read_file, read_map};

/// An entry of a menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuEntry {
    /// its name in a formula
    pub name: String,
    /// "condition", "value" or "action"
    pub kind: &'static str,
    /// the parameters a formula gives
    pub asks: Vec<String>,
    /// what it does
    pub text: String,
    /// where it comes from: a header as C includes it, or "built in"
    pub from: String,
}

/// A level file as the menus need it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuMap {
    /// its C name
    pub name: String,
    pub file: String,
    /// its kinds of cell
    pub cells: Vec<String>,
    /// its types of object, which spawn points name
    pub objects: Vec<String>,
}

/// What the menus offer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Menus {
    pub entries: Vec<MenuEntry>,
    pub maps: Vec<MenuMap>,
    pub graphics: Vec<String>,
    pub songs: Vec<String>,
    pub buttons: Vec<String>,
}

/// The formulas' own functions and the build's actions (behaviour.rs), with what they do.
const BUILT_IN: [(&str, &str, &[&str], &str); 12] = [
    ("if", "value", &["condition", "value", "otherwise"], "the value when the condition holds, else the other"),
    ("min", "value", &["a", "b"], "the smaller of two values"),
    ("max", "value", &["a", "b"], "the larger of two values"),
    ("cell", "value", &["x", "y"], "the kind of the map's cell (x, y) now; off the map, the cell on the other side"),
    ("count", "value", &["kind"], "how many cells of that kind the map has now"),
    ("find_x", "value", &["kind"], "the column of the first cell of that kind when the level began, -1 if none"),
    ("find_y", "value", &["kind"], "the row of the first cell of that kind when the level began, -1 if none"),
    ("spawn", "action", &[], "the actors of the scene's level, at their spawn points"),
    ("save", "action", &[], "the saved variables into save RAM"),
    ("touches", "action", &[], "the touch events of every actor that touches another"),
    ("map_colours", "action", &[], "the colours of the scene's level"),
    ("colours", "action", &["first", "count", "red", "green", "blue"], "background colours in one colour, 8 bits a channel"),
];

/// The joypad's buttons, as `button` parameters take them.
const BUTTONS: [&str; 12] = ["a", "b", "x", "y", "l", "r", "start", "select", "up", "down", "left", "right"];

/// What the menus offer for the project of `input`.
pub fn menus(input: &Input) -> Menus {
    let mut entries: Vec<MenuEntry> = BUILT_IN
        .iter()
        .map(|(name, kind, asks, text)| MenuEntry {
            name: name.to_string(),
            kind,
            asks: asks.iter().map(|a| a.to_string()).collect(),
            text: text.to_string(),
            from: "built in".to_string(),
        })
        .collect();
    let mut headers: Vec<(PathBuf, String)> = Vec::new();
    if let Some(lib) = input.library {
        let dir = lib.join("sdevkit").join("game");
        let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
            .map(|d| d.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|x| x == "h")).collect())
            .unwrap_or_default();
        files.sort();
        for f in files {
            let name = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            headers.push((f, format!("sdevkit/game/{name}")));
        }
    }
    for h in game_headers(input) {
        if let Some(path) = input.includes.iter().map(|d| input.root.join(d).join(&h)).find(|p| p.is_file()) {
            headers.push((path, h));
        }
    }
    for (path, include) in headers {
        let Ok(found) = library::read_header(&path, &include, &include) else { continue };
        for e in found {
            if !entries.iter().any(|x| x.name == e.name) {
                entries.push(MenuEntry { name: e.name, kind: e.kind.word(), asks: e.asks, text: e.text, from: include.clone() });
            }
        }
    }
    let maps = input
        .maps
        .iter()
        .filter_map(|lf| {
            let info = read_map(input, &lf.file).ok()?;
            Some(MenuMap {
                name: lf.name.clone(),
                file: lf.file.clone(),
                cells: info.kinds,
                objects: info.types.into_iter().map(|t| t.name).collect(),
            })
        })
        .collect();
    Menus {
        entries,
        maps,
        graphics: graphics(input),
        songs: input.songs.to_vec(),
        buttons: BUTTONS.iter().map(|b| b.to_string()).collect(),
    }
}

/// The pictures of `[graphics]` and the sheets of the sprite files, which the screen names.
fn graphics(input: &Input) -> Vec<String> {
    let mut all = input.graphics.to_vec();
    for f in asset_files(input).unwrap_or_default() {
        if f.to_string_lossy().ends_with(".sprite.json") {
            let name = crate::asset_name(&f);
            if !all.contains(&name) {
                all.push(name);
            }
        }
    }
    all
}

/// The headers the game file names, if there is one game file that can be read.
fn game_headers(input: &Input) -> Vec<String> {
    let Ok(files) = asset_files(input) else { return vec![] };
    let games: Vec<&Path> = files.iter().map(PathBuf::as_path).filter(|p| p.to_string_lossy().ends_with(".game.json")).collect();
    let [game] = games.as_slice() else { return vec![] };
    let Ok(file) = read_file(input, game) else { return vec![] };
    let Some(m) = file.json.object() else { return vec![] };
    let Some(h) = json::get(m, "headers").and_then(|h| h.array()) else { return vec![] };
    h.iter().filter_map(|v| if let V::Str(s) = &v.v { Some(s.clone()) } else { None }).collect()
}
