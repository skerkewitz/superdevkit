//! The kit's level converter in Rust: a level file (`*.map.json`, which the Map Lab edits;
//! tools/map_lab.md has the format) to a C header of macros for the game. It is the Java of
//! `superdevkit map` (cli/src/main/java/superdevkit/map/MapToC.java) ported method for method, and
//! gives the same header and the same messages in the same order (README.md says how that is
//! checked). The studio's server uses it for the Map Lab: [`check`] gives the build's verdict on a
//! file and the look of every cell, so the page draws what the game gets.
//!
//! Where the Java fails with an exception (a type of object that is no object, with objects of it),
//! this names the mistake instead.

/// The kit's PNG reader, which lives in `superdevkit-gfx`; here so that `superdevkit_map::png` still names it.
pub use superdevkit_gfx::png;
pub mod sprite;

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

use superdevkit_json::{self as json, V, Value, get};

const TILE: i32 = 8;
const RULES: [&str; 4] = ["tiles", "edges", "blocks", "auto"];
const KIND_KEYS: [&str; 10] = ["char", "name", "sheet", "tiles", "edges", "blocks", "auto", "joins", "unique", "palette"];

/// A mistake in a level file or its pictures: what `superdevkit map` prints after "error: ".
#[derive(Debug, Clone, PartialEq)]
pub struct Failure(pub String);

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Where the pictures of a level file are.
#[derive(Clone, Copy)]
pub struct Files<'a> {
    /// the folder their paths start from: that of superdevkit.toml ([`root_of`])
    pub root: &'a Path,
    /// the same folder as the messages name it
    pub shown: &'a Path,
    /// when some, a picture has to lie in this folder, after links: the studio's project
    pub inside: Option<&'a Path>,
}

/// How a cell looks in the header: a block of a sheet (none: the backdrop), mirrored or not.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Look {
    kind: usize,
    sheet: Option<String>,
    palette: Option<String>,
    block: i32,
    mirror_x: bool,
    mirror_y: bool,
}

/// One rule of "auto": the nine cells of its pattern, its blocks, the mirrored forms it fits in.
#[derive(Debug, Clone)]
struct Rule {
    around: [u8; 9],
    blocks: Vec<i32>,
    x: bool,
    y: bool,
}

/// A kind's own key: a number or true and false.
#[derive(Debug, Clone)]
enum Own {
    Number(json::Number),
    Flag(bool),
}

#[derive(Debug, Clone)]
struct Kind {
    name: String,
    id: String,
    c: u8,
    unique: bool,
    sheet: Option<String>,
    palette: Option<String>,
    /// one or three, or none
    blocks: Option<Vec<i32>>,
    /// the rules, or none
    auto: Option<Vec<Rule>>,
    /// by neither, but by `tiles` or `edges`: the game draws such cells itself
    drawn: bool,
    joins: Vec<String>,
    own: Vec<(String, Own)>,
    /// what the studio draws of `tiles` and `edges`, which the header does not look at
    tiles: Option<Vec<Option<i32>>>,
    edges: Option<i32>,
}

/// A list without doubles, in the order things came: Java's LinkedHashSet.
#[derive(Default)]
struct Ordered {
    list: Vec<String>,
    seen: HashSet<String>,
}

impl Ordered {
    fn add(&mut self, s: &str) -> bool {
        if !self.seen.insert(s.to_string()) {
            return false;
        }
        self.list.push(s.to_string());
        true
    }

    fn contains(&self, s: &str) -> bool {
        self.seen.contains(s)
    }
}

/// A picture of the file, as the studio needs to know it.
#[derive(Debug, Clone, PartialEq)]
pub struct Sheet {
    pub name: String,
    /// its path as the file has it
    pub file: String,
    pub width: usize,
    pub height: usize,
    /// its blocks, pieces as large as a cell
    pub blocks: i32,
    /// its 16 colours of 15 bits when it is indexed with colours 0 to 15 only
    pub colours: Option<[u16; 16]>,
}

/// How a cell looks in the studio: a block of a sheet, or its 8 x 8 tiles (`tiles` and `edges`), in
/// a palette (before a level puts another in its place); without a sheet the backdrop.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CellLook {
    pub kind: usize,
    pub sheet: Option<String>,
    pub palette: Option<String>,
    pub block: Option<i32>,
    pub mirror_x: bool,
    pub mirror_y: bool,
    /// the tiles in reading order, none for an empty one
    pub tiles: Option<Vec<Option<i32>>>,
}

/// The looks of one level: a number into [`Looks::looks`] for every cell, row by row.
#[derive(Debug, Clone, PartialEq)]
pub struct LevelLooks {
    pub width: usize,
    pub height: usize,
    pub cells: Vec<Vec<usize>>,
}

/// What the studio draws a level file with.
#[derive(Debug, Clone, PartialEq)]
pub struct Looks {
    pub cell: i32,
    pub sheets: Vec<Sheet>,
    pub looks: Vec<CellLook>,
    /// none for a level whose rows the build refuses
    pub levels: Vec<Option<LevelLooks>>,
    /// each kind as a cell of its own: what a list of the kinds shows
    pub kinds: Vec<CellLook>,
}

/// A level file checked as the build checks it.
pub struct Checked {
    /// none when the file, its pictures or its kinds cannot be read
    pub looks: Option<Looks>,
    /// the header, or the build's first mistake
    pub header: Result<String, Failure>,
}

/// The folder the sheets of a level file are found from: the nearest one above with a
/// superdevkit.toml, or its own (`MapToC.rootOf`).
pub fn root_of(file: &Path) -> PathBuf {
    let own = normalize(&std::path::absolute(file).unwrap_or_else(|_| file.to_path_buf()));
    let own = own.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut p = Some(own.as_path());
    while let Some(dir) = p {
        if dir.join("superdevkit.toml").is_file() {
            return dir.to_path_buf();
        }
        p = dir.parent();
    }
    own
}

/// `.` and `..` taken out without asking the disk, as Java's `Path.normalize`.
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Whether `name` is a C name, as `superdevkit map` wants the header's name.
pub fn is_c_name(name: &str) -> bool {
    let b = name.as_bytes();
    !b.is_empty() && (b[0].is_ascii_alphabetic() || b[0] == b'_') && b.iter().all(|&c| c.is_ascii_alphanumeric() || c == b'_')
}

/// The header NAME.h of a level file's text; `file` names the file in the messages and in the
/// header's first line (its last part).
pub fn convert(text: &str, file: &Path, name: &str, files: Files) -> Result<String, Failure> {
    if !is_c_name(name) {
        return Err(Failure(format!("'{name}' is no C name")));
    }
    let doc = json::parse(text).map_err(|e| Failure(format!("{}: {e}", file.display())))?;
    MapToC::new(file, files, name).header(&doc)
}

/// A level file's text checked as the build checks it (the header named `name`), and the looks of
/// its cells as far as they can be known.
pub fn check(text: &str, file: &Path, name: &str, files: Files) -> Checked {
    if !is_c_name(name) {
        return Checked { looks: None, header: Err(Failure(format!("'{name}' is no C name"))) };
    }
    let doc = match json::parse(text) {
        Ok(d) => d,
        Err(e) => return Checked { looks: None, header: Err(Failure(format!("{}: {e}", file.display()))) },
    };
    let mut m = MapToC::new(file, files, name);
    if let Err(e) = m.read(&doc) {
        return Checked { looks: None, header: Err(e) };
    }
    let looks = Some(m.looks(&doc));
    Checked { looks, header: m.write(&doc) }
}

struct MapToC<'a> {
    file: String,
    file_name: String,
    files: Files<'a>,
    prefix: String,
    /// sheet: how many blocks it has
    blocks_of: HashMap<String, i32>,
    sheets: Vec<Sheet>,
    /// palette, or sheet with one of its own: 16 colours of 15 bits
    colours: HashMap<String, [u16; 16]>,
    /// the names in "palettes"
    palettes: Ordered,
    palette_ids: Ordered,
    /// the palettes the kinds and pictures behind name
    slots: Ordered,
    kinds: Vec<Kind>,
    by_char: HashMap<u8, usize>,
    out: String,
    macros: HashSet<String>,
    cell: i32,
}

impl<'a> MapToC<'a> {
    fn new(file: &Path, files: Files<'a>, name: &str) -> MapToC<'a> {
        let mut palette_ids = Ordered::default();
        palette_ids.add("NONE");
        MapToC {
            file: file.display().to_string(),
            file_name: file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            files,
            prefix: name.to_uppercase(),
            blocks_of: HashMap::new(),
            sheets: vec![],
            colours: HashMap::new(),
            palettes: Ordered::default(),
            palette_ids,
            slots: Ordered::default(),
            kinds: vec![],
            by_char: HashMap::new(),
            out: String::new(),
            macros: HashSet::new(),
            cell: 0,
        }
    }

    // ---- reading ---------------------------------------------------------------------------------

    fn error(&self, at: &Value, message: impl AsRef<str>) -> Failure {
        Failure(format!("{}, line {}: {}", self.file, at.line, message.as_ref()))
    }

    fn object<'v>(&self, v: &'v Value, what: &str) -> Result<&'v [(String, Value)], Failure> {
        v.object().ok_or_else(|| self.error(v, format!("{what} has to be an object")))
    }

    fn array<'v>(&self, v: &'v Value, what: &str) -> Result<&'v [Value], Failure> {
        v.array().ok_or_else(|| self.error(v, format!("{what} has to be a list")))
    }

    fn member<'v>(&self, in_: &'v Value, key: &str) -> Result<&'v Value, Failure> {
        get(self.object(in_, "this")?, key).ok_or_else(|| self.error(in_, format!("\"{key}\" is missing")))
    }

    fn text<'v>(&self, v: &'v Value, what: &str) -> Result<&'v str, Failure> {
        if let V::Str(s) = &v.v { Ok(s) } else { Err(self.error(v, format!("{what} has to be a text"))) }
    }

    fn number(&self, v: &Value, what: &str, min: i64, max: i64) -> Result<i32, Failure> {
        if let V::Number(n) = &v.v
            && let Some(i) = n.whole_times(1)
            && (min..=max).contains(&i64::from(i))
        {
            return Ok(i);
        }
        Err(self.error(v, format!("{what} has to be a whole number from {min} to {max}")))
    }

    fn flag(&self, v: &Value, what: &str) -> Result<bool, Failure> {
        if let V::Bool(b) = v.v { Ok(b) } else { Err(self.error(v, format!("{what} has to be true or false"))) }
    }

    /// "beer tap" as BEER_TAP: the name as the game sees it.
    fn id(&self, at: &Value, name: &str) -> Result<String, Failure> {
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
        let s = s.strip_suffix('_').unwrap_or(s);
        if !s.starts_with(|c: char| c.is_ascii_uppercase()) {
            return Err(self.error(at, format!("\"{name}\" makes no C name: it has to start with a letter of a to z")));
        }
        Ok(s.to_string())
    }

    /// id, and no two names of one list may become the same.
    fn id_in(&self, at: &Value, name: &str, taken: &mut Ordered) -> Result<String, Failure> {
        let s = self.id(at, name)?;
        if !taken.add(&s) {
            return Err(self.error(at, format!("two names become {s} in C, one of them is \"{name}\"")));
        }
        Ok(s)
    }

    fn block(&self, v: &Value, sheet: &str) -> Result<i32, Failure> {
        let n = self.number(v, "a block", 0, 65535)?;
        if n >= self.blocks_of[sheet] {
            return Err(self.error(v, format!("the sheet {sheet} has no block {n}")));
        }
        Ok(n)
    }

    fn sheet(&self, in_: &Value) -> Result<String, Failure> {
        let v = self.member(in_, "sheet")?;
        let s = self.text(v, "\"sheet\"")?;
        if !self.blocks_of.contains_key(s) {
            return Err(self.error(v, format!("no sheet \"{s}\"")));
        }
        Ok(s.to_string())
    }

    /// Whether a picture may be read: it is a file, and in the studio inside the project.
    fn may_read(&self, real: &Path) -> bool {
        if !real.is_file() {
            return false;
        }
        match self.files.inside {
            None => true,
            Some(inside) => real.canonicalize().is_ok_and(|r| r.starts_with(inside)),
        }
    }

    fn read_sheets(&mut self, doc: &Value) -> Result<(), Failure> {
        let Some(sheets) = get(doc.object().unwrap_or_default(), "sheets") else {
            return Ok(());
        };
        for (name, v) in self.object(sheets, "\"sheets\"")? {
            let rel = self.text(v, "a sheet")?;
            let (real, shown) = (self.files.root.join(rel), self.files.shown.join(rel));
            if !self.may_read(&real) {
                return Err(self.error(v, format!("no such picture: {}", shown.display())));
            }
            // a sprite file: its colours, and the size of its first layer, which all its layers have
            let (img, colours) = if sprite::is_sprite(rel) {
                let text = std::fs::read_to_string(&real).map_err(|e| Failure(format!("{}: {e}", shown.display())))?;
                let s = sprite::read(&text, &shown).map_err(Failure)?;
                let png = &s.layers[0].0;
                let (real, shown) = (self.files.root.join(png), self.files.shown.join(png));
                if !self.may_read(&real) {
                    return Err(self.error(v, format!("no such picture: {}", shown.display())));
                }
                let img = png::read_file(&real, &shown).map_err(Failure)?;
                (img, Some(s.palette.iter().map(|c| [c[0], c[1], c[2], 255]).collect::<Vec<_>>()))
            } else {
                let img = png::read_file(&real, &shown).map_err(Failure)?;
                let colours = img.palette.clone().filter(|_| img.indices.iter().all(|&i| i < 16));
                (img, colours)
            };
            let mut ids = std::mem::take(&mut self.palette_ids);
            let taken = self.id_in(v, name, &mut ids);
            self.palette_ids = ids;
            taken?;
            let mut own = None;
            if let Some(palette) = &colours {
                let mut c = [0u16; 16];
                for (i, p) in palette.iter().take(16).enumerate() {
                    c[i] = colour(p[0], p[1], p[2]);
                }
                self.colours.insert(name.clone(), c);
                own = Some(c);
            }
            let cell = self.cell as usize;
            let blocks = ((img.width / cell) * (img.height / cell)) as i32;
            self.blocks_of.insert(name.clone(), blocks);
            self.sheets.retain(|s| s.name != *name);
            self.sheets.push(Sheet { name: name.clone(), file: rel.to_string(), width: img.width, height: img.height, blocks, colours: own });
        }
        Ok(())
    }

    fn read_palettes(&mut self, doc: &Value) -> Result<(), Failure> {
        let Some(all) = get(doc.object().unwrap_or_default(), "palettes") else {
            return Ok(());
        };
        for (name, v) in self.object(all, "\"palettes\"")? {
            // a sheet's name is taken: it names the sheet's own colours
            let mut ids = std::mem::take(&mut self.palette_ids);
            let taken = self.id_in(v, name, &mut ids);
            self.palette_ids = ids;
            taken?;
            let list = self.array(v, "a palette")?;
            if list.is_empty() || list.len() > 16 {
                return Err(self.error(v, format!("palette {name} needs 1 to 16 colours, it has {}", list.len())));
            }
            let mut own = [0u16; 16];
            for (i, c) in list.iter().enumerate() {
                let s = self.text(c, "a colour")?;
                let b = s.as_bytes();
                if b.len() != 7 || b[0] != b'#' || !b[1..].iter().all(u8::is_ascii_hexdigit) {
                    return Err(self.error(c, format!("\"{s}\" is no colour: # and six digits, such as \"#f8c840\"")));
                }
                let rgb = u32::from_str_radix(&s[1..], 16).expect("six hex digits");
                own[i] = colour((rgb >> 16) as u8, (rgb >> 8 & 0xFF) as u8, (rgb & 0xFF) as u8);
            }
            self.palettes.add(name);
            self.colours.insert(name.clone(), own);
        }
        Ok(())
    }

    fn palette_name(&self, v: &Value, name: &str) -> Result<String, Failure> {
        if !self.palettes.contains(name) && !self.blocks_of.contains_key(name) {
            return Err(self.error(v, format!("no palette and no sheet \"{name}\"")));
        }
        Ok(name.to_string())
    }

    /// The palette of a kind or a picture behind: the one it names, or its sheet's.
    fn palette(&mut self, in_: &Value, sheet: &str) -> Result<String, Failure> {
        let name = match in_.object().and_then(|o| get(o, "palette")) {
            None => sheet.to_string(),
            Some(v) => {
                let t = self.text(v, "\"palette\"")?;
                self.palette_name(v, t)?
            }
        };
        self.slots.add(&name);
        Ok(name)
    }

    fn read_kinds(&mut self, doc: &Value) -> Result<(), Failure> {
        let list = self.member(doc, "kinds")?;
        let mut ids = Ordered::default();
        for k in self.array(list, "\"kinds\"")? {
            let name = self.text(self.member(k, "name")?, "\"name\"")?.to_string();
            let c = self.text(self.member(k, "char")?, "\"char\"")?;
            if c.len() != 1 || !(b' '..=b'~').contains(&c.as_bytes()[0]) {
                return Err(self.error(k, format!("kind {name}: \"char\" has to be one ASCII character")));
            }
            let c = c.as_bytes()[0];
            if self.by_char.contains_key(&c) {
                return Err(self.error(k, format!("kind {name}: the character '{}' is taken", c as char)));
            }
            self.by_char.insert(c, self.kinds.len());
            let m = k.object().expect("an object: it has members");
            let rules: Vec<&str> = RULES.into_iter().filter(|r| get(m, r).is_some()).collect();
            if rules.len() > 1 {
                return Err(self.error(k, format!("kind {name} has both \"{}\"", rules.join("\" and \""))));
            }
            let sheet = if rules.is_empty() { None } else { Some(self.sheet(k)?) };
            let (mut blocks, mut auto) = (None, None);
            if let Some(b) = get(m, "blocks") {
                let list = self.blocks(b, sheet.as_deref().expect("a sheet"))?;
                if list.len() != 1 && list.len() != 3 {
                    return Err(self.error(b, format!("kind {name}: \"blocks\" needs 1 block or 3 (top, middle, bottom)")));
                }
                blocks = Some(list);
            } else if let Some(a) = get(m, "auto") {
                let mut rules = vec![];
                for r in self.array(a, "\"auto\"")? {
                    rules.push(self.rule(r, sheet.as_deref().expect("a sheet"))?);
                }
                auto = Some(rules);
            }
            let mut joins = Ordered::default();
            if let Some(j) = get(m, "joins") {
                for j in self.array(j, "\"joins\"")? {
                    joins.add(self.text(j, "a name in \"joins\"")?);
                }
            }
            let own = m
                .iter()
                .filter(|(key, _)| !KIND_KEYS.contains(&key.as_str()))
                .filter_map(|(key, v)| match &v.v {
                    V::Bool(b) => Some((key.clone(), Own::Flag(*b))),
                    V::Number(n) => Some((key.clone(), Own::Number(n.clone()))),
                    _ => None,
                })
                .collect();
            let id = self.id_in(k, &name, &mut ids)?;
            let unique = match get(m, "unique") {
                Some(u) => self.flag(u, "\"unique\"")?,
                None => false,
            };
            let palette = match &sheet {
                Some(s) => Some(self.palette(k, s)?),
                None => None,
            };
            let whole = |v: &Value| if let V::Number(n) = &v.v { n.whole_times(1) } else { None };
            let tiles = get(m, "tiles").and_then(Value::array).map(|t| t.iter().map(whole).collect());
            let edges = get(m, "edges").and_then(whole);
            let drawn = sheet.is_some() && blocks.is_none() && auto.is_none();
            self.kinds.push(Kind { name, id, c, unique, sheet, palette, blocks, auto, drawn, joins: joins.list, own, tiles, edges });
        }
        if self.kinds.is_empty() {
            return Err(self.error(list, "\"kinds\" has to list at least one kind of cell"));
        }
        for k in &self.kinds {
            for j in &k.joins {
                if !self.kinds.iter().any(|o| o.name == *j) {
                    return Err(self.error(list, format!("kind {} joins {j}, which is no kind", k.name)));
                }
            }
        }
        Ok(())
    }

    fn blocks(&self, v: &Value, sheet: &str) -> Result<Vec<i32>, Failure> {
        let mut blocks = vec![];
        for b in self.array(v, "\"blocks\"")? {
            blocks.push(self.block(b, sheet)?);
        }
        if blocks.is_empty() {
            return Err(self.error(v, "\"blocks\" needs at least one block"));
        }
        Ok(blocks)
    }

    fn rule(&self, r: &Value, sheet: &str) -> Result<Rule, Failure> {
        let around = self.text(self.member(r, "around")?, "\"around\"")?;
        let b = around.as_bytes();
        let cell = |i: usize| b"-+?".contains(&b[i]);
        let fits = b.len() == 11 && b[3] == b' ' && b[7] == b' ' && b[5] == b'+' && [0, 1, 2, 4, 6, 8, 9, 10].into_iter().all(cell);
        if !fits {
            return Err(self.error(r, "\"around\" needs three times three of + - ? with a + in the middle"));
        }
        let mirror = r.object().and_then(|o| get(o, "mirror"));
        let m = match mirror {
            None => "",
            Some(v) => self.text(v, "\"mirror\"")?,
        };
        if let Some(v) = mirror
            && !["x", "y", "xy"].contains(&m)
        {
            return Err(self.error(v, "\"mirror\" has to be x, y or xy"));
        }
        let mut cells = [0u8; 9];
        for (i, &c) in b.iter().filter(|&&c| c != b' ').enumerate() {
            cells[i] = c;
        }
        Ok(Rule { around: cells, blocks: self.blocks(self.member(r, "blocks")?, sheet)?, x: m.contains('x'), y: m.contains('y') })
    }

    /// The file, its pictures, its palettes and kinds: what the looks of the cells need.
    fn read(&mut self, doc: &Value) -> Result<(), Failure> {
        self.object(doc, "the file")?;
        self.number(self.member(doc, "map_lab")?, "\"map_lab\", the version of the format,", 1, 1)?;
        let cell = self.member(doc, "cell")?;
        self.cell = self.number(cell, "\"cell\"", i64::from(TILE), 64)?;
        if self.cell % TILE != 0 {
            return Err(self.error(cell, "\"cell\" has to be a multiple of 8"));
        }
        self.read_sheets(doc)?;
        self.read_palettes(doc)?;
        self.read_kinds(doc)
    }

    // ---- how a cell looks ------------------------------------------------------------------------

    /// Whether the cell at (x + dx, y + dy) joins the one at (x, y); none outside the level.
    fn joins(&self, rows: &[Vec<u8>], x: usize, y: usize, dx: i32, dy: i32) -> Option<bool> {
        let (nx, ny) = (x as i64 + i64::from(dx), y as i64 + i64::from(dy));
        if ny < 0 || nx < 0 {
            return None;
        }
        let next = *rows.get(ny as usize)?.get(nx as usize)?;
        let (own, next) = (self.by_char[&rows[y][x]], self.by_char[&next]);
        Some(next == own || self.kinds[own].joins.contains(&self.kinds[next].name))
    }

    fn look(&self, rows: &[Vec<u8>], x: usize, y: usize) -> Look {
        let kind = self.by_char[&rows[y][x]];
        self.look_of(kind, x, y, &|dx, dy| self.joins(rows, x, y, dx, dy))
    }

    fn look_of(&self, kind: usize, x: usize, y: usize, near: &dyn Fn(i32, i32) -> Option<bool>) -> Look {
        let k = &self.kinds[kind];
        if let Some(blocks) = &k.blocks {
            let part = if blocks.len() == 1 || near(0, -1) == Some(false) {
                0
            } else if near(0, 1) == Some(false) {
                2
            } else {
                1
            };
            return Look { kind, sheet: k.sheet.clone(), palette: k.palette.clone(), block: blocks[part], mirror_x: false, mirror_y: false };
        }
        if let Some(auto) = &k.auto {
            for r in auto {
                for m in 0..4 {
                    let (mx, my) = (m & 1 != 0, m & 2 != 0);
                    if (!mx || r.x) && (!my || r.y) && fits(r, mx, my, near) {
                        let block = r.blocks[variant(x as i32, y as i32, r.blocks.len() as u32) as usize];
                        return Look { kind, sheet: k.sheet.clone(), palette: k.palette.clone(), block, mirror_x: mx, mirror_y: my };
                    }
                }
            }
        }
        Look { kind, sheet: None, palette: None, block: 0, mirror_x: false, mirror_y: false }
    }

    /// The looks the levels use, in the order of their kinds, the first one the first kind's.
    fn index(&self, texts: &[Vec<Vec<u8>>]) -> Vec<Look> {
        let mut found: Vec<Look> = vec![];
        let mut seen: HashSet<Look> = HashSet::new();
        let first = self.look_of(0, 0, 0, &|_, _| None);
        seen.insert(first.clone());
        found.push(first);
        for rows in texts {
            for y in 0..rows.len() {
                for x in 0..rows[y].len() {
                    let l = self.look(rows, x, y);
                    if seen.insert(l.clone()) {
                        found.push(l);
                    }
                }
            }
        }
        found.sort_by_key(|l| l.kind);
        found
    }

    /// The studio's look of a cell: the header's, and the tiles of `tiles` and `edges`, which the
    /// game draws itself (drawCell in tools/map_lab.html). A tile of `edges` joins its neighbour
    /// within the cell, and outside the level nothing.
    fn cell_look(&self, rows: &[Vec<u8>], x: usize, y: usize) -> CellLook {
        let l = self.look(rows, x, y);
        let k = &self.kinds[l.kind];
        if !k.drawn {
            let block = l.sheet.is_some().then_some(l.block);
            return CellLook { kind: l.kind, sheet: l.sheet, palette: l.palette, block, mirror_x: l.mirror_x, mirror_y: l.mirror_y, tiles: None };
        }
        let n = (self.cell / TILE) as usize;
        let same = |dx, dy| self.joins(rows, x, y, dx, dy) == Some(true);
        let mut tiles = Vec::with_capacity(n * n);
        for ty in 0..n {
            for tx in 0..n {
                tiles.push(match (&k.tiles, k.edges) {
                    (Some(t), _) => t.get(ty * n + tx).copied().flatten(),
                    (None, Some(e)) => Some(
                        e + i32::from(ty > 0 || same(0, -1))
                            + 2 * i32::from(tx < n - 1 || same(1, 0))
                            + 4 * i32::from(ty < n - 1 || same(0, 1))
                            + 8 * i32::from(tx > 0 || same(-1, 0)),
                    ),
                    (None, None) => None,
                });
            }
        }
        CellLook { kind: l.kind, sheet: k.sheet.clone(), palette: k.palette.clone(), block: None, mirror_x: false, mirror_y: false, tiles: Some(tiles) }
    }

    /// The looks of every level whose rows the build takes.
    fn looks(&self, doc: &Value) -> Looks {
        let mut looks: Vec<CellLook> = vec![];
        let mut index: HashMap<CellLook, usize> = HashMap::new();
        let mut levels = vec![];
        let all = doc.object().and_then(|o| get(o, "levels")).and_then(Value::array).unwrap_or_default();
        for l in all {
            let Ok(rows) = self.rows(l) else {
                levels.push(None);
                continue;
            };
            let cells = (0..rows.len())
                .map(|y| {
                    (0..rows[y].len())
                        .map(|x| {
                            let look = self.cell_look(&rows, x, y);
                            *index.entry(look.clone()).or_insert_with(|| {
                                looks.push(look);
                                looks.len() - 1
                            })
                        })
                        .collect()
                })
                .collect();
            levels.push(Some(LevelLooks { width: rows[0].len(), height: rows.len(), cells }));
        }
        let kinds = self.kinds.iter().map(|k| self.cell_look(&[vec![k.c]], 0, 0)).collect();
        Looks { cell: self.cell, sheets: self.sheets.clone(), looks, levels, kinds }
    }

    // ---- writing ---------------------------------------------------------------------------------

    fn macro_(&mut self, at: &Value, name: &str) -> Result<String, Failure> {
        if !self.macros.insert(name.to_string()) {
            return Err(self.error(at, format!("two things would be called {}_{name} in C; a type of object needs another name", self.prefix)));
        }
        Ok(format!("{}_{name}", self.prefix))
    }

    fn define(&mut self, at: &Value, name: &str, value: impl std::fmt::Display) -> Result<(), Failure> {
        let m = self.macro_(at, name)?;
        self.out.push_str(&format!("#define {m} {value}\n"));
        Ok(())
    }

    /// A list: its count, and NAME_LIST(X) with one X(...) an entry.
    fn list(&mut self, at: &Value, name: &str, comment: &str, entries: &[String]) -> Result<(), Failure> {
        self.out.push_str(&format!("\n/* {comment} */\n"));
        self.define(at, &format!("{name}_COUNT"), entries.len())?;
        let m = self.macro_(at, &format!("{name}_LIST"))?;
        self.out.push_str(&format!("#define {m}(X)"));
        for e in entries {
            self.out.push_str(&format!(" \\\n    X({e})"));
        }
        self.out.push('\n');
        Ok(())
    }

    /// Grids of bytes as one initializer.
    fn grids(&mut self, at: &Value, name: &str, comment: &str, grids: &[Vec<Vec<i32>>]) -> Result<(), Failure> {
        let m = self.macro_(at, name)?;
        let o = &mut self.out;
        o.push_str(&format!("\n/* {comment} */\n#define {m} {{"));
        for g in grids {
            o.push_str(" \\\n    {");
            for row in g {
                o.push_str(" \\\n        { ");
                o.push_str(&row.iter().map(i32::to_string).collect::<Vec<_>>().join(","));
                o.push_str(" },");
            }
            o.push_str(" \\\n    },");
        }
        o.push_str(" \\\n}\n");
        Ok(())
    }

    fn header(&mut self, doc: &Value) -> Result<String, Failure> {
        self.read(doc)?;
        self.write(doc)
    }

    /// The header, after [`read`](Self::read).
    fn write(&mut self, doc: &Value) -> Result<String, Failure> {
        let levels = self.member(doc, "levels")?;
        let all = self.array(levels, "\"levels\"")?;
        if all.is_empty() {
            return Err(self.error(levels, "\"levels\" has to list at least one level"));
        }
        let mut texts = vec![];
        let (mut width, mut height) = (0, 0);
        for l in all {
            let rows = self.rows(l)?;
            width = width.max(rows[0].len());
            height = height.max(rows.len());
            texts.push(rows);
        }
        let p = self.prefix.clone();
        self.out.push_str(&format!("/* Generated by superdevkit map from {}. Do not edit. */\n", self.file_name));
        // not MAZE_H, which a game likes for a height
        self.out.push_str(&format!("#ifndef {p}_MAP_H\n#define {p}_MAP_H\n\n"));
        self.out.push_str("/* The size of the grids in cells: the one of the largest level. */\n");
        self.define(levels, "WIDTH", width)?;
        self.define(levels, "HEIGHT", height)?;
        self.define(levels, "CELL", self.cell)?;

        let mut keys = Ordered::default();
        for k in &self.kinds {
            for (key, _) in &k.own {
                keys.add(key);
            }
        }
        let kinds_value = self.member(doc, "kinds")?;
        let mut key_ids = Ordered::default();
        for k in &keys.list {
            self.id_in(kinds_value, k, &mut key_ids)?;
        }
        let own_names = if keys.list.is_empty() { String::new() } else { format!(", {}", keys.list.join(", ")) };
        let mut kind_list = vec![];
        for k in &self.kinds {
            let palette = match &k.palette {
                None => "NONE".to_string(),
                Some(p) => self.id(doc, p)?,
            };
            kind_list.push(format!("{}, {palette}{}", k.id, own_values(k, &keys.list)));
        }
        self.list(levels, "KIND", &format!("The kinds of cell, by their number in {p}_CELLS: X(KIND, PALETTE{own_names})"), &kind_list)?;

        self.levels(doc, all, &texts)?;
        let found = self.index(&texts);
        let index: HashMap<&Look, usize> = found.iter().enumerate().map(|(i, l)| (l, i)).collect();
        let (mut cells, mut looks) = (vec![], vec![]);
        for rows in &texts {
            let (mut c, mut k) = (vec![vec![0; width]; height], vec![vec![0; width]; height]);
            for y in 0..rows.len() {
                for x in 0..rows[y].len() {
                    c[y][x] = self.by_char[&rows[y][x]] as i32;
                    k[y][x] = *index.get(&self.look(rows, x, y)).unwrap_or(&0) as i32;
                }
            }
            cells.push(c);
            looks.push(k);
        }
        let shape = format!("[{p}_LEVEL_COUNT][{p}_HEIGHT][{p}_WIDTH]");
        let first = self.kinds[0].id.clone();
        self.grids(levels, "CELLS", &format!("The kind of every cell: uint8_t {shape}. A smaller level ends in {first}"), &cells)?;
        if !self.kinds.iter().any(|k| k.drawn) {
            let mut entries = vec![];
            for l in &found {
                let where_ = match &l.sheet {
                    None => "NONE, NONE".to_string(),
                    Some(s) => format!("{}, {}", self.id(doc, s)?, self.id(doc, l.palette.as_deref().unwrap_or_default())?),
                };
                let k = &self.kinds[l.kind];
                entries.push(format!(
                    "{}, {where_}, {}, {}, {}{}",
                    k.id,
                    l.block,
                    i32::from(l.mirror_x),
                    i32::from(l.mirror_y),
                    own_values(k, &keys.list)
                ));
            }
            if entries.len() > 256 {
                return Err(self.error(levels, format!("the cells look in {} different ways, at most 256 fit into a byte a cell", entries.len())));
            }
            let comment = format!("How cells look, by the number in {p}_LOOKS: X(KIND, SHEET, PALETTE, block, mirrored x, mirrored y{own_names})");
            self.list(levels, "LOOK", &comment, &entries)?;
            self.grids(levels, "LOOKS", &format!("The look of every cell, chosen by the kinds' rules: uint8_t {shape}"), &looks)?;
        }
        self.objects(doc, all, &texts)?;
        self.behind(doc)?;
        self.palettes(doc, all)?;
        self.out.push_str("\n#endif\n");
        Ok(std::mem::take(&mut self.out))
    }

    /// A level's rows, each a character a cell.
    fn rows(&self, level: &Value) -> Result<Vec<Vec<u8>>, Failure> {
        let v = self.member(level, "rows")?;
        let mut rows: Vec<Vec<u8>> = vec![];
        for r in self.array(v, "\"rows\"")? {
            let s = self.text(r, "a row")?;
            // lengths in UTF-16 units, as Java counts a string
            let units: Vec<u16> = s.encode_utf16().collect();
            let first = rows.first().map_or(0, Vec::len);
            if units.is_empty() || !rows.is_empty() && units.len() != first {
                return Err(self.error(r, format!("{} cells, the first row has {first}", units.len())));
            }
            for &u in &units {
                if u > 0x7F || !self.by_char.contains_key(&(u as u8)) {
                    let c = char::from_u32(u32::from(u)).unwrap_or('?');
                    return Err(self.error(r, format!("no kind has the character '{c}'")));
                }
            }
            rows.push(units.iter().map(|&u| u as u8).collect());
        }
        if rows.is_empty() {
            return Err(self.error(v, "\"rows\" needs at least one row"));
        }
        for k in &self.kinds {
            let n = rows.iter().flatten().filter(|&&c| c == k.c).count();
            if k.unique && n != 1 {
                return Err(self.error(v, format!("the level needs exactly one {}, it has {n}", k.name)));
            }
        }
        Ok(rows)
    }

    fn levels(&mut self, doc: &Value, all: &[Value], texts: &[Vec<Vec<u8>>]) -> Result<(), Failure> {
        let mut ranges: Vec<(String, (i32, i32))> = vec![];
        if let Some(values) = get(doc.object().unwrap_or_default(), "values") {
            for (key, v) in self.object(values, "\"values\"")? {
                ranges.push((key.clone(), self.range(v, key)?));
            }
        }
        let mut entries = vec![];
        let mut ids = Ordered::default();
        for (i, l) in all.iter().enumerate() {
            let name = match get(l.object().unwrap_or_default(), "name") {
                None => format!("level {}", i + 1),
                Some(n) => self.text(n, "\"name\"")?.to_string(),
            };
            let mut e = self.id_in(l, &name, &mut ids)?;
            e.push_str(&format!(", {}, {}", texts[i][0].len(), texts[i].len()));
            for (key, (min, max)) in &ranges {
                let v = self.member(self.member(l, "values")?, key)?;
                e.push_str(&format!(", {}", self.number(v, key, i64::from(*min), i64::from(*max))?));
            }
            entries.push(e);
        }
        let names: String = ranges.iter().map(|(k, _)| format!(", {k}")).collect();
        self.list(doc, "LEVEL", &format!("The levels: X(NAME, width, height{names})"), &entries)
    }

    fn range(&self, v: &Value, what: &str) -> Result<(i32, i32), Failure> {
        let r = self.array(v, what)?;
        if r.len() != 2 {
            return Err(self.error(v, format!("{what} needs its smallest and its largest number")));
        }
        let min = self.number(&r[0], what, i64::from(i32::MIN), i64::from(i32::MAX))?;
        Ok((min, self.number(&r[1], what, i64::from(min), i64::from(i32::MAX))?))
    }

    /// The objects of every type: a list a type, the levels one after the other, each from left to right.
    fn objects(&mut self, doc: &Value, all: &[Value], texts: &[Vec<Vec<u8>>]) -> Result<(), Failure> {
        let type_of: &[(String, Value)] = match get(doc.object().unwrap_or_default(), "objects") {
            None => &[],
            Some(t) => self.object(t, "\"objects\"")?,
        };
        let mut entries: Vec<Vec<String>> = vec![vec![]; type_of.len()];
        for (i, level) in all.iter().enumerate() {
            let objects: &[Value] = match get(level.object().unwrap_or_default(), "objects") {
                None => &[],
                Some(list) => self.array(list, "\"objects\"")?,
            };
            let (right, bottom) = (texts[i][0].len() as i64 * i64::from(self.cell), texts[i].len() as i64 * i64::from(self.cell));
            let mut placed: Vec<(i32, &str, &Value)> = vec![];
            for o in objects {
                let t = self.text(self.member(o, "type")?, "\"type\"")?;
                if get(type_of, t).is_none() {
                    return Err(self.error(o, format!("no type of object \"{t}\"")));
                }
                placed.push((self.number(self.member(o, "x")?, "\"x\"", 0, right - 1)?, t, o));
            }
            placed.sort_by_key(|p| p.0);
            for (n_type, (key, type_)) in type_of.iter().enumerate() {
                let mut n = 0;
                for &(x, t, o) in &placed {
                    if t == key {
                        n += 1;
                        let rest = self.object_entry(o, key, type_, bottom)?;
                        entries[n_type].push(format!("{i}, {x}{rest}"));
                    }
                }
                if let Some(count) = get(self.object(type_, &format!("the type {key}"))?, "count") {
                    let (min, max) = self.range(count, "\"count\"")?;
                    if n < min || n > max {
                        let want = if min == max { min.to_string() } else { format!("{min} to {max}") };
                        return Err(self.error(level, format!("the level needs {want} of {key}, it has {n}")));
                    }
                }
            }
        }
        for (n_type, (key, type_)) in type_of.iter().enumerate() {
            let t = self.object(type_, &format!("the type {key}"))?;
            let names: String = match get(t, "fields") {
                None => String::new(),
                Some(f) => self.object(f, "\"fields\"")?.iter().map(|(f, _)| format!(", {f}")).collect(),
            };
            let id = self.id(type_, key)?;
            let y = if self.is_line(type_)? { "" } else { ", y" };
            let comment = format!("Every {key}, level by level from left to right, in pixels: X(level, x{y}{names})");
            self.list(type_, &id, &comment, &entries[n_type])?;
        }
        Ok(())
    }

    fn is_line(&self, type_: &Value) -> Result<bool, Failure> {
        match type_.object().and_then(|t| get(t, "line")) {
            None => Ok(false),
            Some(l) => self.flag(l, "\"line\""),
        }
    }

    fn object_entry(&self, o: &Value, key: &str, type_: &Value, bottom: i64) -> Result<String, Failure> {
        let t = self.object(type_, &format!("the type {key}"))?;
        let mut s = String::new();
        if !self.is_line(type_)? {
            s.push_str(&format!(", {}", self.number(self.member(o, "y")?, "\"y\"", 0, bottom - 1)?));
        }
        let Some(fields) = get(t, "fields") else {
            return Ok(s);
        };
        for (f, kind) in self.object(fields, "\"fields\"")? {
            let v = self.member(o, f)?;
            if kind.array().is_some() {
                let (min, max) = self.range(kind, f)?;
                s.push_str(&format!(", {}", self.number(v, f, i64::from(min), i64::from(max))?));
                continue;
            }
            let choices = self.object(kind, f)?;
            let mut ids = Ordered::default();
            for (c, _) in choices {
                self.id_in(kind, c, &mut ids)?;
            }
            let c = self.text(v, f)?;
            if get(choices, c).is_none() {
                return Err(self.error(v, format!("{f} cannot be \"{c}\"")));
            }
            s.push_str(&format!(", {}", self.id(v, c)?));
        }
        Ok(s)
    }

    /// The pictures of the layer behind: their list, and their blocks with bit 7 for mirrored.
    fn behind(&mut self, doc: &Value) -> Result<(), Failure> {
        let Some(behind) = get(doc.object().unwrap_or_default(), "behind") else {
            return Ok(());
        };
        let pictures = self.member(behind, "pictures")?;
        let mut grids: Vec<Vec<Vec<i32>>> = vec![];
        let mut entries = vec![];
        let mut from = -1i64;
        for p in self.array(pictures, "\"pictures\"")? {
            let sheet = self.sheet(p)?;
            let f = self.member(p, "from")?;
            from = i64::from(if from < 0 {
                self.number(f, "\"from\" of the first picture", 0, 0)?
            } else {
                self.number(f, "\"from\"", from + 1, 65535)?
            });
            let sheet_id = self.id(p, &sheet)?;
            let palette = self.palette(p, &sheet)?;
            entries.push(format!("{from}, {sheet_id}, {}", self.id(p, &palette)?));
            let mut rows: Vec<Vec<i32>> = vec![];
            for r in self.array(self.member(p, "rows")?, "\"rows\"")? {
                let mut row = vec![];
                for b in java_split(self.text(r, "a row")?) {
                    let digits = b.strip_suffix('m').unwrap_or(b);
                    if !(1..=5).contains(&digits.len()) || !digits.bytes().all(|c| c.is_ascii_digit()) {
                        return Err(self.error(r, format!("\"{b}\" is no block")));
                    }
                    let n: i32 = digits.parse().expect("digits");
                    if n >= self.blocks_of[&sheet] || n > 127 {
                        return Err(self.error(
                            r,
                            if n > 127 {
                                format!("block {n}: the layer behind can use the first 128 of a sheet")
                            } else {
                                format!("the sheet {sheet} has no block {n}")
                            },
                        ));
                    }
                    row.push(if b.ends_with('m') { n | 0x80 } else { n });
                }
                rows.push(row);
            }
            let first = grids.first().unwrap_or(&rows);
            if rows.is_empty() || rows.len() != first.len() || rows.iter().any(|r| r.len() != first[0].len()) {
                return Err(self.error(p, "the pictures behind have to be equally large, all their rows equally long"));
            }
            grids.push(rows);
        }
        if grids.is_empty() {
            return Err(self.error(pictures, "\"pictures\" needs at least one picture"));
        }
        let p = self.prefix.clone();
        self.list(behind, "BEHIND", "The pictures behind, each from a cell of the level on: X(from, SHEET, PALETTE)", &entries)?;
        self.define(behind, "BEHIND_WIDTH", grids[0][0].len())?;
        self.define(behind, "BEHIND_HEIGHT", grids[0].len())?;
        let comment = format!("Their blocks, bit 7 set for one mirrored left to right: uint8_t [{p}_BEHIND_COUNT][{p}_BEHIND_HEIGHT][{p}_BEHIND_WIDTH]");
        self.grids(behind, "BEHIND", &comment, &grids)
    }

    /// The colours of every palette in use, level by level: a level can put another in the place of one.
    fn palettes(&mut self, doc: &Value, all: &[Value]) -> Result<(), Failure> {
        let mut own = !self.palettes.list.is_empty();
        let mut instead: Vec<HashMap<String, String>> = vec![];
        for l in all {
            let mut other = HashMap::new();
            if let Some(v) = get(l.object().unwrap_or_default(), "palettes") {
                for (key, e) in self.object(v, "\"palettes\" of a level")? {
                    let slot = self.palette_name(v, key)?;
                    let name = self.text(e, "a palette")?;
                    other.insert(slot, self.palette_name(e, name)?);
                }
            }
            own |= !other.is_empty();
            instead.push(other);
        }
        for other in &instead {
            for slot in &self.slots.list {
                let name = other.get(slot).unwrap_or(slot);
                if !self.colours.contains_key(name) {
                    if own {
                        return Err(self.error(doc, format!("the picture of sheet {name} has no palette of 16 colours: only an indexed PNG has")));
                    }
                    return Ok(()); // a picture of 256 colours or without a palette: superdevkit png has them
                }
            }
        }
        if self.slots.list.is_empty() {
            return Ok(());
        }
        let mut entries = vec![];
        for slot in &self.slots.list {
            entries.push(self.id(doc, slot)?);
        }
        self.list(doc, "PALETTE", "The palettes the cells and the pictures behind use: X(PALETTE)", &entries)?;
        let p = self.prefix.clone();
        let m = self.macro_(doc, "PALETTES")?;
        let mut o = format!("\n/* Their colours in every level: uint16_t [{p}_LEVEL_COUNT][{p}_PALETTE_COUNT][16] */\n#define {m} {{");
        for other in &instead {
            o.push_str(" \\\n    {");
            for slot in &self.slots.list {
                let c = self.colours[other.get(slot).unwrap_or(slot)];
                o.push_str(&format!(" \\\n        {{ {} }},", c.iter().map(|c| format!("0x{c:04X}")).collect::<Vec<_>>().join(",")));
            }
            o.push_str(" \\\n    },");
        }
        o.push_str(" \\\n}\n");
        self.out.push_str(&o);
        Ok(())
    }
}

fn colour(r: u8, g: u8, b: u8) -> u16 {
    u16::from(r >> 3) | u16::from(g >> 3) << 5 | u16::from(b >> 3) << 10
}

/// Which of n variants cell (x, y) shows: variant in tools/map_lab.html.
fn variant(x: i32, y: i32, n: u32) -> u32 {
    let h = x.wrapping_mul(374_761_393).wrapping_add(y.wrapping_mul(668_265_263));
    let h = (h ^ ((h as u32) >> 13) as i32).wrapping_mul(1_274_126_177);
    ((h ^ ((h as u32) >> 16) as i32) as u32) % n
}

fn fits(r: &Rule, mx: bool, my: bool, near: &dyn Fn(i32, i32) -> Option<bool>) -> bool {
    for (i, &c) in r.around.iter().enumerate() {
        if c == b'?' || i == 4 {
            continue;
        }
        let (dx, dy) = (i as i32 % 3 - 1, i as i32 / 3 - 1);
        // beyond the edge the kind goes on
        let joins = near(if mx { -dx } else { dx }, if my { -dy } else { dy }) != Some(false);
        if joins != (c == b'+') {
            return false;
        }
    }
    true
}

fn own_values(k: &Kind, keys: &[String]) -> String {
    keys.iter()
        .map(|key| match k.own.iter().find(|(o, _)| o == key).map(|(_, v)| v) {
            None => ", 0".to_string(),
            Some(Own::Flag(b)) => format!(", {}", i32::from(*b)),
            Some(Own::Number(n)) => format!(", {}", n.plain()),
        })
        .collect()
}

/// Java's `String.split(" ")`: no space gives the text itself, empty parts at the end are dropped.
fn java_split(s: &str) -> Vec<&str> {
    if !s.contains(' ') {
        return vec![s];
    }
    let mut parts: Vec<&str> = s.split(' ').collect();
    while parts.last() == Some(&"") {
        parts.pop();
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variant_is_the_labs() {
        // what variant(x, y, n) of tools/map_lab.html gives in node
        for (x, y, n, lab) in [(0, 0, 4, 0), (1, 0, 4, 2), (0, 1, 4, 1), (5, 7, 3, 0), (100, 13, 7, 4), (255, 31, 5, 1), (3000, 200, 11, 6)] {
            assert_eq!(variant(x, y, n), lab, "({x}, {y}) of {n}");
        }
    }

    #[test]
    fn split_is_javas() {
        assert_eq!(java_split(""), vec![""]);
        assert_eq!(java_split("  "), Vec::<&str>::new());
        assert_eq!(java_split("1 2 "), vec!["1", "2"]);
        assert_eq!(java_split(" 1"), vec!["", "1"]);
    }

    #[test]
    fn normalize_is_javas() {
        assert_eq!(normalize(Path::new("/a/./b/../c")), PathBuf::from("/a/c"));
    }
}
