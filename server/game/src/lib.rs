//! The studio's asset compiler (ADR-6HCWVW94, server/game/README.md): a project's asset files to C.
//!
//! The files are found by their second extension in the folders `[assets]` names, a file's name without
//! its extensions being the asset's name:
//!
//! - `*.game.json`, one a project: the pools of actors and the kinds each holds, the variables, the mark
//!   of the save RAM;
//! - `*.anim.json`: a sheet of sprites and the animations made of its cells;
//! - `*.sprite.json`: a sheet of sprites drawn in layers, its palette and its animations (the module
//!   `sprite`), whose sheet the build makes;
//! - `*.actor.json`: a kind of actor: its fields, which objects of a level file spawn it, and its behaviour
//!   (the module `behaviour`): its states, its events of rows with formulas (the module `formula`), its
//!   look, and the behaviour "walk".
//!
//! The rows call the conditions, values and actions of the library: C functions with a `@studio` line
//! (the module `library`), the kit's in `lib/include/sdevkit/game/` and the game's in the headers its game
//! file names.
//!
//! [`build`] reads and checks them and writes `assets.h` and `assets.c` (the module `generate`): each pool a
//! struct of exactly its fields and an array, a spawn function for each level file that spawns actors,
//! the animations as tables, the sprites of the pools, the variables, and the save RAM's layout. The C is
//! what a person writes for the SNES, in the kit's subset of C.

mod behaviour;
mod formula;
mod generate;
mod library;
mod menus;
mod scene;
mod sprite;
mod uses;

pub use menus::{MenuEntry, MenuMap, Menus, menus};
pub use sprite::Sheet;
pub use uses::{Asset, Other, assets};

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use superdevkit_json::{self as json, V, Value};
use superdevkit_map::is_c_name;

/// A mistake in the asset files, as "assets/cat.actor.json:12: why".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure(pub String);

/// A level file of `[levels]`: its path (relative to the project's folder) and its C name.
#[derive(Debug, Clone)]
pub struct LevelFile {
    pub file: String,
    pub name: String,
}

/// What [`build`] works on.
pub struct Input<'a> {
    /// the project's folder, which paths in the files are relative to
    pub root: &'a Path,
    /// the folders of `[assets]`
    pub folders: &'a [String],
    /// the level files of `[levels]`
    pub maps: &'a [LevelFile],
    /// the kit's `lib/include`, whose `sdevkit/game/` holds the library of conditions and actions
    pub library: Option<&'a Path>,
    /// the folders of the game's headers, relative to `root`, where the headers of the game file are found
    pub includes: &'a [String],
    /// the C names of the pictures of `[graphics]`, which the screen's tiles and palettes name
    pub graphics: &'a [String],
    /// the C names of the songs of `[sound]`, which play_song takes
    pub songs: &'a [String],
    /// texts that stand for files, by their paths as the messages show them (the studio's unsaved files)
    pub texts: &'a [(String, String)],
}

/// The C [`build`] writes, and a line that says what it holds.
pub struct Output {
    pub header: String,
    pub source: String,
    pub summary: String,
    /// the sheets of the sprite files, which the build writes as `sprites/NAME.png` and converts as pictures
    pub sheets: Vec<Sheet>,
}

/// Reads and checks the asset files, and makes the C.
pub fn build(input: &Input) -> Result<Output, Failure> {
    let model = read(input)?;
    behaviour::check(&model, model.map.as_ref())?;
    scene::check(&model, &model.game_file)?;
    scene::check_circles(&model, &model.game_on, &model.game_file)?;
    let compiled = behaviour::compile(&model, &model.library, model.map.as_ref())?;
    let (_, passes) = behaviour::passes(&model);
    let scenes = scene::generate(&model, &model.library, &passes, &compiled)?;
    let mut output = generate::generate(&model, &compiled, &scenes);
    output.sheets = model.sheets;
    Ok(output)
}

/// Reads and checks the asset files as [`build`] does, without writing the C: the first mistake, if any.
pub fn check(input: &Input) -> Result<(), Failure> {
    build(input).map(|_| ())
}

/// The asset files of the folders of `[assets]`, by their paths as the messages show them.
pub fn files(input: &Input) -> Result<Vec<String>, Failure> {
    Ok(asset_files(input)?.iter().map(|p| shown(input.root, p)).collect())
}

// --- the model ------------------------------------------------------------------------------------------

/// The fields every actor has, before its own; settable by a spawn point where `true`.
pub(crate) const HEAD: [(&str, &str, bool); 7] = [
    ("x", "int16_t", false),
    ("y", "int16_t", false),
    ("kind", "uint8_t", false),
    ("anim", "uint8_t", true),
    ("frame", "uint8_t", true),
    ("palette", "uint8_t", true),
    ("shown", "uint8_t", true),
];

/// The bytes the generated struct may end with, so that its size is the PC's: no field of a kind's.
pub(crate) const SPARE: &str = "spare";

/// The type of a field or a variable.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Type {
    /// whole numbers from the first to the second
    Range(i64, i64),
    /// one of the names, as their numbers 0, 1, 2, ...
    Choice(Vec<String>),
}

impl Type {
    /// The smallest C type that holds every value.
    pub(crate) fn c(&self) -> &'static str {
        match *self {
            Type::Choice(_) => "uint8_t",
            Type::Range(lo, hi) if lo >= 0 => {
                if hi <= 0xFF {
                    "uint8_t"
                } else if hi <= 0xFFFF {
                    "uint16_t"
                } else {
                    "uint32_t"
                }
            }
            Type::Range(lo, hi) => {
                if lo >= -0x80 && hi <= 0x7F {
                    "int8_t"
                } else if lo >= -0x8000 && hi <= 0x7FFF {
                    "int16_t"
                } else {
                    "int32_t"
                }
            }
        }
    }

    /// Its size in bytes.
    pub(crate) fn bytes(&self) -> usize {
        match self.c() {
            "uint8_t" | "int8_t" => 1,
            "uint16_t" | "int16_t" => 2,
            _ => 4,
        }
    }

    fn describe(&self) -> String {
        match self {
            Type::Range(lo, hi) => format!("[{lo}, {hi}]"),
            Type::Choice(names) => format!("one of {}", names.join(", ")),
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Field {
    pub name: String,
    pub ty: Type,
}

/// A value a spawn point gives a field: a number, or the name of a choice or an animation.
#[derive(Debug, Clone)]
pub(crate) enum Set {
    Number(i64),
    Name(String),
}

/// Objects of one type of a level file that spawn a kind, and the values they give its fields beside
/// their own.
#[derive(Debug, Clone)]
pub(crate) struct SpawnType {
    pub object: String,
    /// the object's fields in the level file's order: they come with every object
    pub map_fields: Vec<String>,
    /// whether the type is a `line` (an x, no y)
    pub line: bool,
    pub sets: Vec<(String, Set)>,
    /// how many objects of the type the level file has, in all its levels
    pub total: usize,
}

#[derive(Debug, Clone)]
pub(crate) struct Spawn {
    /// the level file's C name
    pub map: String,
    pub types: Vec<SpawnType>,
}

#[derive(Debug, Clone)]
pub(crate) struct Kind {
    pub name: String,
    /// its file, as messages show it
    pub file: String,
    pub fields: Vec<Field>,
    pub spawns: Vec<Spawn>,
    pub behaviour: behaviour::Behaviour,
}

#[derive(Debug, Clone)]
pub(crate) struct Pool {
    pub name: String,
    pub size: usize,
    /// indices into the model's kinds
    pub kinds: Vec<usize>,
    /// the fields of its kinds, each once, in the order they come in
    pub fields: Vec<Field>,
}

#[derive(Debug, Clone)]
pub(crate) struct Anim {
    pub name: String,
    /// the tile of each frame: its first 8 x 8 tile in the sprites' VRAM
    pub tiles: Vec<u16>,
    /// ticks a frame shows, when it plays by the clock
    pub time: Option<u8>,
    pub file: String,
}

/// How the debug menu (sdevkit/debug.h) shows a variable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Debug {
    /// on and off, 0 and 1
    Toggle,
    /// a line that sets it to 1, for the game to see and set back to 0
    Action,
    /// a number from its range, which the menu changes
    Range,
}

#[derive(Debug, Clone)]
pub(crate) struct Variable {
    pub name: String,
    pub ty: Type,
    pub start: i64,
    pub saved: bool,
    /// the scene it belongs to, which sets it to its start when it is entered
    pub scene: Option<String>,
    pub debug: Option<Debug>,
}

impl Variable {
    /// Its C type: the smallest that holds its range; int16_t for a range of the debug menu, which takes one.
    pub(crate) fn c(&self) -> &'static str {
        if self.debug == Some(Debug::Range) { "int16_t" } else { self.ty.c() }
    }

    pub(crate) fn bytes(&self) -> usize {
        match self.c() {
            "uint8_t" | "int8_t" => 1,
            "uint16_t" | "int16_t" => 2,
            _ => 4,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Model {
    /// the folders the files came from, for the comments
    pub folders: Vec<String>,
    pub game_file: String,
    pub pools: Vec<Pool>,
    pub kinds: Vec<Kind>,
    pub anims: Vec<Anim>,
    pub variables: Vec<Variable>,
    pub save_mark: Option<Vec<u8>>,
    /// the level files any kind spawns from, in the order of `[levels]`
    pub maps: Vec<String>,
    /// the conditions, values and actions of the library and of the game's headers
    pub library: Vec<library::Entry>,
    /// the headers of the game file, which assets.c includes
    pub headers: Vec<String>,
    /// the level file the walking kinds walk on and the scenes play
    pub map: Option<behaviour::WalkMap>,
    /// the screen's setup, when the game has scenes
    pub screen: Option<scene::Screen>,
    pub fonts: Vec<scene::Font>,
    /// in the order of the game file's "scenes": the game starts with the first
    pub scenes: Vec<scene::Scene>,
    /// the songs of [sound]
    pub songs: Vec<String>,
    /// the game file's events: change VARIABLE
    pub game_on: Vec<(String, Vec<behaviour::Item>)>,
    /// the variables a row sets through a function, which notices the change
    pub setters: Vec<String>,
    /// a sprite's size in pixels
    pub sprite_size: u32,
    /// the sheets of the sprite files
    pub sheets: Vec<Sheet>,
}

impl Model {
    /// Whether a scene plays the map: then the build keeps its cells, and draws them.
    pub(crate) fn plays_map(&self) -> bool {
        self.map.as_ref().is_some_and(|w| self.scenes.iter().any(|s| s.map.as_ref().is_some_and(|m| m.file == w.name)))
    }
}

// --- reading ---------------------------------------------------------------------------------------------

/// A file read: its path as the messages show it, and its JSON.
pub(crate) struct File {
    shown: String,
    json: Value,
}

impl File {
    pub(crate) fn fail(&self, line: usize, why: impl AsRef<str>) -> Failure {
        Failure(format!("{}:{line}: {}", self.shown, why.as_ref()))
    }

    /// The members of an object, with only the keys allowed.
    pub(crate) fn object<'a>(&self, v: &'a Value, what: &str, allowed: &[&str]) -> Result<&'a [(String, Value)], Failure> {
        let m = v.object().ok_or_else(|| self.fail(v.line, format!("{what} is an object {{ ... }}")))?;
        for (k, val) in m {
            if !allowed.contains(&k.as_str()) {
                return Err(self.fail(val.line, format!("{what} has no '{k}' (it has {})", allowed.join(", "))));
            }
        }
        Ok(m)
    }

    pub(crate) fn int(&self, v: &Value, what: &str) -> Result<i64, Failure> {
        match &v.v {
            V::Number(n) => n.whole_times(1).map(i64::from).ok_or_else(|| self.fail(v.line, format!("{what} is a whole number"))),
            _ => Err(self.fail(v.line, format!("{what} is a whole number"))),
        }
    }

    pub(crate) fn int_in(&self, v: &Value, what: &str, lo: i64, hi: i64) -> Result<i64, Failure> {
        let n = self.int(v, what)?;
        if n < lo || n > hi {
            return Err(self.fail(v.line, format!("{what} is {lo} to {hi}, not {n}")));
        }
        Ok(n)
    }

    pub(crate) fn string<'a>(&self, v: &'a Value, what: &str) -> Result<&'a str, Failure> {
        if let V::Str(s) = &v.v { Ok(s) } else { Err(self.fail(v.line, format!("{what} is a text \"...\""))) }
    }

    pub(crate) fn c_name(&self, v: &Value, name: &str, what: &str) -> Result<(), Failure> {
        if is_c_name(name) { Ok(()) } else { Err(self.fail(v.line, format!("{what} '{name}' is no C name: letters a to z, digits and _, not first a digit"))) }
    }

    /// The format's version: `"actor": 1` and so on.
    pub(crate) fn version(&self, m: &[(String, Value)], key: &str) -> Result<(), Failure> {
        let v = json::get(m, key).ok_or_else(|| self.fail(self.json.line, format!("\"{key}\": 1 is missing, the version of the format")))?;
        let n = self.int(v, &format!("\"{key}\""))?;
        if n != 1 {
            return Err(self.fail(v.line, format!("this is version {n} of the format, and this kit reads version 1")));
        }
        Ok(())
    }

    /// A type: `[lo, hi]` or a list of names.
    fn ty(&self, v: &Value, what: &str) -> Result<Type, Failure> {
        let a = v.array().ok_or_else(|| self.fail(v.line, format!("{what} is two numbers [smallest, largest] or the names of its choices")))?;
        if a.iter().all(|x| matches!(x.v, V::Str(_))) && !a.is_empty() {
            let mut names: Vec<String> = Vec::new();
            for x in a {
                let s = self.string(x, what)?;
                self.c_name(x, s, &format!("{what}: the choice"))?;
                if names.iter().any(|n| n == s) {
                    return Err(self.fail(x.line, format!("{what}: '{s}' comes twice")));
                }
                names.push(s.to_string());
            }
            if names.len() > 256 {
                return Err(self.fail(v.line, format!("{what}: at most 256 choices")));
            }
            return Ok(Type::Choice(names));
        }
        if a.len() != 2 {
            return Err(self.fail(v.line, format!("{what} is two numbers [smallest, largest] or the names of its choices")));
        }
        let lo = self.int(&a[0], what)?;
        let hi = self.int(&a[1], what)?;
        if lo > hi {
            return Err(self.fail(v.line, format!("{what}: the smallest, {lo}, is larger than the largest, {hi}")));
        }
        Ok(Type::Range(lo, hi))
    }
}

fn read_file(input: &Input, path: &Path) -> Result<File, Failure> {
    let shown = shown(input.root, path);
    let text = match input.texts.iter().find(|(p, _)| *p == shown) {
        Some((_, t)) => t.clone(),
        None => std::fs::read_to_string(path).map_err(|e| Failure(format!("{shown}: {e}")))?,
    };
    let json = json::parse(&text).map_err(|e| Failure(format!("{shown}: {e}")))?;
    Ok(File { shown, json })
}

/// A path as the messages show it: relative to the project's folder, with /.
fn shown(root: &Path, path: &Path) -> String {
    let rel = path.strip_prefix(root).unwrap_or(path);
    rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/")
}

const SUFFIXES: [&str; 5] = [".game.json", ".anim.json", ".sprite.json", ".actor.json", ".scene.json"];

/// The asset files in the folders, sorted by their paths; folders whose names start with a dot are skipped.
fn asset_files(input: &Input) -> Result<Vec<PathBuf>, Failure> {
    let mut found = Vec::new();
    for f in input.folders {
        let dir = input.root.join(f);
        if !dir.is_dir() {
            return Err(Failure(format!("superdevkit.toml: [assets] folders: there is no folder {f}")));
        }
        walk(&dir, &mut found).map_err(|e| Failure(format!("{f}: {e}")))?;
    }
    found.sort();
    found.dedup();
    Ok(found)
}

fn walk(dir: &Path, found: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            walk(&path, found)?;
        } else if SUFFIXES.iter().any(|s| name.ends_with(s)) {
            found.push(path);
        }
    }
    Ok(())
}

/// The asset's name: the file's name without its two extensions.
fn asset_name(path: &Path) -> String {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    SUFFIXES.iter().find_map(|s| name.strip_suffix(s)).unwrap_or(&name).to_string()
}

fn read(input: &Input) -> Result<Model, Failure> {
    let mut games = Vec::new();
    // the animation and sprite files, in the order of their paths; true for a sprite file
    let mut sheet_files = Vec::new();
    let mut actor_files = Vec::new();
    let mut scene_files = Vec::new();
    for path in asset_files(input)? {
        let name = asset_name(&path);
        let file = read_file(input, &path)?;
        if !is_c_name(&name) {
            return Err(Failure(format!("{}: '{name}' is no C name; the name of the file before its extensions is the asset's", file.shown)));
        }
        let p = path.to_string_lossy();
        if p.ends_with(".game.json") {
            games.push((name, file));
        } else if p.ends_with(".anim.json") {
            sheet_files.push((name, file, false));
        } else if p.ends_with(".sprite.json") {
            sheet_files.push((name, file, true));
        } else if p.ends_with(".scene.json") {
            scene_files.push((name, file));
        } else {
            actor_files.push((name, file));
        }
    }
    let game = match games.len() {
        1 => games.remove(0).1,
        0 => {
            return Err(Failure(format!(
                "[assets] {}: no game file (*.game.json), which names the pools of actors and the variables",
                input.folders.join(", ")
            )));
        }
        _ => {
            return Err(Failure(format!(
                "a project has one game file, and there are {}: {}",
                games.len(),
                games.iter().map(|(_, f)| f.shown.as_str()).collect::<Vec<_>>().join(", ")
            )));
        }
    };

    let (anims, sprite_size, sheets) = read_anims(input.root, &sheet_files)?;
    // the screen names the sprite files' sheets as it names the pictures of [graphics]
    let mut graphics = input.graphics.to_vec();
    if !graphics.is_empty() {
        graphics.extend(sheets.iter().map(|s| s.name.clone()).filter(|n| !input.graphics.contains(n)));
    }
    let mut kinds = Vec::new();
    let mut maps = MapCache::default();
    for (name, file) in &actor_files {
        if let Some((_, other)) = actor_files.iter().find(|(n, f)| n == name && f.shown != file.shown) {
            return Err(Failure(format!("{}: there is another kind of actor called {name}, {}", file.shown, other.shown)));
        }
        kinds.push(read_actor(input, name, file, &anims, &mut maps)?);
    }
    check_choices(&kinds, &actor_files)?;
    let GameParts { mut pools, mut variables, save_mark, headers: header_names, screen, fonts, scenes: scene_names, on: game_on } =
        read_game(&game, &kinds, &actor_files, &graphics)?;
    // the kinds in the order of the pools and their lists: KIND_* count in that order
    let order: Vec<usize> = pools.iter().flat_map(|p| p.kinds.iter().copied()).collect();
    for p in &mut pools {
        for k in &mut p.kinds {
            *k = order.iter().position(|o| o == k).unwrap_or(*k);
        }
    }
    let kinds: Vec<Kind> = order.iter().map(|&i| kinds[i].clone()).collect();
    if !pools.is_empty() && anims.is_empty() {
        return Err(game.fail(game.json.line, "the actors of the pools are drawn from animations, and there is no sprite file (*.sprite.json) nor animation file (*.anim.json)"));
    }
    check_spawn_counts(&game, &pools, &kinds, &maps)?;

    check_one_counts(&pools, &kinds, &maps)?;

    // the scenes, in the order of the game file's list
    let mut scenes: Vec<scene::Scene> = Vec::new();
    for (name, file) in &scene_files {
        let Some(_) = scene_names.iter().find(|(n, _)| n == name) else {
            return Err(Failure(format!("{}: the game file's \"scenes\" does not name {name}", file.shown)));
        };
        if scenes.iter().any(|s| &s.name == name) {
            return Err(Failure(format!("{}: there is another scene called {name}", file.shown)));
        }
        let (s, vars) = scene::read_scene(name, file, &fonts, &read_variables)?;
        for v in vars {
            if let Some(o) = variables.iter().find(|o| o.name == v.name) {
                let whose = o.scene.as_ref().map_or("the game file's".to_string(), |s| format!("the scene {s}'s"));
                return Err(Failure(format!("{}: the variable {} is {whose} already; a variable has one name in the whole game", file.shown, v.name)));
            }
            variables.push(v);
        }
        scenes.push(s);
    }
    for (name, line) in &scene_names {
        if !scenes.iter().any(|s| &s.name == name) {
            return Err(game.fail(*line, format!("there is no scene called {name} (no {name}.scene.json)")));
        }
    }
    scenes.sort_by_key(|s| scene_names.iter().position(|(n, _)| *n == s.name));

    // the map the walkers walk on and the scenes play: one for all of them
    let mut walk_map: Option<behaviour::WalkMap> = None;
    for k in &kinds {
        let Some(w) = &k.behaviour.walk else { continue };
        if let Some(other) = &walk_map {
            if other.name != w.map {
                return Err(Failure(format!(
                    "{}:{}: {} walks on {}, and another kind on {}: the kinds walk on one map",
                    k.file, w.line, k.name, w.map, other.name
                )));
            }
            continue;
        }
        let info = match maps.get(input, &w.map) {
            Some(r) => r?.clone(),
            None => {
                return Err(Failure(format!("{}:{}: walk: no level file called {} in [levels] of superdevkit.toml", k.file, w.line, w.map)));
            }
        };
        if !info.cell.is_power_of_two() || info.cell > 128 {
            return Err(Failure(format!(
                "{}:{}: the cells of {} are {} pixels; walk takes cells of 8, 16, 32, 64 or 128",
                k.file, w.line, info.file, info.cell
            )));
        }
        walk_map = Some(behaviour::WalkMap {
            name: w.map.clone(),
            kinds: info.kinds.clone(),
            cell: info.cell,
            looks: info.looks.clone(),
            width: info.width,
            height: info.height,
        });
    }
    for s in &scenes {
        let Some(m) = &s.map else { continue };
        if let Some(w) = &walk_map {
            if w.name != m.file {
                return Err(Failure(format!("{}:{}: the scene plays {}, and the game {}: a game has one map", s.file, m.line, m.file, w.name)));
            }
            continue;
        }
        let info = match maps.get(input, &m.file) {
            Some(r) => r?.clone(),
            None => {
                return Err(Failure(format!("{}:{}: no level file called {} in [levels] of superdevkit.toml", s.file, m.line, m.file)));
            }
        };
        if info.cell % 8 != 0 {
            return Err(Failure(format!("{}:{}: the cells of {} are {} pixels, and the screen's tiles 8", s.file, m.line, info.file, info.cell)));
        }
        walk_map = Some(behaviour::WalkMap {
            name: m.file.clone(),
            kinds: info.kinds.clone(),
            cell: info.cell,
            looks: info.looks.clone(),
            width: info.width,
            height: info.height,
        });
    }

    let mut used_maps: Vec<String> = Vec::new();
    for m in input.maps {
        if kinds.iter().any(|k| k.spawns.iter().any(|s| s.map == m.name)) || walk_map.as_ref().is_some_and(|w| w.name == m.name) {
            used_maps.push(m.name.clone());
        }
    }
    let (library, headers) = read_library(input, &game, &header_names)?;
    let mut model = Model {
        folders: input.folders.to_vec(),
        game_file: game.shown.clone(),
        pools,
        kinds,
        anims,
        variables,
        save_mark,
        maps: used_maps,
        library,
        headers,
        map: walk_map,
        screen,
        fonts,
        scenes,
        songs: input.songs.to_vec(),
        game_on,
        setters: Vec::new(),
        sprite_size,
        sheets,
    };
    for (n, _) in &model.game_on {
        if let Some(v) = n.strip_prefix("change ")
            && !model.variables.iter().any(|x| x.name == v)
        {
            return Err(Failure(format!("{}: the event {n}: there is no variable called {v}", model.game_file)));
        }
    }
    model.setters = scene::setters(&model, &model.game_on);
    Ok(model)
}

// --- animations ---------------------------------------------------------------------------------------------

fn read_anims(root: &Path, files: &[(String, File, bool)]) -> Result<(Vec<Anim>, u32, Vec<Sheet>), Failure> {
    let mut anims: Vec<Anim> = Vec::new();
    let mut sizes: Vec<(usize, String)> = Vec::new();
    let mut sheets = Vec::new();
    for (name, file, is_sprite) in files {
        // the sheet: its size, the line its messages point to, and how they name it
        let (m, width, height, sheet_line, sheet) = if *is_sprite {
            let m = file.object(&file.json, "a sprite file", &["sprite", "size", "first", "palette", "layers", "animations"])?;
            file.version(m, "sprite")?;
            let (s, line) = sprite::read_sheet(root, name, file, m)?;
            let r = (m, s.width, s.height, line, format!("the sheet of {}", file.shown));
            sheets.push(s);
            r
        } else {
            let m = file.object(&file.json, "an animation file", &["anim", "sheet", "size", "first", "animations"])?;
            file.version(m, "anim")?;
            let sheet_v = json::get(m, "sheet").ok_or_else(|| file.fail(file.json.line, "\"sheet\" is missing: the PNG of the sprites"))?;
            let sheet = file.string(sheet_v, "\"sheet\"")?;
            let image = superdevkit_map::png::read_file(&root.join(sheet), Path::new(sheet)).map_err(|e| file.fail(sheet_v.line, e))?;
            (m, image.width, image.height, sheet_v.line, sheet.to_string())
        };
        let size = match json::get(m, "size") {
            Some(v) => {
                let s = file.int(v, "\"size\"")?;
                if ![8, 16, 32, 64].contains(&s) {
                    return Err(file.fail(v.line, format!("\"size\" is a sprite's size in pixels, 8, 16, 32 or 64, not {s}")));
                }
                s as usize
            }
            None => {
                return Err(file.fail(file.json.line, "\"size\" is missing: a sprite's size in pixels, 8, 16, 32 or 64"));
            }
        };
        if let Some((other, f)) = sizes.first()
            && *other != size
        {
            return Err(file.fail(file.json.line, format!("the sprites are {other} pixels in {f}, and {size} here: the sprites of a game are of one size")));
        }
        sizes.push((size, file.shown.clone()));
        let first = match json::get(m, "first") {
            Some(v) => file.int_in(v, "\"first\" (the sheet's first tile among the sprites' 512)", 0, 511)? as usize,
            None => 0,
        };
        if width % size != 0 || height % size != 0 || width == 0 || height == 0 {
            return Err(file.fail(sheet_line, format!("{sheet} is {width} x {height} pixels, not a whole number of sprites of {size} x {size}")));
        }
        // the SNES takes the tiles of a larger sprite from rows of 16 tiles: a sheet of 128 pixels
        if size > 8 && width != 128 {
            return Err(file.fail(
                sheet_line,
                format!("{sheet} is {width} pixels wide; a sheet of sprites larger than 8 x 8 is 128 pixels wide, as the SNES lays out their tiles"),
            ));
        }
        let across = width / size;
        let cells = across * (height / size);
        let tiles_per = size / 8;
        let anims_v = json::get(m, "animations").ok_or_else(|| file.fail(file.json.line, "\"animations\" is missing"))?;
        let list = anims_v.object().ok_or_else(|| file.fail(anims_v.line, "\"animations\" is an object { \"name\": { ... } }"))?;
        for (name, a) in list {
            file.c_name(a, name, "the animation")?;
            if let Some(other) = anims.iter().find(|x| &x.name == name) {
                return Err(file.fail(a.line, format!("there is another animation called {name}, in {}", other.file)));
            }
            let am = file.object(a, &format!("the animation {name}"), &["frames", "time"])?;
            let time =
                json::get(am, "time").map(|t| file.int_in(t, &format!("the time of {name} (ticks a frame shows)"), 1, 255).map(|n| n as u8)).transpose()?;
            let frames_v = json::get(am, "frames").ok_or_else(|| file.fail(a.line, format!("the animation {name} has no \"frames\"")))?;
            let frames = frames_v
                .array()
                .filter(|f| !f.is_empty() && f.len() <= 255)
                .ok_or_else(|| file.fail(frames_v.line, format!("the frames of {name} are 1 to 255 cells of the sheet, [0, 1]")))?;
            let mut tiles = Vec::new();
            for f in frames {
                let cell = file.int_in(f, &format!("a frame of {name} (a cell of {sheet}, numbered row by row from 0)"), 0, cells as i64 - 1)? as usize;
                let tile = first + (cell / across) * tiles_per * 16 + (cell % across) * tiles_per;
                if tile + (tiles_per - 1) * 17 > 511 {
                    return Err(file.fail(f.line, format!("cell {cell} is tile {tile}, beyond the 512 tiles of the sprites")));
                }
                tiles.push(tile as u16);
            }
            anims.push(Anim { name: name.clone(), tiles, time, file: file.shown.clone() });
        }
    }
    if anims.len() > 256 {
        return Err(Failure(format!("{} animations; an actor's anim is a byte, so at most 256", anims.len())));
    }
    Ok((anims, sizes.first().map_or(8, |(s, _)| *s as u32), sheets))
}

// --- level files -----------------------------------------------------------------------------------------------

/// What the asset compiler needs of a level file: its types of object, their fields, and how many objects
/// of each type every level has.
#[derive(Debug, Clone)]
struct MapInfo {
    file: String,
    /// its kinds of cell, in their order
    kinds: Vec<String>,
    /// a cell's size in pixels
    cell: u32,
    /// how each kind of cell looks
    looks: Vec<behaviour::CellLook>,
    /// the largest level's size in cells
    width: usize,
    height: usize,
    types: Vec<ObjectType>,
    /// level by level: how many objects of each type
    counts: Vec<HashMap<String, usize>>,
    /// the levels' names
    names: Vec<String>,
}

/// A type of object of a level file: its fields in order, and whether it is a line (an x, no y).
#[derive(Debug, Clone)]
struct ObjectType {
    name: String,
    fields: Vec<(String, Type)>,
    line: bool,
}

#[derive(Default)]
struct MapCache {
    read: HashMap<String, MapInfo>,
}

impl MapCache {
    fn get(&mut self, input: &Input, name: &str) -> Option<Result<&MapInfo, Failure>> {
        let lf = input.maps.iter().find(|m| m.name == name)?;
        if !self.read.contains_key(name) {
            match read_map(input, &lf.file) {
                Ok(info) => {
                    self.read.insert(name.to_string(), info);
                }
                Err(e) => return Some(Err(e)),
            }
        }
        self.read.get(name).map(Ok)
    }
}

/// "beer tap" as BEER_TAP, as the level converter names a choice.
pub(crate) fn upper_id(name: &str) -> String {
    let mut s = String::new();
    let mut run = false;
    for ch in name.to_uppercase().chars() {
        if ch.is_ascii_uppercase() || ch.is_ascii_digit() {
            s.push(ch);
            run = false;
        } else if !run {
            s.push('_');
            run = true;
        }
    }
    let s = s.strip_prefix('_').unwrap_or(&s);
    s.strip_suffix('_').unwrap_or(s).to_string()
}

fn read_map(input: &Input, file: &str) -> Result<MapInfo, Failure> {
    let f = read_file(input, &input.root.join(file))?;
    let bad = |line: usize| f.fail(line, "not a level file as superdevkit map reads it; its build says why");
    let m = f.json.object().ok_or_else(|| bad(f.json.line))?;
    let mut types = Vec::new();
    if let Some(objects) = json::get(m, "objects") {
        for (tname, t) in objects.object().ok_or_else(|| bad(objects.line))? {
            let tm = t.object().ok_or_else(|| bad(t.line))?;
            let line = matches!(json::get(tm, "line").map(|v| &v.v), Some(V::Bool(true)));
            let mut fields = Vec::new();
            if let Some(fv) = json::get(tm, "fields") {
                for (fname, spec) in fv.object().ok_or_else(|| bad(fv.line))? {
                    let ty = match &spec.v {
                        V::Object(choices) => Type::Choice(choices.iter().map(|(c, _)| upper_id(c)).collect()),
                        V::Array(a) if a.len() == 2 => Type::Range(f.int(&a[0], "a field's smallest")?, f.int(&a[1], "a field's largest")?),
                        _ => return Err(bad(spec.line)),
                    };
                    fields.push((fname.clone(), ty));
                }
            }
            types.push(ObjectType { name: tname.clone(), fields, line });
        }
    }
    let mut kinds = Vec::new();
    let mut looks = Vec::new();
    if let Some(kv) = json::get(m, "kinds") {
        for k in kv.array().ok_or_else(|| bad(kv.line))? {
            let km = k.object().ok_or_else(|| bad(k.line))?;
            match json::get(km, "name").map(|v| &v.v) {
                Some(V::Str(n)) => kinds.push(n.clone()),
                _ => return Err(bad(k.line)),
            }
            let whole = |v: &Value| {
                if let V::Number(n) = &v.v { n.whole_times(1).map(i64::from) } else { None }
            };
            let tiles = json::get(km, "tiles").and_then(Value::array).map(|t| t.iter().map(whole).collect());
            let edges = json::get(km, "edges").and_then(whole);
            let joins = json::get(km, "joins")
                .and_then(Value::array)
                .map(|a| a.iter().filter_map(|j| if let V::Str(s) = &j.v { Some(s.clone()) } else { None }).collect())
                .unwrap_or_default();
            let other = json::get(km, "blocks").is_some() || json::get(km, "auto").is_some();
            looks.push(behaviour::CellLook { tiles, edges, joins, other });
        }
    }
    let cell = match json::get(m, "cell") {
        Some(c) => f.int(c, "the size of a cell")? as u32,
        None => 8,
    };
    let mut counts = Vec::new();
    let mut names = Vec::new();
    let (mut width, mut height) = (0, 0);
    if let Some(levels) = json::get(m, "levels") {
        for level in levels.array().ok_or_else(|| bad(levels.line))? {
            if let Some(rows) = level.object().and_then(|lm| json::get(lm, "rows")).and_then(Value::array) {
                height = height.max(rows.len());
                for r in rows {
                    if let V::Str(t) = &r.v {
                        width = width.max(t.chars().count());
                    }
                }
            }
            names.push(match level.object().and_then(|lm| json::get(lm, "name")).map(|v| &v.v) {
                Some(V::Str(n)) => n.clone(),
                _ => counts.len().to_string(),
            });
            let mut c: HashMap<String, usize> = HashMap::new();
            if let Some(objs) = level.object().and_then(|lm| json::get(lm, "objects")) {
                for o in objs.array().ok_or_else(|| bad(objs.line))? {
                    if let Some(V::Str(t)) = o.object().and_then(|om| json::get(om, "type")).map(|v| &v.v) {
                        *c.entry(t.clone()).or_default() += 1;
                    }
                }
            }
            counts.push(c);
        }
    }
    Ok(MapInfo { file: f.shown.clone(), kinds, cell, looks, width, height, types, counts, names })
}

// --- kinds of actor ---------------------------------------------------------------------------------------------

fn read_actor(input: &Input, name: &str, file: &File, anims: &[Anim], maps: &mut MapCache) -> Result<Kind, Failure> {
    let m = file.object(&file.json, "a file of a kind of actor", &["actor", "one", "hitbox", "fields", "walk", "look", "on", "states", "spawn"])?;
    file.version(m, "actor")?;
    let behaviour = behaviour::read(file, m)?;
    let mut fields: Vec<Field> = Vec::new();
    if let Some(fv) = json::get(m, "fields") {
        for (fname, spec) in fv.object().ok_or_else(|| file.fail(fv.line, "\"fields\" is an object { \"name\": [0, 9], ... }"))? {
            file.c_name(spec, fname, "the field")?;
            if HEAD.iter().any(|(h, _, _)| h == fname) || fname == SPARE {
                return Err(file.fail(spec.line, format!("every actor has '{fname}' ({}, {SPARE}); a field of its own needs another name", head_names())));
            }
            if fields.iter().any(|f| &f.name == fname) {
                return Err(file.fail(spec.line, format!("the field {fname} comes twice")));
            }
            if fname == "state" {
                return Err(file.fail(spec.line, "state is the actor's state, one of its \"states\"; a field of its own needs another name"));
            }
            if behaviour.walk.is_some() && behaviour::walk_fields().iter().any(|w| &w.name == fname) {
                return Err(file.fail(spec.line, format!("{fname} is walk's: an actor that walks has dir (right, up, left, down, none) and sub (0 to 255)")));
            }
            fields.push(Field { name: fname.clone(), ty: file.ty(spec, &format!("the field {fname}"))? });
        }
    }
    if behaviour.walk.is_some() {
        fields.extend(behaviour::walk_fields());
    }
    if !behaviour.states.is_empty() {
        if behaviour.states.len() > 256 {
            return Err(file.fail(file.json.line, "at most 256 states: an actor's state is a byte"));
        }
        fields.push(Field { name: "state".to_string(), ty: Type::Range(0, 255) });
    }
    let mut spawns = Vec::new();
    if let Some(sv) = json::get(m, "spawn") {
        let sm = sv.object().ok_or_else(|| file.fail(sv.line, "\"spawn\" is an object { \"level file\": { \"type of object\": { ... } } }"))?;
        for (map, per_type) in sm {
            let info = match maps.get(input, map) {
                Some(r) => r?.clone(),
                None => {
                    return Err(file.fail(
                        per_type.line,
                        format!(
                            "no level file called {map} in [levels] of superdevkit.toml{}",
                            if input.maps.is_empty() {
                                String::new()
                            } else {
                                format!(" (it has {})", input.maps.iter().map(|l| l.name.as_str()).collect::<Vec<_>>().join(", "))
                            }
                        ),
                    ));
                }
            };
            let tm =
                per_type.object().ok_or_else(|| file.fail(per_type.line, format!("the spawn of {map} is an object {{ \"type of object\": {{ ... }} }}")))?;
            let mut types = Vec::new();
            for (otype, sets_v) in tm {
                let Some(ObjectType { fields: map_fields, line, .. }) = info.types.iter().find(|t| &t.name == otype) else {
                    return Err(file.fail(
                        sets_v.line,
                        format!(
                            "{} has no type of object called {otype} (it has {})",
                            info.file,
                            info.types.iter().map(|t| t.name.as_str()).collect::<Vec<_>>().join(", ")
                        ),
                    ));
                };
                // the object's fields go into the kind's: same name, a type that holds them
                for (mf, mty) in map_fields {
                    let Some(kf) = fields.iter().find(|f| &f.name == mf) else {
                        return Err(file
                            .fail(sets_v.line, format!("the objects {otype} of {} have the field {mf}, and {name} has no field {mf} to take it", info.file)));
                    };
                    let fits = match (mty, &kf.ty) {
                        (Type::Range(a, b), Type::Range(c, d)) => c <= a && b <= d,
                        (Type::Choice(names), Type::Choice(own)) => names.iter().all(|n| own.iter().any(|o| upper_id(o) == *n)),
                        _ => false,
                    };
                    if !fits {
                        return Err(file.fail(
                            sets_v.line,
                            format!(
                                "the field {mf} of the objects {otype} in {} is {}, and {name}'s {mf} is {}, which does not hold it",
                                info.file,
                                mty.describe(),
                                kf.ty.describe()
                            ),
                        ));
                    }
                }
                let so = sets_v.object().ok_or_else(|| file.fail(sets_v.line, format!("what {otype} sets is an object {{ \"field\": value }}")))?;
                let mut sets = Vec::new();
                for (key, v) in so {
                    if map_fields.iter().any(|(f, _)| f == key) {
                        return Err(file.fail(v.line, format!("{key} comes with every object {otype} from the level file")));
                    }
                    sets.push((key.clone(), read_set(file, key, v, &fields, anims)?));
                }
                types.push(SpawnType {
                    object: otype.clone(),
                    map_fields: map_fields.iter().map(|(f, _)| f.clone()).collect(),
                    line: *line,
                    sets,
                    total: info.counts.iter().map(|c| c.get(otype).copied().unwrap_or(0)).sum(),
                });
            }
            spawns.push(Spawn { map: map.clone(), types });
        }
    }
    Ok(Kind { name: name.to_string(), file: file.shown.clone(), fields, spawns, behaviour })
}

fn head_names() -> String {
    HEAD.iter().map(|(h, _, _)| *h).collect::<Vec<_>>().join(", ")
}

/// A value a spawn point gives: to a field of the kind, or to anim, frame, palette or shown.
fn read_set(file: &File, key: &str, v: &Value, fields: &[Field], anims: &[Anim]) -> Result<Set, Failure> {
    match key {
        "anim" => {
            let s = file.string(v, "anim (the name of an animation)")?;
            if !anims.iter().any(|a| a.name == s) {
                return Err(file.fail(v.line, format!("no animation called {s}")));
            }
            Ok(Set::Name(s.to_string()))
        }
        "frame" => Ok(Set::Number(file.int_in(v, "frame", 0, 254)?)),
        "palette" => Ok(Set::Number(file.int_in(v, "palette (one of the 8 palettes of the sprites)", 0, 7)?)),
        "shown" => match v.v {
            V::Bool(b) => Ok(Set::Number(i64::from(b))),
            _ => Err(file.fail(v.line, "shown is true or false")),
        },
        _ => {
            let Some(f) = fields.iter().find(|f| f.name == key) else {
                return Err(file.fail(
                    v.line,
                    format!(
                        "there is no field {key} to set (the kind's: {}; every actor's: anim, frame, palette, shown)",
                        if fields.is_empty() { "none".to_string() } else { fields.iter().map(|f| f.name.as_str()).collect::<Vec<_>>().join(", ") }
                    ),
                ));
            };
            match &f.ty {
                Type::Range(lo, hi) => Ok(Set::Number(file.int_in(v, key, *lo, *hi)?)),
                Type::Choice(names) => {
                    let s = file.string(v, key)?;
                    if !names.iter().any(|n| n == s) {
                        return Err(file.fail(v.line, format!("{key} is one of {}, not {s}", names.join(", "))));
                    }
                    Ok(Set::Name(s.to_string()))
                }
            }
        }
    }
}

/// A field with choices has the same choices in every kind: their constants (CORNER_TOP_LEFT) are shared.
fn check_choices(kinds: &[Kind], actor_files: &[(String, File)]) -> Result<(), Failure> {
    for (i, k) in kinds.iter().enumerate() {
        for f in &k.fields {
            let Type::Choice(names) = &f.ty else { continue };
            for other in &kinds[..i] {
                if let Some(o) = other.fields.iter().find(|o| o.name == f.name)
                    && let Type::Choice(theirs) = &o.ty
                    && theirs != names
                {
                    let shown = actor_files.iter().find(|(n, _)| n == &k.name).map(|(_, f)| f.shown.as_str()).unwrap_or("");
                    return Err(Failure(format!(
                        "{shown}: the field {} has the choices {} here and {} in {}; a field's choices are the same in every kind, since C shares their names",
                        f.name,
                        names.join(", "),
                        theirs.join(", "),
                        other.name
                    )));
                }
            }
        }
    }
    Ok(())
}

// --- the game file ---------------------------------------------------------------------------------------------

/// What the game file holds.
struct GameParts {
    pools: Vec<Pool>,
    variables: Vec<Variable>,
    save_mark: Option<Vec<u8>>,
    headers: Vec<(String, usize)>,
    screen: Option<scene::Screen>,
    fonts: Vec<scene::Font>,
    /// the names of the scenes, and their lines
    scenes: Vec<(String, usize)>,
    on: Vec<(String, Vec<behaviour::Item>)>,
}

/// The variables of the game file or of a scene: `"name": [lo, hi]` or `{ "range", "start", "saved", "debug" }`.
fn read_variables(file: &File, vv: &Value, scene: Option<&str>) -> Result<Vec<Variable>, Failure> {
    let mut variables: Vec<Variable> = Vec::new();
    for (vname, spec) in vv.object().ok_or_else(|| file.fail(vv.line, "\"variables\" is an object { \"name\": [0, 9], ... }"))? {
        file.c_name(spec, vname, "the variable")?;
        if variables.iter().any(|v| &v.name == vname) {
            return Err(file.fail(spec.line, format!("the variable {vname} comes twice")));
        }
        let (ty, start, saved, debug) = if spec.array().is_some() {
            (file.ty(spec, &format!("the variable {vname}"))?, None, false, None)
        } else {
            let sm = file.object(spec, &format!("the variable {vname}"), &["range", "start", "saved", "debug"])?;
            let r = json::get(sm, "range").ok_or_else(|| file.fail(spec.line, format!("the variable {vname} has no \"range\", [smallest, largest]")))?;
            let saved = match json::get(sm, "saved").map(|v| (&v.v, v.line)) {
                None => false,
                Some((V::Bool(b), _)) => *b,
                Some((_, line)) => return Err(file.fail(line, "\"saved\" is true or false")),
            };
            let debug = match json::get(sm, "debug") {
                None => None,
                Some(d) => Some(match file.string(d, "\"debug\"")? {
                    "toggle" => Debug::Toggle,
                    "action" => Debug::Action,
                    "range" => Debug::Range,
                    other => return Err(file.fail(d.line, format!("\"debug\" is toggle, action or range, how the debug menu shows it, not {other}"))),
                }),
            };
            (file.ty(r, &format!("the range of {vname}"))?, json::get(sm, "start"), saved, debug)
        };
        let Type::Range(lo, hi) = ty else {
            return Err(file.fail(spec.line, format!("the variable {vname} is a number: [smallest, largest]")));
        };
        match debug {
            Some(Debug::Toggle | Debug::Action) if (lo, hi) != (0, 1) => {
                return Err(file.fail(spec.line, format!("{vname} is a toggle or an action of the debug menu, 0 or 1: its range is [0, 1]")));
            }
            Some(Debug::Range) if lo < -0x8000 || hi > 0x7FFF => {
                return Err(file.fail(spec.line, format!("{vname} is a range of the debug menu, which takes -32768 to 32767")));
            }
            _ => {}
        }
        if saved && scene.is_some() {
            return Err(file.fail(spec.line, format!("{vname} is a scene's, and starts anew in it: the game file's variables are saved")));
        }
        let start = match start {
            Some(s) => file.int_in(s, &format!("the start of {vname}"), lo, hi)?,
            None => 0.clamp(lo, hi),
        };
        variables.push(Variable { name: vname.clone(), ty, start, saved, scene: scene.map(str::to_string), debug });
    }
    Ok(variables)
}

fn read_game(file: &File, kinds: &[Kind], actor_files: &[(String, File)], graphics: &[String]) -> Result<GameParts, Failure> {
    let m = file.object(&file.json, "the game file", &["game", "pools", "variables", "save", "headers", "screen", "fonts", "scenes", "on"])?;
    file.version(m, "game")?;
    let mut pools: Vec<Pool> = Vec::new();
    let mut in_pool: Vec<Option<String>> = vec![None; kinds.len()];
    let mut sprites = 0;
    if let Some(pv) = json::get(m, "pools") {
        for (pname, p) in pv.object().ok_or_else(|| file.fail(pv.line, "\"pools\" is an object { \"name\": { \"size\": 4, \"kinds\": [...] } }"))? {
            file.c_name(p, pname, "the pool")?;
            if !pname.starts_with(|c: char| c.is_ascii_lowercase()) {
                return Err(file.fail(p.line, format!("a pool's name starts with a small letter, since its type is the name with a capital: not {pname}")));
            }
            let pm = file.object(p, &format!("the pool {pname}"), &["size", "kinds"])?;
            let size_v = json::get(pm, "size").ok_or_else(|| file.fail(p.line, format!("the pool {pname} has no \"size\"")))?;
            let size = file.int_in(size_v, &format!("the size of {pname}"), 1, 128)? as usize;
            sprites += size;
            if sprites > 128 {
                return Err(file.fail(size_v.line, "the pools hold more than 128 actors, and the SNES has 128 sprites"));
            }
            let kv = json::get(pm, "kinds").ok_or_else(|| file.fail(p.line, format!("the pool {pname} has no \"kinds\"")))?;
            let list = kv.array().filter(|a| !a.is_empty()).ok_or_else(|| file.fail(kv.line, "\"kinds\" is a list of kinds of actor, [\"cat\"]"))?;
            let mut members = Vec::new();
            let mut fields: Vec<Field> = Vec::new();
            let mut from: Vec<String> = Vec::new();
            for k in list {
                let kname = file.string(k, "a kind")?;
                let Some(i) = kinds.iter().position(|x| x.name == kname) else {
                    return Err(file.fail(k.line, format!("no kind of actor called {kname} (no {kname}.actor.json)")));
                };
                if let Some(other) = &in_pool[i] {
                    return Err(file.fail(k.line, format!("{kname} is in the pool {other} already; a kind lives in one pool")));
                }
                in_pool[i] = Some(pname.clone());
                members.push(i);
                for f in &kinds[i].fields {
                    match fields.iter().position(|x| x.name == f.name) {
                        Some(j) if fields[j].ty != f.ty => {
                            return Err(file.fail(
                                k.line,
                                format!(
                                    "the kinds of {pname} share their fields: {} is {} in {} and {} in {kname}",
                                    f.name,
                                    fields[j].ty.describe(),
                                    from[j],
                                    f.ty.describe()
                                ),
                            ));
                        }
                        Some(_) => {}
                        None => {
                            fields.push(f.clone());
                            from.push(kname.to_string());
                        }
                    }
                }
            }
            pools.push(Pool { name: pname.clone(), size, kinds: members, fields });
        }
    }
    for (i, k) in kinds.iter().enumerate() {
        if in_pool[i].is_none() {
            let shown = actor_files.iter().find(|(n, _)| n == &k.name).map(|(_, f)| f.shown.as_str()).unwrap_or("");
            return Err(Failure(format!("{shown}: no pool of {} holds {}; add it to one's \"kinds\"", file.shown, k.name)));
        }
    }
    let variables = match json::get(m, "variables") {
        Some(vv) => read_variables(file, vv, None)?,
        None => Vec::new(),
    };
    let save_mark = match json::get(m, "save") {
        Some(sv) => {
            let s = file.string(sv, "\"save\" (the mark at the start of the save RAM)")?;
            if s.is_empty() || s.len() > 8 || !s.bytes().all(|b| b.is_ascii_graphic()) {
                return Err(file.fail(sv.line, "\"save\" is the mark at the start of the save RAM: 1 to 8 letters, digits or signs, \"CM\""));
            }
            Some(s.as_bytes().to_vec())
        }
        None => None,
    };
    if save_mark.is_none()
        && let Some(v) = variables.iter().find(|v| v.saved)
    {
        return Err(
            file.fail(file.json.line, format!("{} is saved, and there is no \"save\": the mark that tells the save RAM of this game from any other", v.name))
        );
    }
    if save_mark.is_some() && !variables.iter().any(|v| v.saved) {
        return Err(file.fail(file.json.line, "\"save\" is given, and no variable is \"saved\": true"));
    }
    let mut headers = Vec::new();
    if let Some(hv) = json::get(m, "headers") {
        for h in hv.array().ok_or_else(|| file.fail(hv.line, "\"headers\" is a list of the game's headers, as C includes them: [\"catchme.h\"]"))? {
            headers.push((file.string(h, "a header")?.to_string(), h.line));
        }
    }
    let screen = json::get(m, "screen").map(|v| scene::read_screen(file, v, graphics)).transpose()?;
    let fonts = json::get(m, "fonts").map(|v| scene::read_fonts(file, v)).transpose()?.unwrap_or_default();
    let mut scenes = Vec::new();
    if let Some(sv) = json::get(m, "scenes") {
        for x in sv.array().ok_or_else(|| file.fail(sv.line, "\"scenes\" is a list of the scenes, [\"title\", \"play\"]: the game starts with the first"))? {
            let n = file.string(x, "a scene")?;
            if scenes.iter().any(|(o, _)| o == n) {
                return Err(file.fail(x.line, format!("the scene {n} comes twice")));
            }
            scenes.push((n.to_string(), x.line));
        }
    }
    if scenes.len() > 255 {
        return Err(file.fail(file.json.line, "at most 255 scenes"));
    }
    let on = json::get(m, "on").map(|o| behaviour::read_on(file, o, behaviour::Place::Game)).transpose()?.unwrap_or_default();
    if let Some((n, _)) = on.iter().find(|(n, _)| !n.starts_with("change ")) {
        return Err(file.fail(file.json.line, format!("the game file's events are change VARIABLE, not {n}")));
    }
    Ok(GameParts { pools, variables, save_mark, headers, screen, fonts, scenes, on })
}

/// The entries of the kit's library and of the game's headers, and the include names of the game's.
fn read_library(input: &Input, game: &File, header_names: &[(String, usize)]) -> Result<(Vec<library::Entry>, Vec<String>), Failure> {
    let mut entries: Vec<library::Entry> = Vec::new();
    let add = |found: Vec<library::Entry>, entries: &mut Vec<library::Entry>| -> Result<(), Failure> {
        for e in found {
            if let Some(other) = entries.iter().find(|x| x.name == e.name) {
                return Err(Failure(format!("{}: {} is an entry of the menus already, at {}", e.at, e.name, other.at)));
            }
            entries.push(e);
        }
        Ok(())
    };
    if let Some(lib) = input.library {
        let dir = lib.join("sdevkit").join("game");
        let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
            .map_err(|e| Failure(format!("{}: {e}", dir.display())))?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|x| x == "h"))
            .collect();
        files.sort();
        for f in files {
            let name = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let include = format!("sdevkit/game/{name}");
            add(library::read_header(&f, &include, &include)?, &mut entries)?;
        }
    }
    let mut headers = Vec::new();
    for (h, line) in header_names {
        let Some(path) = input.includes.iter().map(|d| input.root.join(d).join(h)).find(|p| p.is_file()) else {
            return Err(game.fail(
                *line,
                format!(
                    "no header {h} in the folders of the game's headers ({})",
                    if input.includes.is_empty() { "none".to_string() } else { input.includes.join(", ") }
                ),
            ));
        };
        add(library::read_header(&path, h, &shown(input.root, &path))?, &mut entries)?;
        headers.push(h.clone());
    }
    Ok((entries, headers))
}

/// A kind with one actor has it in every level that spawns into its pool, so that its slot is fixed.
fn check_one_counts(pools: &[Pool], kinds: &[Kind], maps: &MapCache) -> Result<(), Failure> {
    for pool in pools {
        let spawning: Vec<&str> = {
            let mut v: Vec<&str> = Vec::new();
            for &k in &pool.kinds {
                for s in &kinds[k].spawns {
                    if !v.contains(&s.map.as_str()) {
                        v.push(&s.map);
                    }
                }
            }
            v
        };
        for &k in pool.kinds.iter().filter(|&&k| kinds[k].behaviour.one) {
            let kind = &kinds[k];
            for map in &spawning {
                let info = &maps.read[*map];
                let types: Vec<&str> = kind.spawns.iter().filter(|s| s.map == *map).flat_map(|s| s.types.iter().map(|t| t.object.as_str())).collect();
                for (level, c) in info.counts.iter().enumerate() {
                    let n: usize = types.iter().map(|t| c.get(*t).copied().unwrap_or(0)).sum();
                    if n != 1 {
                        return Err(Failure(format!(
                            "{}: {} has \"one\": true, and the level \"{}\" of {} spawns {n} of it; a kind with one actor has one in every level that spawns into its pool",
                            kind.file, kind.name, info.names[level], info.file
                        )));
                    }
                }
            }
        }
    }
    Ok(())
}

/// A level spawns no more actors into a pool than it holds.
fn check_spawn_counts(game: &File, pools: &[Pool], kinds: &[Kind], maps: &MapCache) -> Result<(), Failure> {
    for pool in pools {
        let mut per_map: Vec<(&str, Vec<usize>)> = Vec::new();
        for &k in &pool.kinds {
            for s in &kinds[k].spawns {
                let info = &maps.read[&s.map];
                let i = match per_map.iter().position(|(m, _)| *m == s.map) {
                    Some(i) => i,
                    None => {
                        per_map.push((&s.map, vec![0; info.counts.len()]));
                        per_map.len() - 1
                    }
                };
                for t in &s.types {
                    for (level, c) in info.counts.iter().enumerate() {
                        per_map[i].1[level] += c.get(&t.object).copied().unwrap_or(0);
                    }
                }
            }
        }
        for (map, counts) in &per_map {
            for (level, &n) in counts.iter().enumerate() {
                if n > pool.size {
                    return Err(Failure(format!(
                        "{}: the level \"{}\" of {} spawns {n} actors into the pool {}, which holds {}",
                        game.shown, maps.read[*map].names[level], maps.read[*map].file, pool.name, pool.size
                    )));
                }
            }
        }
    }
    Ok(())
}
