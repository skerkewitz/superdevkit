//! A project of the kit: its superdevkit.toml (ADR-6F3CJZBY), read and checked. The Java of
//! `superdevkit.project.Project`, message for message; the keys and what they mean are in its comment and
//! in the book's page on the project file.
//!
//! A picture's C name is its file name without ".png" unless `name` gives one, a level file's its file
//! name without ".map.json", a track's its file name without the extension. Paths are relative to the
//! folder of superdevkit.toml.

use std::collections::HashMap;
use std::fmt;
use std::path::{Component, Path, PathBuf};

use superdevkit_gfx::Mode;

use crate::toml::{self, Table, Value};

pub const FILE: &str = "superdevkit.toml";

/// The compilers of the SNES build (ADR-6HB5FPXW): dampf in the command's Java, or dampfr.
pub const DAMPF: &str = "dampf";
pub const DAMPFR: &str = "dampfr";

/// Where the asset compiler writes a sprite file's sheet.
pub const SHEETS: &str = "build/gen/sprites/";

const TOP: &[&str] = &[
    "name", "superdevkit", "kit", "compiler", "sram", "sources", "include", "graphics", "levels", "assets", "sound", "build",
    "snes", "desktop", "web",
];
/// The keys of [graphics] in the order the Java reads them (its set, sorted).
const GRAPHICS: &[&str] = &["mode7", "palette", "tiles", "tiles2", "tiles8"];
const SOUND: &[&str] = &["sfx", "music"];

/// A project file the kit does not take, with the reason.
#[derive(Debug, Clone, PartialEq)]
pub struct Error(pub String);

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

fn fail<T>(message: impl Into<String>) -> Result<T, Error> {
    Err(Error(message.into()))
}

/// A track of music: its file and its name (MUSIC_ and the name in capitals).
#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    pub file: String,
    pub name: String,
}

impl Track {
    /// A song exported by Krautrecker, a zip (ADR-6G3HKN6P): the SNES plays it on its driver, the desktop
    /// and the web on Rachael's SPC700 (ADR-6G3QXFJ0).
    pub fn krautrecker(&self) -> bool {
        self.file.to_lowercase().ends_with(".zip")
    }
}

/// One picture to convert: how, the PNG, its C name, for mode 7 its first CGRAM colour, and the sprite file
/// whose sheet the asset compiler writes as the PNG, or None for a picture of [graphics].
#[derive(Debug, Clone, PartialEq)]
pub struct Graphic {
    pub mode: Mode,
    pub png: String,
    pub name: String,
    pub first: i32,
    pub sprite: Option<String>,
}

/// A level file and its name: NAME.h, whose macros start with the name in capitals.
#[derive(Debug, Clone, PartialEq)]
pub struct LevelFile {
    pub file: String,
    pub name: String,
}

/// A project, as its superdevkit.toml says.
#[derive(Debug, Clone, PartialEq)]
pub struct Project {
    pub dir: PathBuf,
    pub name: String,
    pub version: Option<String>,
    pub kit: Option<String>,
    pub compiler: String,
    pub sram: i32,
    pub sources: Vec<String>,
    /// None when the file has no `include`
    pub include: Option<Vec<String>>,
    pub graphics: Vec<Graphic>,
    pub maps: Vec<LevelFile>,
    pub assets: Vec<String>,
    pub sfx: Option<String>,
    pub music: Vec<Track>,
    pub before: Vec<String>,
    /// the defines of [snes], [desktop] and [web], each there, empty when not given
    pub defines: HashMap<String, Vec<String>>,
}

/// Reads dir/superdevkit.toml. `kit_version` is the version of the kit that reads it, which the messages
/// about `superdevkit` give as an example.
pub fn read(dir: &Path, kit_version: &str) -> Result<Project, Error> {
    let file = dir.join(FILE);
    if !file.is_file() {
        return fail(format!(
            "no {FILE} in {} (a project of the kit has one: superdevkit init makes it)",
            normalize(&std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf())).display()
        ));
    }
    let text = std::fs::read_to_string(&file).map_err(|e| Error(format!("{}: {e}", file.display())))?;
    let t = toml::parse(FILE, &text).map_err(|e| Error(e.0))?;
    unknown(&t, TOP, "")?;
    let name = string(&t, "name")?;
    let Some(name) = name.filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'))
    else {
        return fail(format!("{FILE}: 'name' is the program's name: letters, digits, _ and - (\"catchme\")"));
    };
    let version = string(&t, "superdevkit")?;
    let kit = string(&t, "kit")?;
    if version.is_none() && kit.is_none() {
        return fail(format!(
            "{FILE}: 'superdevkit' (the kit's version it needs, \"{}\") or 'kit' (a superdevkit folder) is missing",
            major(kit_version)
        ));
    }
    if let Some(v) = &version
        && !is_version(v)
    {
        return fail(format!("{FILE}: 'superdevkit' is a version of two or three numbers (\"{}\")", major(kit_version)));
    }
    let compiler = string(&t, "compiler")?.unwrap_or_else(|| DAMPF.to_string());
    if compiler != DAMPF && compiler != DAMPFR {
        return fail(format!("{FILE}: 'compiler' is \"dampf\" or \"dampfr\", the compiler of the SNES build, not \"{compiler}\""));
    }
    let sram = number(&t, "sram", 0)?;
    if !(0..=32768).contains(&sram) {
        return fail(format!("{FILE}: 'sram' is the bytes of save RAM, 0 to 32768"));
    }
    let sources = strings(&t, "sources")?;
    let include = if t.contains_key("include") { Some(strings(&t, "include")?) } else { None };
    let mut graphics = Vec::new();
    let g = table(&t, "graphics")?;
    unknown(g, GRAPHICS, "[graphics] ")?;
    for &key in GRAPHICS {
        let Some(v) = g.get(key) else { continue };
        let mode = Mode::parse(key).expect("a mode of [graphics]");
        let Some(list) = v.as_array() else {
            return fail(format!("{FILE}: [graphics] {key} is an array of PNG files"));
        };
        for o in list {
            graphics.push(graphic(mode, key, o)?);
        }
    }
    graphics.sort_by_key(|x| order(x.mode));
    let mut maps = Vec::new();
    let l = table(&t, "levels")?;
    unknown(l, &["maps"], "[levels] ")?;
    if let Some(v) = l.get("maps") {
        let Some(list) = v.as_array() else {
            return fail(format!("{FILE}: [levels] maps is an array of level files"));
        };
        for o in list {
            maps.push(level_file(o)?);
        }
    }
    let a = table(&t, "assets")?;
    unknown(a, &["folders"], "[assets] ")?;
    let assets = strings(a, "folders")?;
    if a.contains_key("folders") && assets.is_empty() {
        return fail(format!("{FILE}: [assets] folders names the folders of the asset files ([\"assets\"])"));
    }
    for sprite in sprite_files(dir, &assets)? {
        let sprite_name = java_file_name(&sprite);
        let sname = sprite_name.strip_suffix(".sprite.json").unwrap_or(&sprite_name).to_string();
        if let Some(other) = graphics.iter().find(|o| o.name == sname) {
            return fail(format!(
                "{FILE}: [graphics] {} and the sprite file {sprite} are both called {sname} (give the picture a name: {{ png = ..., name = ... }})",
                other.png
            ));
        }
        // the asset compiler checks the name; one that is no C name fails there
        if is_c_name(&sname) {
            graphics.push(Graphic { mode: Mode::Tiles, png: format!("{SHEETS}{sname}.png"), name: sname, first: 1, sprite: Some(sprite) });
        }
    }
    if sources.is_empty() && assets.is_empty() {
        return fail(format!(
            "{FILE}: 'sources' names the game's C files or folders ([\"src\"]); a game made of asset files alone has [assets]"
        ));
    }
    let s = table(&t, "sound")?;
    unknown(s, SOUND, "[sound] ")?;
    let sfx = string(s, "sfx")?;
    let mut music: Vec<Track> = Vec::new();
    if let Some(v) = s.get("music") {
        let Some(list) = v.as_array() else {
            return fail(format!("{FILE}: [sound] music is an array of files"));
        };
        for o in list {
            let (tfile, tname) = match o {
                Value::String(f) => (f.clone(), None),
                Value::Table(e) => {
                    unknown(e, &["file", "name"], "[sound] music: ")?;
                    let tfile = string(e, "file")?;
                    let tname = string(e, "name")?;
                    let Some(tfile) = tfile else {
                        return fail(format!("{FILE}: [sound] music: an entry without 'file'"));
                    };
                    (tfile, tname)
                }
                _ => return fail(format!("{FILE}: [sound] music: a file or {{ file = ..., name = ... }}")),
            };
            let tname = tname.unwrap_or_else(|| {
                let f = java_file_name(&tfile);
                f.rfind('.').map_or(f.clone(), |dot| f[..dot].to_string())
            });
            if !is_c_name(&tname) {
                return fail(format!(
                    "{FILE}: [sound] music: '{tname}' is no C name; give one: {{ file = \"{tfile}\", name = \"...\" }}"
                ));
            }
            for other in &music {
                if other.name.eq_ignore_ascii_case(&tname) {
                    return fail(format!("{FILE}: [sound] music: two tracks are called {tname}"));
                }
                if same_file_name(&java_file_name(&other.file), &java_file_name(&tfile)) {
                    return fail(format!(
                        "{FILE}: [sound] music: two files are called {} (they go into one folder next to the program)",
                        java_file_name(&tfile)
                    ));
                }
            }
            music.push(Track { file: tfile, name: tname });
        }
        if music.len() > 255 {
            return fail(format!("{FILE}: [sound] music: at most 255 tracks"));
        }
    }
    let b = table(&t, "build")?;
    unknown(b, &["before"], "[build] ")?;
    let before = strings(b, "before")?;
    let mut defines = HashMap::new();
    for group in ["snes", "desktop", "web"] {
        let d = table(&t, group)?;
        unknown(d, &["defines"], &format!("[{group}] "))?;
        let list = strings(d, "defines")?;
        for define in &list {
            if !is_define(define) {
                return fail(format!("{FILE}: [{group}] defines: '{define}' is not NAME or NAME=VALUE without spaces"));
            }
        }
        defines.insert(group.to_string(), list);
    }
    let mut names: Vec<String> = Vec::new();
    for x in &graphics {
        if names.contains(&x.name) {
            return fail(format!("{FILE}: two pictures are called {} (give one a name: {{ png = ..., name = ... }})", x.name));
        }
        names.push(x.name.clone());
    }
    if sfx.is_some() && names.iter().any(|n| n == "sfx") {
        return fail(format!("{FILE}: a picture is called sfx, as the sound effects' files are"));
    }
    if sfx.is_some() {
        names.push("sfx".into());
    }
    if !music.is_empty() {
        names.push("music".into());
    }
    if !assets.is_empty() {
        if names.iter().any(|n| n == "assets") {
            return fail(format!("{FILE}: a picture is called assets, as the files of [assets] are"));
        }
        names.push("assets".into());
    }
    for x in &maps {
        if names.iter().any(|n| n.eq_ignore_ascii_case(&x.name)) {
            return fail(format!(
                "{FILE}: [levels] maps: {}.h is taken by another level file, a picture or the sound (give it a name: {{ map = \"{}\", name = \"...\" }})",
                x.name, x.file
            ));
        }
        names.push(x.name.clone());
    }
    Ok(Project {
        dir: dir.to_path_buf(),
        name,
        version,
        kit,
        compiler,
        sram: sram as i32,
        sources,
        include,
        graphics,
        maps,
        assets,
        sfx,
        music,
        before,
        defines,
    })
}

impl Project {
    /// A path of the project.
    pub fn path(&self, relative: &str) -> PathBuf {
        normalize(&self.dir.join(relative))
    }

    /// build/gen: the converted assets.
    pub fn gen_dir(&self) -> PathBuf {
        self.dir.join("build").join("gen")
    }

    /// The folders the game's headers are in: include, or the folders of the sources.
    pub fn include_dirs(&self) -> Vec<PathBuf> {
        if let Some(include) = &self.include {
            return include.iter().map(|i| self.path(i)).collect();
        }
        let mut out: Vec<PathBuf> = Vec::new();
        for s in &self.sources {
            let p = self.path(s);
            // a file names its folder, anything else is one
            let d = if s.ends_with(".c") { java_parent(&p) } else { Some(p) };
            if let Some(d) = d
                && !out.contains(&d)
            {
                out.push(d);
            }
        }
        out
    }

    /// What [snes], [desktop] (linux and win64) or [web] defines for the game's own files.
    pub fn defines_for(&self, target: &str) -> &[String] {
        let group = if target == "linux" || target == "win64" { "desktop" } else { target };
        self.defines.get(group).map_or(&[], Vec::as_slice)
    }

    /// Whether the build writes anything into build/gen.
    pub fn generates(&self) -> bool {
        !self.graphics.is_empty() || !self.maps.is_empty() || !self.assets.is_empty() || self.sfx.is_some() || !self.music.is_empty()
    }
}

/// The sprite files (*.sprite.json) of the asset folders, sorted, without folders whose names start with a
/// dot: as Java's `Files.walk`, which does not follow a link to a folder.
fn sprite_files(dir: &Path, folders: &[String]) -> Result<Vec<String>, Error> {
    let mut found = Vec::new();
    for f in folders {
        let folder = dir.join(f);
        if !folder.is_dir() {
            continue;
        }
        let Ok(meta) = folder.symlink_metadata() else { continue };
        if meta.file_type().is_symlink() {
            continue; // the walk visits the link alone, which is no regular file
        }
        walk(&folder, &mut Vec::new(), &mut |names: &[String]| {
            let hidden = names.iter().any(|n| n.starts_with('.'));
            let last = names.last().map_or("", String::as_str);
            if !hidden && last.ends_with(".sprite.json") {
                let file: PathBuf = names.iter().fold(folder.clone(), |p, n| p.join(n));
                found.push(java_relativize(dir, &file).replace('\\', "/"));
            }
        })
        .map_err(|e| Error(format!("{}: {e}", folder.display())))?;
    }
    found.sort();
    found.dedup();
    Ok(found)
}

/// Every regular file below `folder` (links to files followed, links to folders not), by its names.
fn walk(folder: &Path, names: &mut Vec<String>, visit: &mut dyn FnMut(&[String])) -> std::io::Result<()> {
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let kind = entry.file_type()?;
        names.push(name);
        if kind.is_dir() {
            walk(&entry.path(), names, visit)?;
        } else if entry.path().is_file() {
            visit(names);
        }
        names.pop();
    }
    Ok(())
}

/// The order the build converts in: tiles, tiles2, tiles8, palette, mode7 (as in the old build scripts).
fn order(m: Mode) -> i32 {
    match m {
        Mode::Tiles => 0,
        Mode::Tiles2 => 1,
        Mode::Tiles8 => 2,
        Mode::Palette => 3,
        Mode::Mode7 => 4,
    }
}

fn graphic(mode: Mode, key: &str, o: &Value) -> Result<Graphic, Error> {
    let (png, name, first) = match o {
        Value::String(p) => (p.clone(), None, 1),
        Value::Table(e) => {
            let known: &[&str] = if mode == Mode::Mode7 { &["png", "name", "first"] } else { &["png", "name"] };
            unknown(e, known, &format!("[graphics] {key}: "))?;
            let png = string(e, "png")?;
            let name = string(e, "name")?;
            let first = number(e, "first", 1)?;
            let Some(png) = png else {
                return fail(format!("{FILE}: [graphics] {key}: an entry without 'png'"));
            };
            (png, name, first)
        }
        _ => return fail(format!("{FILE}: [graphics] {key}: a PNG file or {{ png = ..., name = ... }}")),
    };
    let name = name.unwrap_or_else(|| {
        let file = java_file_name(&png);
        file.strip_suffix(".png").unwrap_or(&file).to_string()
    });
    if !is_c_name(&name) {
        return fail(format!("{FILE}: [graphics] {key}: '{name}' is no C name; give one: {{ png = \"{png}\", name = \"...\" }}"));
    }
    if !(1..=255).contains(&first) {
        return fail(format!("{FILE}: [graphics] mode7: 'first' is the first CGRAM colour, 1 to 255"));
    }
    Ok(Graphic { mode, png, name, first: first as i32, sprite: None })
}

fn level_file(o: &Value) -> Result<LevelFile, Error> {
    let (file, name) = match o {
        Value::String(f) => (f.clone(), None),
        Value::Table(e) => {
            unknown(e, &["map", "name"], "[levels] maps: ")?;
            let file = string(e, "map")?;
            let name = string(e, "name")?;
            let Some(file) = file else {
                return fail(format!("{FILE}: [levels] maps: an entry without 'map'"));
            };
            (file, name)
        }
        _ => return fail(format!("{FILE}: [levels] maps: a level file or {{ map = ..., name = ... }}")),
    };
    let name = name.unwrap_or_else(|| {
        let f = java_file_name(&file);
        let f = f.strip_suffix(".map.json").or_else(|| f.strip_suffix(".json")).unwrap_or(&f);
        f.to_string()
    });
    if !is_c_name(&name) {
        return fail(format!("{FILE}: [levels] maps: '{name}' is no C name; give one: {{ map = \"{file}\", name = \"...\" }}"));
    }
    Ok(LevelFile { file, name })
}

/// "0.6" of "0.6.2".
pub fn major(version: &str) -> String {
    let p: Vec<&str> = version.split('.').collect();
    if p.len() >= 2 { format!("{}.{}", p[0], p[1]) } else { version.to_string() }
}

fn unknown(t: &Table, known: &[&str], place: &str) -> Result<(), Error> {
    for k in t.keys() {
        if !known.contains(&k.as_str()) {
            let mut sorted = known.to_vec();
            sorted.sort_unstable();
            return fail(format!("{FILE}: {place}unknown key '{k}' (known: {})", sorted.join(", ")));
        }
    }
    Ok(())
}

fn string(t: &Table, key: &str) -> Result<Option<String>, Error> {
    match t.get(key) {
        None => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => fail(format!("{FILE}: '{key}' is a string in quotes")),
    }
}

fn number(t: &Table, key: &str, otherwise: i64) -> Result<i64, Error> {
    match t.get(key) {
        None => Ok(otherwise),
        Some(Value::Integer(n)) => Ok(*n),
        Some(_) => fail(format!("{FILE}: '{key}' is a whole number")),
    }
}

fn strings(t: &Table, key: &str) -> Result<Vec<String>, Error> {
    let Some(v) = t.get(key) else { return Ok(Vec::new()) };
    let message = || Error(format!("{FILE}: '{key}' is an array of strings ([\"src\"])"));
    v.as_array()
        .ok_or_else(message)?
        .iter()
        .map(|o| o.as_str().map(str::to_string).ok_or_else(message))
        .collect()
}

fn table<'a>(t: &'a Table, key: &str) -> Result<&'a Table, Error> {
    static EMPTY: std::sync::OnceLock<Table> = std::sync::OnceLock::new();
    match t.get(key) {
        None => Ok(EMPTY.get_or_init(Table::default)),
        Some(Value::Table(m)) => Ok(m),
        Some(_) => fail(format!("{FILE}: '{key}' is a table: [{key}]")),
    }
}

/// `[A-Za-z_][A-Za-z0-9_]*`
pub fn is_c_name(s: &str) -> bool {
    let mut b = s.bytes();
    b.next().is_some_and(|c| c.is_ascii_alphabetic() || c == b'_') && b.all(|c| c.is_ascii_alphanumeric() || c == b'_')
}

/// `[0-9]+\.[0-9]+(\.[0-9]+)?`
fn is_version(s: &str) -> bool {
    let p: Vec<&str> = s.split('.').collect();
    (p.len() == 2 || p.len() == 3) && p.iter().all(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// `[A-Za-z_][A-Za-z0-9_]*(=[^\s"]*)?`, with Java's \s: space, \t, \n, \x0B, \f, \r.
fn is_define(s: &str) -> bool {
    let (name, value) = match s.split_once('=') {
        Some((n, v)) => (n, Some(v)),
        None => (s, None),
    };
    is_c_name(name) && value.is_none_or(|v| !v.contains([' ', '\t', '\n', '\u{0B}', '\u{0C}', '\r', '"']))
}

/// The last name of a path as Java's `Path.getFileName` gives it: "" for an empty path; a path of
/// separators alone, which Java has no name for, gives "" too.
fn java_file_name(path: &str) -> String {
    path.split(|c| c == '/' || (cfg!(windows) && c == '\\')).rfind(|n| !n.is_empty()).unwrap_or("").to_string()
}

/// Two file names, as Java's paths compare them: on Windows without regard to case.
fn same_file_name(a: &str, b: &str) -> bool {
    if cfg!(windows) { a.to_lowercase() == b.to_lowercase() } else { a == b }
}

/// Java's `Path.getParent`: None for a path of one name.
fn java_parent(p: &Path) -> Option<PathBuf> {
    let parent = p.parent()?;
    if parent.as_os_str().is_empty() { None } else { Some(parent.to_path_buf()) }
}

/// Java's `base.relativize(other)`: both normalized, then `..` for each name of `base` past their common
/// start and the rest of `other`.
fn java_relativize(base: &Path, other: &Path) -> String {
    let base = normalize(base);
    let other = normalize(other);
    let b: Vec<Component> = base.components().collect();
    let o: Vec<Component> = other.components().collect();
    let common = b.iter().zip(&o).take_while(|(x, y)| x == y).count();
    let mut names: Vec<String> = vec!["..".to_string(); b.len() - common];
    names.extend(o[common..].iter().map(|c| c.as_os_str().to_string_lossy().into_owned()));
    names.join("/")
}

/// Java's `Path.normalize`: `.` left out, a name and the `..` after it too, by the names alone.
pub fn normalize(p: &Path) -> PathBuf {
    let mut out: Vec<Component> = Vec::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => match out.last() {
                Some(Component::Normal(_)) => {
                    out.pop();
                }
                Some(Component::RootDir | Component::Prefix(_)) => {}
                _ => out.push(c),
            },
            _ => out.push(c),
        }
    }
    out.iter().collect()
}
