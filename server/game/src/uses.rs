//! The studio's list of assets: every asset of a project, and the other assets each one names, which the
//! asset view shows as "uses" and, read the other way, as "used by". Read leniently, as the menus are: a file
//! that cannot be read is listed and names nothing, since the list is asked for while the files are being
//! written.
//!
//! An asset file or a level file names another asset in these places, the ones where the build looks the
//! name up:
//!
//! - a text that is another asset's path (a sprite file's layers, an animation file's sheet, a level
//!   file's sheets);
//! - the game file's `screen` (pictures of `[graphics]` and the sheets of sprite and animation files),
//!   its pools' `kinds` and its `scenes`;
//! - a kind's `walk.map`, the keys of its `spawn` (level files) and its events `touch KIND`;
//! - a scene's `map.file`;
//! - every `anim`, whose formula names animations, which belong to the sprite or animation file that
//!   has them;
//! - `play_song(SONG)` in any formula.

use std::collections::{BTreeMap, BTreeSet};

use superdevkit_json::{self as json, V, Value};

use crate::{Input, asset_files, asset_name, read_file, shown};

/// An asset of the project that is not an asset file nor a level file: a picture, a song, the sound
/// effects' file, an Aseprite file; the asset files may name some of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Other {
    /// "picture", "song", "sfx" or "aseprite"
    pub kind: &'static str,
    /// the name the asset files know it by (a picture of `[graphics]`, a song), if it has one
    pub name: Option<String>,
    /// its path in the project, with /
    pub path: String,
}

/// An asset as the asset view lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asset {
    /// "game", "sprite", "anim", "actor", "scene", "level", or the kind of an [`Other`]
    pub kind: &'static str,
    /// the name the files know it by; for a file without one, its file's name
    pub name: String,
    pub path: String,
    /// the paths of the assets it names, sorted, itself left out
    pub uses: Vec<String>,
    /// the PNG that shows it small: a picture itself, a sprite file's first layer, an animation file's sheet
    pub picture: Option<String>,
    /// the width and height of a sprite of that PNG, whose first one shows it, for a sprite or animation file
    pub cell: Option<u32>,
}

/// The names the files may use, each with the path of the asset it names.
#[derive(Default)]
struct Names {
    paths: BTreeSet<String>,
    kinds: BTreeMap<String, String>,
    scenes: BTreeMap<String, String>,
    levels: BTreeMap<String, String>,
    /// the pictures of `[graphics]` and the sheets of the sprite and animation files, as the screen names them
    graphics: BTreeMap<String, String>,
    anims: BTreeMap<String, String>,
    songs: BTreeMap<String, String>,
}

/// Every asset of the project of `input`: the asset files, the level files and `others`, each with what it names.
pub fn assets(input: &Input, others: &[Other]) -> Vec<Asset> {
    let files: Vec<(String, &'static str, Option<Value>)> = asset_files(input)
        .unwrap_or_default()
        .into_iter()
        .map(|path| {
            let kind = kind_of(&path.to_string_lossy());
            let json = read_file(input, &path).ok().map(|f| f.json);
            (shown(input.root, &path), kind, json)
        })
        .collect();
    let levels: Vec<(String, String, Option<Value>)> = input
        .maps
        .iter()
        .map(|lf| {
            let text = input
                .texts
                .iter()
                .find(|(p, _)| *p == lf.file)
                .map(|(_, t)| t.clone())
                .or_else(|| std::fs::read_to_string(input.root.join(&lf.file)).ok());
            (lf.file.clone(), lf.name.clone(), text.and_then(|t| json::parse(&t).ok()))
        })
        .collect();

    let mut names = Names::default();
    for o in others {
        names.paths.insert(o.path.clone());
        if let Some(n) = &o.name {
            match o.kind {
                "picture" => names.graphics.insert(n.clone(), o.path.clone()),
                "song" => names.songs.insert(n.clone(), o.path.clone()),
                _ => None,
            };
        }
    }
    for (path, name, _) in &levels {
        names.paths.insert(path.clone());
        names.levels.insert(name.clone(), path.clone());
    }
    for (path, kind, json) in &files {
        names.paths.insert(path.clone());
        let name = asset_name(std::path::Path::new(path));
        match *kind {
            "actor" => {
                names.kinds.insert(name, path.clone());
            }
            "scene" => {
                names.scenes.insert(name, path.clone());
            }
            "sprite" | "anim" => {
                names.graphics.insert(name, path.clone());
                if let Some(m) = json.as_ref().and_then(Value::object) {
                    for (anim, _) in json::get(m, "animations").and_then(Value::object).unwrap_or_default() {
                        names.anims.entry(anim.clone()).or_insert_with(|| path.clone());
                    }
                }
            }
            _ => {}
        }
    }

    let mut out = Vec::new();
    for (path, kind, json) in &files {
        let mut uses = BTreeSet::new();
        if let Some(v) = json {
            named(v, &names, &mut uses);
            if let Some(m) = v.object() {
                match *kind {
                    "game" => game_names(m, &names, &mut uses),
                    "actor" => actor_names(m, &names, &mut uses),
                    "scene" => {
                        let file = json::get(m, "map").and_then(Value::object).and_then(|map| json::get(map, "file"));
                        look_up(file, &names.levels, &mut uses);
                    }
                    _ => {}
                }
            }
        }
        uses.remove(path);
        let picture = json.as_ref().and_then(|v| picture_of(kind, v));
        let cell = json.as_ref().and_then(Value::object).and_then(|m| json::get(m, "size")).and_then(|v| match &v.v {
            V::Number(n) => n.whole_times(1).and_then(|n| u32::try_from(n).ok()),
            _ => None,
        });
        let cell = cell.filter(|_| picture.is_some());
        out.push(Asset { kind, name: asset_name(std::path::Path::new(path)), path: path.clone(), uses: uses.into_iter().collect(), picture, cell });
    }
    for (path, name, json) in &levels {
        let mut uses = BTreeSet::new();
        if let Some(v) = json {
            named(v, &names, &mut uses);
        }
        uses.remove(path);
        out.push(Asset { kind: "level", name: name.clone(), path: path.clone(), uses: uses.into_iter().collect(), picture: None, cell: None });
    }
    for o in others {
        let name = o.name.clone().unwrap_or_else(|| o.path.rsplit('/').next().unwrap_or(&o.path).to_string());
        let picture = (o.kind == "picture").then(|| o.path.clone());
        out.push(Asset { kind: o.kind, name, path: o.path.clone(), uses: vec![], picture, cell: None });
    }
    out
}

/// The PNG of a sprite file's first layer, or an animation file's sheet.
fn picture_of(kind: &str, v: &Value) -> Option<String> {
    let m = v.object()?;
    let png = match kind {
        "sprite" => json::get(json::get(m, "layers")?.array()?.first()?.object()?, "png")?,
        "anim" => json::get(m, "sheet")?,
        _ => return None,
    };
    if let V::Str(s) = &png.v { Some(s.clone()) } else { None }
}

fn kind_of(path: &str) -> &'static str {
    ["game", "anim", "sprite", "scene"].into_iter().find(|k| path.ends_with(&format!(".{k}.json"))).unwrap_or("actor")
}

/// What any part of a file names: another asset's path, the animations of an `anim`, the touched kind of an
/// event `touch KIND`, the song of `play_song(SONG)`.
fn named(v: &Value, names: &Names, uses: &mut BTreeSet<String>) {
    match &v.v {
        V::Str(s) => {
            if names.paths.contains(s) {
                uses.insert(s.clone());
            }
            for song in songs_played(s) {
                if let Some(p) = names.songs.get(song) {
                    uses.insert(p.clone());
                }
            }
        }
        V::Array(a) => a.iter().for_each(|x| named(x, names, uses)),
        V::Object(m) => {
            for (k, x) in m {
                if k == "anim"
                    && let V::Str(formula) = &x.v
                {
                    for word in words(formula) {
                        if let Some(p) = names.anims.get(word) {
                            uses.insert(p.clone());
                        }
                    }
                }
                if let Some(kind) = k.strip_prefix("touch ")
                    && let Some(p) = names.kinds.get(kind.trim())
                {
                    uses.insert(p.clone());
                }
                named(x, names, uses);
            }
        }
        _ => {}
    }
}

/// The game file's screen, pools and scenes.
fn game_names(m: &[(String, Value)], names: &Names, uses: &mut BTreeSet<String>) {
    if let Some(screen) = json::get(m, "screen") {
        each_text(screen, &mut |s| {
            if let Some(p) = names.graphics.get(s) {
                uses.insert(p.clone());
            }
        });
    }
    for (_, pool) in json::get(m, "pools").and_then(Value::object).unwrap_or_default() {
        if let Some(kinds) = pool.object().and_then(|p| json::get(p, "kinds")) {
            each_text(kinds, &mut |s| {
                if let Some(p) = names.kinds.get(s) {
                    uses.insert(p.clone());
                }
            });
        }
    }
    if let Some(scenes) = json::get(m, "scenes") {
        each_text(scenes, &mut |s| {
            if let Some(p) = names.scenes.get(s) {
                uses.insert(p.clone());
            }
        });
    }
}

/// A kind's map to walk on and the level files that spawn it.
fn actor_names(m: &[(String, Value)], names: &Names, uses: &mut BTreeSet<String>) {
    let walk_map = json::get(m, "walk").and_then(Value::object).and_then(|w| json::get(w, "map"));
    look_up(walk_map, &names.levels, uses);
    for (level, _) in json::get(m, "spawn").and_then(Value::object).unwrap_or_default() {
        if let Some(p) = names.levels.get(level) {
            uses.insert(p.clone());
        }
    }
}

fn look_up(v: Option<&Value>, table: &BTreeMap<String, String>, uses: &mut BTreeSet<String>) {
    if let Some(Value { v: V::Str(s), .. }) = v
        && let Some(p) = table.get(s)
    {
        uses.insert(p.clone());
    }
}

fn each_text(v: &Value, f: &mut impl FnMut(&str)) {
    match &v.v {
        V::Str(s) => f(s),
        V::Array(a) => a.iter().for_each(|x| each_text(x, f)),
        V::Object(m) => m.iter().for_each(|(_, x)| each_text(x, f)),
        _ => {}
    }
}

/// The C names in a formula.
fn words(formula: &str) -> impl Iterator<Item = &str> {
    formula.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).filter(|w| w.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_'))
}

/// The songs a formula plays: the word after each `play_song(`.
fn songs_played(formula: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = formula;
    while let Some(i) = rest.find("play_song") {
        let after = rest[i + "play_song".len()..].trim_start();
        let before_ok = rest[..i].chars().next_back().is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '_'));
        if before_ok
            && let Some(args) = after.strip_prefix('(')
            && let Some(w) = words(args).next()
            && args.trim_start().starts_with(w)
        {
            out.push(w);
        }
        rest = &rest[i + "play_song".len()..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_of_a_formula() {
        assert_eq!(words("cat_right + dir").collect::<Vec<_>>(), ["cat_right", "dir"]);
        assert_eq!(words("if(x < 16, 8, 14)").collect::<Vec<_>>(), ["if", "x"]);
    }

    #[test]
    fn the_songs_a_formula_plays() {
        assert_eq!(songs_played("play_song(chase)"), ["chase"]);
        assert_eq!(songs_played("play_song( title ) and play_song(chase)"), ["title", "chase"]);
        assert!(songs_played("my_play_song(chase)").is_empty());
        assert!(songs_played("stop_song()").is_empty());
    }
}
