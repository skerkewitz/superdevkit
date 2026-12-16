//! The scenes (ADR-6HDNJ4W5): the screen's setup, the fonts, the scene files with their map, texts, events
//! and states, and the C that plays them: the map's cells and drawing, the texts, the change events of the
//! variables, and `game_init`, `game_tick` and `game_vblank`, the frame rhythm of `sdevkit/loop.h`.
//!
//! A scene is one state of the game: the title, a round. It may play a map of the level file the walkers
//! walk on (one level of it, which a formula chooses), draws its texts, and runs its rows on `enter` and on
//! every `tick`; its states (ready, play, dying) have rows and texts of their own. Its variables start anew
//! when it is entered. The game file's first scene is the one the game starts with; `{ "scene": "play" }`
//! names the one that follows when the tick is done.

use superdevkit_json::{self as json, V, Value};

use crate::behaviour::{self, Ctx, Item, Passes, Place, Src, cast, scene_constant, slots, upper};
use crate::library::Entry;
use crate::{Failure, File, Model, Variable};

/// The screen's setup: the mode, BG1's tiles and map, the sprites' tiles, the palettes. The slice pins the
/// SNES's resources (ADR-6HCWVW94): every scene shares this setup.
#[derive(Debug, Clone)]
pub(crate) struct Screen {
    pub mode: i64,
    pub bg1_tiles: String,
    pub bg1_tiles_at: i64,
    pub bg1_map_at: i64,
    pub sprite_tiles: String,
    pub sprites_at: i64,
    /// the palettes of the background from palette 0: a converted picture's, or a level file's (by its name)
    pub bg_palettes: Vec<String>,
    /// the sprites' palettes from palette 0
    pub sprite_palettes: Vec<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct Font {
    pub name: String,
    /// BG1's tile of the first letter
    pub tile: i64,
    pub letters: Vec<char>,
}

#[derive(Debug, Clone)]
pub(crate) enum TextWhat {
    Text(String),
    Number { var: String, digits: u8 },
}

#[derive(Debug, Clone)]
pub(crate) struct TextItem {
    pub x: i64,
    pub y: i64,
    pub what: TextWhat,
    pub font: usize,
    /// when it shows: tested every tick
    pub shown: Option<Src>,
    pub line: usize,
}

#[derive(Debug, Clone)]
pub(crate) struct SceneMap {
    pub file: String,
    pub level: Src,
    pub x: i64,
    pub y: i64,
    pub drawn: bool,
    pub line: usize,
}

#[derive(Debug, Clone)]
pub(crate) struct SceneState {
    pub name: String,
    /// the animations stand on their first frame
    pub still: bool,
    pub text: Vec<TextItem>,
    pub on: Vec<(String, Vec<Item>)>,
}

#[derive(Debug, Clone)]
pub(crate) struct Scene {
    pub name: String,
    pub file: String,
    pub map: Option<SceneMap>,
    pub still: bool,
    pub text: Vec<TextItem>,
    pub on: Vec<(String, Vec<Item>)>,
    pub states: Vec<SceneState>,
}

// --- reading ---------------------------------------------------------------------------------------------------

/// A VRAM word address: a number, or a text "0x4000".
fn address(file: &File, v: &Value, what: &str) -> Result<i64, Failure> {
    let n = match &v.v {
        V::Str(s) => s
            .strip_prefix("0x")
            .and_then(|h| i64::from_str_radix(h, 16).ok())
            .ok_or_else(|| file.fail(v.line, format!("{what} is a VRAM word address, 16384 or \"0x4000\"")))?,
        _ => file.int(v, what)?,
    };
    if !(0..0x8000).contains(&n) {
        return Err(file.fail(v.line, format!("{what} is a VRAM word address, 0 to 0x7FFF")));
    }
    Ok(n)
}

pub(crate) fn read_screen(file: &File, v: &Value, graphics: &[String]) -> Result<Screen, Failure> {
    let m = file.object(v, "\"screen\"", &["mode", "bg1", "sprites", "palettes"])?;
    let mode = match json::get(m, "mode") {
        Some(x) => file.int_in(x, "the mode", 0, 7)?,
        None => 1,
    };
    let picture = |x: &Value, what: &str| -> Result<String, Failure> {
        let s = file.string(x, what)?;
        if !graphics.is_empty() && !graphics.iter().any(|g| g == s) {
            return Err(file.fail(x.line, format!("{what}: no picture called {s} in [graphics] of superdevkit.toml (it has {})", graphics.join(", "))));
        }
        Ok(s.to_string())
    };
    let bg = json::get(m, "bg1").ok_or_else(|| file.fail(v.line, "\"screen\" has no \"bg1\": { \"tiles\": ..., \"tiles_at\": ..., \"map_at\": ... }"))?;
    let bm = file.object(bg, "\"bg1\"", &["tiles", "tiles_at", "map_at"])?;
    let need =
        |m: &[(String, Value)], k: &str, at: &Value, what: &str| json::get(m, k).cloned().ok_or_else(|| file.fail(at.line, format!("{what} has no \"{k}\"")));
    let bg1_tiles = picture(&need(bm, "tiles", bg, "\"bg1\"")?, "BG1's tiles")?;
    let bg1_tiles_at = address(file, &need(bm, "tiles_at", bg, "\"bg1\"")?, "BG1's tiles_at")?;
    let bg1_map_at = address(file, &need(bm, "map_at", bg, "\"bg1\"")?, "BG1's map_at")?;
    let sp = json::get(m, "sprites").ok_or_else(|| file.fail(v.line, "\"screen\" has no \"sprites\": { \"tiles\": ..., \"at\": ... }"))?;
    let sm = file.object(sp, "\"sprites\"", &["tiles", "at"])?;
    let sprite_tiles = picture(&need(sm, "tiles", sp, "\"sprites\"")?, "the sprites' tiles")?;
    let at_v = need(sm, "at", sp, "\"sprites\"")?;
    let sprites_at = address(file, &at_v, "the sprites' at")?;
    if sprites_at % 0x2000 != 0 {
        return Err(file.fail(at_v.line, "the sprites' tiles start at a multiple of 0x2000 words"));
    }
    let mut bg_palettes = Vec::new();
    let mut sprite_palettes = Vec::new();
    if let Some(p) = json::get(m, "palettes") {
        let pm = file.object(p, "\"palettes\"", &["bg", "sprites"])?;
        for (key, out, most) in [("bg", &mut bg_palettes, 8), ("sprites", &mut sprite_palettes, 8)] {
            if let Some(list) = json::get(pm, key) {
                let a = list.array().ok_or_else(|| file.fail(list.line, format!("the palettes of {key} are a list of pictures, [\"pal_hot\"]")))?;
                if a.len() > most {
                    return Err(file.fail(list.line, format!("{key} has {most} palettes at most")));
                }
                for x in a {
                    out.push(file.string(x, "a palette (a picture of [graphics], or a level file)")?.to_string());
                }
            }
        }
    }
    Ok(Screen { mode, bg1_tiles, bg1_tiles_at, bg1_map_at, sprite_tiles, sprites_at, bg_palettes, sprite_palettes })
}

pub(crate) fn read_fonts(file: &File, v: &Value) -> Result<Vec<Font>, Failure> {
    let m = v.object().ok_or_else(|| file.fail(v.line, "\"fonts\" is an object { \"white\": { \"tile\": 32, \"letters\": \" 0123456789AB...\" } }"))?;
    let mut out = Vec::new();
    for (name, f) in m {
        file.c_name(f, name, "the font")?;
        let fm = file.object(f, &format!("the font {name}"), &["tile", "letters"])?;
        let tile = json::get(fm, "tile").ok_or_else(|| file.fail(f.line, format!("the font {name} has no \"tile\": BG1's tile of its first letter")))?;
        let tile = file.int_in(tile, "the font's tile", 0, 1023)?;
        let lv =
            json::get(fm, "letters").ok_or_else(|| file.fail(f.line, format!("the font {name} has no \"letters\": its letters in the order of its tiles")))?;
        let letters: Vec<char> = file.string(lv, "the letters")?.chars().collect();
        if letters.is_empty() {
            return Err(file.fail(lv.line, "a font has letters"));
        }
        out.push(Font { name: name.clone(), tile, letters });
    }
    Ok(out)
}

fn read_text(file: &File, v: &Value, fonts: &[Font]) -> Result<Vec<TextItem>, Failure> {
    let a = v.array().ok_or_else(|| {
        file.fail(v.line, "\"text\" is a list: { \"at\": [x, y], \"text\": \"SCORE\" } or { \"at\": [x, y], \"number\": \"score\", \"digits\": 6 }")
    })?;
    let mut out = Vec::new();
    for t in a {
        let m = file.object(t, "a text", &["at", "text", "number", "digits", "font", "shown"])?;
        let at = json::get(m, "at")
            .and_then(Value::array)
            .filter(|a| a.len() == 2)
            .ok_or_else(|| file.fail(t.line, "a text has \"at\": [x, y], in tiles of 8 x 8 from the screen's top left"))?;
        let x = file.int_in(&at[0], "x", 0, 31)?;
        let y = file.int_in(&at[1], "y", 0, 31)?;
        let font = match json::get(m, "font") {
            Some(f) => {
                let n = file.string(f, "the font")?;
                fonts.iter().position(|x| x.name == n).ok_or_else(|| file.fail(f.line, format!("there is no font called {n} in the game file's \"fonts\"")))?
            }
            None if fonts.is_empty() => {
                return Err(file.fail(t.line, "a text needs a font, and the game file has no \"fonts\""));
            }
            None => 0,
        };
        let f = &fonts[font];
        let what = match (json::get(m, "text"), json::get(m, "number")) {
            (Some(s), None) => {
                let s = file.string(s, "the text")?;
                if let Some(c) = s.chars().find(|c| !f.letters.contains(c)) {
                    return Err(file.fail(t.line, format!("the font {} has no letter '{c}'", f.name)));
                }
                TextWhat::Text(s.to_string())
            }
            (None, Some(n)) => {
                let digits = match json::get(m, "digits") {
                    Some(d) => file.int_in(d, "the digits", 1, 10)? as u8,
                    None => {
                        return Err(file.fail(t.line, "a number has \"digits\": how many it shows"));
                    }
                };
                let zero = f.letters.iter().position(|&c| c == '0');
                if zero.is_none_or(|z| (0..10).any(|d| f.letters.get(z + d) != char::from_digit(d as u32, 10).as_ref())) {
                    return Err(file.fail(t.line, format!("a number needs the digits 0 to 9 one after another in the font {}", f.name)));
                }
                TextWhat::Number { var: file.string(n, "the number (a variable)")?.to_string(), digits }
            }
            _ => return Err(file.fail(t.line, "a text has \"text\" or \"number\"")),
        };
        let len = match &what {
            TextWhat::Text(s) => s.chars().count() as i64,
            TextWhat::Number { digits, .. } => i64::from(*digits),
        };
        if x + len > 32 {
            return Err(file.fail(t.line, "the text goes past the 32 tiles of a row"));
        }
        let shown = json::get(m, "shown").map(|s| behaviour::src(file, s, "\"shown\"")).transpose()?;
        if shown.is_some() && !f.letters.contains(&' ') {
            return Err(file.fail(t.line, format!("a text with \"shown\" is drawn as spaces while hidden, and the font {} has no space", f.name)));
        }
        out.push(TextItem { x, y, what, font, shown, line: t.line });
    }
    Ok(out)
}

/// How the crate reads the variables of a file (lib.rs's read_variables).
pub(crate) type ReadVariables = dyn Fn(&File, &Value, Option<&str>) -> Result<Vec<Variable>, Failure>;

/// A scene file, and its variables (which the model's list takes).
pub(crate) fn read_scene(name: &str, file: &File, fonts: &[Font], read_vars: &ReadVariables) -> Result<(Scene, Vec<Variable>), Failure> {
    let m = file.object(&file.json, "a scene file", &["scene", "map", "variables", "still", "text", "on", "states"])?;
    file.version(m, "scene")?;
    let map = match json::get(m, "map") {
        Some(v) => {
            let mm = file.object(v, "\"map\"", &["file", "level", "at", "drawn"])?;
            let f = json::get(mm, "file").ok_or_else(|| file.fail(v.line, "\"map\" has no \"file\": a level file of [levels]"))?;
            let level = match json::get(mm, "level") {
                Some(l) => behaviour::src(file, l, "the level")?,
                None => Src { text: "0".to_string(), line: v.line },
            };
            let (x, y) = match json::get(mm, "at") {
                Some(at) => {
                    let a = at.array().filter(|a| a.len() == 2).ok_or_else(|| file.fail(at.line, "\"at\" is [x, y] in pixels, multiples of 8"))?;
                    let x = file.int_in(&a[0], "x", 0, 248)?;
                    let y = file.int_in(&a[1], "y", 0, 248)?;
                    if x % 8 != 0 || y % 8 != 0 {
                        return Err(file.fail(at.line, "the map stands at multiples of 8 pixels, where its tiles are"));
                    }
                    (x, y)
                }
                None => (0, 0),
            };
            let drawn = match json::get(mm, "drawn") {
                Some(d) => match d.v {
                    V::Bool(b) => b,
                    _ => return Err(file.fail(d.line, "\"drawn\" is true or false")),
                },
                None => true,
            };
            Some(SceneMap { file: file.string(f, "the map's file")?.to_string(), level, x, y, drawn, line: v.line })
        }
        None => None,
    };
    let vars = match json::get(m, "variables") {
        Some(v) => read_vars(file, v, Some(name))?,
        None => Vec::new(),
    };
    let text = json::get(m, "text").map(|t| read_text(file, t, fonts)).transpose()?.unwrap_or_default();
    let on = json::get(m, "on").map(|o| behaviour::read_on(file, o, Place::Scene)).transpose()?.unwrap_or_default();
    let mut states = Vec::new();
    if let Some(sv) = json::get(m, "states") {
        let sm = sv
            .object()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| file.fail(sv.line, "\"states\" is an object { \"name\": { ... } }, the first the one the scene starts in"))?;
        for (sname, s) in sm {
            file.c_name(s, sname, "the state")?;
            let stm = file.object(s, &format!("the state {sname}"), &["still", "text", "on"])?;
            states.push(SceneState {
                name: sname.clone(),
                still: behaviour::flag(file, stm, "still")?,
                text: json::get(stm, "text").map(|t| read_text(file, t, fonts)).transpose()?.unwrap_or_default(),
                on: json::get(stm, "on").map(|o| behaviour::read_on(file, o, Place::SceneState)).transpose()?.unwrap_or_default(),
            });
        }
    }
    if states.len() > 255 {
        return Err(file.fail(file.json.line, "at most 255 states"));
    }
    for (n, _) in on.iter().chain(states.iter().flat_map(|s| s.on.iter())) {
        if !["enter", "tick"].contains(&n.as_str()) && !n.starts_with("change ") {
            return Err(file.fail(file.json.line, format!("a scene's events are enter, tick and change VARIABLE, not {n}")));
        }
    }
    let still = behaviour::flag(file, m, "still")?;
    Ok((Scene { name: name.to_string(), file: file.shown.clone(), map, still, text, on, states }, vars))
}

// --- checking ----------------------------------------------------------------------------------------------------

/// The variables whose change a row must notice: a change event's, or one a text shows.
pub(crate) fn setters(model: &Model, game_on: &[(String, Vec<Item>)]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut add = |v: &str| {
        if !out.iter().any(|x| x == v) {
            out.push(v.to_string());
        }
    };
    for (n, _) in game_on.iter().chain(model.scenes.iter().flat_map(|s| s.on.iter())) {
        if let Some(v) = n.strip_prefix("change ") {
            add(v);
        }
    }
    for s in &model.scenes {
        for t in s.text.iter().chain(s.states.iter().flat_map(|st| st.text.iter())) {
            if let TextWhat::Number { var, .. } = &t.what {
                add(var);
            }
        }
    }
    // in the order of the variables, so that the C is the same every time
    model.variables.iter().filter(|v| out.contains(&v.name)).map(|v| v.name.clone()).collect()
}

/// The variables the rows of a list set directly.
fn sets(items: &[Item], out: &mut Vec<String>) {
    for it in items {
        match it {
            Item::Row { then, .. } | Item::Each { then, .. } => sets(then, out),
            Item::Set { target, .. } => out.push(target.clone()),
            _ => {}
        }
    }
}

pub(crate) fn check(model: &Model, game_file: &str) -> Result<(), Failure> {
    let Some(screen) = &model.screen else {
        if let Some(s) = model.scenes.first() {
            return Err(Failure(format!("{}: a scene plays on the screen the game file sets up, and it has no \"screen\"", s.file)));
        }
        return Ok(());
    };
    if model.scenes.is_empty() {
        return Err(Failure(format!("{game_file}: \"screen\" is given, and \"scenes\" names no scene")));
    }
    for s in &model.scenes {
        if let Some(m) = &s.map {
            let Some(w) = model.map.as_ref().filter(|w| w.name == m.file) else {
                return Err(Failure(format!(
                    "{}:{}: the map {}: the scenes play the level file the walkers walk on{}",
                    s.file,
                    m.line,
                    m.file,
                    model.map.as_ref().map(|w| format!(", {}", w.name)).unwrap_or_default()
                )));
            };
            if m.drawn {
                let n = (w.cell / 8) as usize;
                for (k, look) in w.kinds.iter().zip(&w.looks) {
                    if look.other {
                        return Err(Failure(format!(
                            "{}:{}: the kind {k} of {} is drawn by blocks or auto, and the build draws a map's tiles and edges only",
                            s.file, m.line, w.name
                        )));
                    }
                    if let Some(t) = &look.tiles
                        && t.len() != n * n
                    {
                        return Err(Failure(format!(
                            "{}:{}: the kind {k} of {} has {} tiles, and a cell of {} pixels has {}",
                            s.file,
                            m.line,
                            w.name,
                            t.len(),
                            w.cell,
                            n * n
                        )));
                    }
                }
            }
        }
        for t in s.text.iter().chain(s.states.iter().flat_map(|st| st.text.iter())) {
            if let TextWhat::Number { var, .. } = &t.what
                && !model.variables.iter().any(|v| &v.name == var)
            {
                return Err(Failure(format!("{}:{}: the number {var}: there is no variable called {var}", s.file, t.line)));
            }
        }
        for (n, _) in s.on.iter() {
            if let Some(v) = n.strip_prefix("change ")
                && !model.variables.iter().any(|x| x.name == v)
            {
                return Err(Failure(format!("{}: the event {n}: there is no variable called {v}", s.file)));
            }
        }
    }
    for p in screen.bg_palettes.iter().chain(&screen.sprite_palettes) {
        if model.map.as_ref().is_some_and(|w| &w.name == p) && screen.sprite_palettes.contains(p) {
            return Err(Failure(format!("{game_file}: {p} is a level file, whose palettes are the background's")));
        }
    }
    Ok(())
}

/// No change event sets, through others, the variable it is the event of: C would call it in a circle.
pub(crate) fn check_circles(model: &Model, game_on: &[(String, Vec<Item>)], game_file: &str) -> Result<(), Failure> {
    let mut edges: Vec<(String, Vec<String>)> = Vec::new();
    for (n, items) in game_on.iter().chain(model.scenes.iter().flat_map(|s| s.on.iter())) {
        if let Some(v) = n.strip_prefix("change ") {
            let mut out = Vec::new();
            sets(items, &mut out);
            edges.push((v.to_string(), out));
        }
    }
    for (start, _) in &edges {
        let mut seen = vec![start.clone()];
        let mut todo = vec![start.clone()];
        while let Some(v) = todo.pop() {
            for (from, to) in edges.iter().filter(|(f, _)| *f == v) {
                for t in to {
                    if t == start {
                        return Err(Failure(format!(
                            "{game_file}: the event change {start} sets {start} again, by way of change {from}: a change would never end"
                        )));
                    }
                    if !seen.contains(t) {
                        seen.push(t.clone());
                        todo.push(t.clone());
                    }
                }
            }
        }
    }
    Ok(())
}

// --- the C ------------------------------------------------------------------------------------------------------

/// The C of the scenes, the screen and the map, for the module `generate`.
#[derive(Debug, Default)]
pub(crate) struct SceneC {
    pub includes: Vec<String>,
    pub header: Vec<String>,
    /// before the behaviours: the screen's and the map's state and functions, the prototypes
    pub top: Vec<String>,
    /// after the sprites: the texts, the setters, the scenes, the frame rhythm
    pub bottom: Vec<String>,
}

fn scene_ctx<'a>(model: &'a Model, lib: &'a [Entry], passes: &'a [Passes], si: Option<usize>, file: &str) -> Ctx<'a> {
    Ctx { model, lib, kind: None, ptr: "a".to_string(), state: None, passes, scene: si, depth: 0, used: Vec::new(), file: file.to_string() }
}

struct Writer {
    lines: Vec<String>,
}

impl Writer {
    fn l(&mut self, s: impl Into<String>) {
        self.lines.push(s.into());
    }
}

/// The tiles of a text in its font.
fn tiles(font: &Font, s: &str) -> Vec<i64> {
    s.chars().map(|c| font.tile + font.letters.iter().position(|&x| x == c).unwrap_or(0) as i64).collect()
}

fn at(t: &TextItem) -> i64 {
    t.y * 32 + t.x
}

fn len(t: &TextItem) -> i64 {
    match &t.what {
        TextWhat::Text(s) => s.chars().count() as i64,
        TextWhat::Number { digits, .. } => i64::from(*digits),
    }
}

pub(crate) fn generate(model: &Model, lib: &[Entry], passes: &[Passes], compiled: &behaviour::Compiled) -> Result<SceneC, Failure> {
    let mut out = SceneC::default();
    let Some(screen) = &model.screen else {
        return Ok(out);
    };
    let mut used: Vec<String> = Vec::new();
    let map = model.map.as_ref().filter(|w| model.scenes.iter().any(|s| s.map.as_ref().is_some_and(|m| m.file == w.name)));
    let mut top = Writer { lines: Vec::new() };
    let mut bottom = Writer { lines: Vec::new() };

    // includes: the frame rhythm, the layers, the pictures, the songs
    out.includes.push("sdevkit/loop.h".to_string());
    out.includes.push("sdevkit/easy.h".to_string());
    let mut pictures: Vec<&String> = vec![&screen.bg1_tiles, &screen.sprite_tiles];
    for p in screen.bg_palettes.iter().chain(&screen.sprite_palettes) {
        if !model.map.as_ref().is_some_and(|w| &w.name == p) && !pictures.contains(&p) {
            pictures.push(p);
        }
    }
    for p in &pictures {
        out.includes.push(format!("{p}.h"));
    }
    if !model.songs.is_empty() {
        out.includes.push("music.h".to_string());
    }

    // the header: the scenes and their states
    let h = &mut out.header;
    h.push(String::new());
    h.push("/* --- the scenes: game_init, game_tick and game_vblank (sdevkit/loop.h) are the build's -------------- */".to_string());
    h.push(format!("enum {{ {} }};", model.scenes.iter().map(|s| scene_constant(&s.name, None)).collect::<Vec<_>>().join(", ")));
    for s in &model.scenes {
        if !s.states.is_empty() {
            h.push(format!(
                "enum {{ {} }};   /* the states of {} */",
                s.states.iter().map(|st| scene_constant(&s.name, Some(&st.name))).collect::<Vec<_>>().join(", "),
                s.name
            ));
        }
    }
    h.push("extern uint8_t assets_scene;     /* the scene played, SCENE_* */".to_string());
    h.push("extern uint8_t assets_state;     /* its state, when it has states */".to_string());
    h.push("extern uint16_t assets_time;     /* the ticks since the state, or the scene, began */".to_string());

    // the screen's state
    let t = &mut top;
    t.l("");
    t.l("/* --- the screen: BG1's map in RAM, queued for VRAM when it changed; colours queued for CGRAM -------- */");
    t.l("constexpr uint8_t ASSETS_NO_SCENE = 0xFF;");
    t.l("uint8_t assets_scene = ASSETS_NO_SCENE;");
    t.l("uint8_t assets_state;");
    t.l("uint16_t assets_time;");
    t.l("static uint8_t assets_next_scene = ASSETS_NO_SCENE;   /* the scene that follows when the tick is done */");
    t.l("static uint16_t assets_ticks;                       /* every tick since power-on */");
    t.l("static int16_t assets_dx, assets_dy;                 /* where the scene's map stands, and the actors with it */");
    t.l("static uint16_t bg_map[32 * 32];");
    t.l("static uint8_t bg_map_dirty;");
    t.l("static const void *colours_from;");
    t.l("static uint8_t colours_at;");
    t.l("static uint16_t colours_bytes;");
    t.l("static uint8_t colours_dirty;");
    t.l("static uint16_t colours_fill[16];");
    t.l("");
    t.l("/* Colours of the background's palettes (CGRAM first to first + count - 1, at most 16) in one colour, from the next vertical blank on. */");
    t.l("static void assets_colours(uint8_t first, uint8_t count, uint8_t r, uint8_t g, uint8_t b)");
    t.l("{");
    t.l("    if (count > 16) {");
    t.l("        count = 16;");
    t.l("    }");
    t.l("    for (uint8_t i = 0; i < count; i++) {");
    t.l("        colours_fill[i] = SDEVKIT_RGB8(r, g, b);");
    t.l("    }");
    t.l("    colours_from = colours_fill;");
    t.l("    colours_at = first;");
    t.l("    colours_bytes = (uint16_t)(count * 2);");
    t.l("    colours_dirty = 1;");
    t.l("}");

    // the map
    let map_palette = map.and_then(|w| screen.bg_palettes.iter().position(|p| *p == w.name));
    if let Some(w) = map {
        let m = upper(&w.name);
        let n = (w.cell / 8) as usize;
        let draws = model.scenes.iter().any(|s| s.map.as_ref().is_some_and(|x| x.drawn));
        let cells = w.width * w.height;
        let count_t = if cells > 255 { "uint16_t" } else { "uint8_t" };
        t.l("");
        t.l(format!("/* --- the map {}: its cells now, as the scenes play them ------------------------------------------- */", w.name));
        t.l(format!("static const uint8_t {m}_LEVELS[{m}_LEVEL_COUNT][{m}_HEIGHT][{m}_WIDTH] = {m}_CELLS;"));
        if map_palette.is_some() {
            t.l(format!("static const uint16_t {m}_COLOURS[{m}_LEVEL_COUNT][{m}_PALETTE_COUNT][16] = {m}_PALETTES;"));
        }
        t.l(format!("static uint8_t {}_cells[{m}_HEIGHT][{m}_WIDTH];", w.name));
        t.l(format!("static uint8_t {}_level;                         /* the level played, from 0 */", w.name));
        t.l(format!("static {count_t} {}_count[{m}_KIND_COUNT];               /* how many cells of each kind it has now */", w.name));
        t.l(format!(
            "static int8_t {}_first_x[{m}_KIND_COUNT];             /* where each kind is first, in reading order, when the level starts; -1: nowhere */",
            w.name
        ));
        t.l(format!("static int8_t {}_first_y[{m}_KIND_COUNT];", w.name));
        t.l("");
        t.l(format!("uint8_t {}_cell(int8_t x, int8_t y)", w.name));
        t.l("{");
        t.l("    if (x < 0) {");
        t.l(format!("        x = (int8_t)(x + {m}_WIDTH);"));
        t.l(format!("    }} else if (x >= {m}_WIDTH) {{"));
        t.l(format!("        x = (int8_t)(x - {m}_WIDTH);"));
        t.l("    }");
        t.l("    if (y < 0) {");
        t.l(format!("        y = (int8_t)(y + {m}_HEIGHT);"));
        t.l(format!("    }} else if (y >= {m}_HEIGHT) {{"));
        t.l(format!("        y = (int8_t)(y - {m}_HEIGHT);"));
        t.l("    }");
        t.l(format!("    return {}_cells[y][x];", w.name));
        t.l("}");
        t.l("");
        t.l("/* Level `level` (from 0) into the cells, with the count of every kind and where each is first. */");
        t.l(format!("static void {}_load(uint8_t level)", w.name));
        t.l("{");
        t.l(format!("    {}_level = level;", w.name));
        t.l(format!("    memset({}_count, 0, sizeof {}_count);", w.name, w.name));
        t.l(format!("    memset({}_first_x, 0xFF, sizeof {}_first_x);", w.name, w.name));
        t.l(format!("    memset({}_first_y, 0xFF, sizeof {}_first_y);", w.name, w.name));
        t.l(format!("    for (uint8_t y = 0; y < {m}_HEIGHT; y++) {{"));
        t.l(format!("        for (uint8_t x = 0; x < {m}_WIDTH; x++) {{"));
        t.l(format!("            uint8_t k = {m}_LEVELS[level][y][x];"));
        t.l("");
        t.l(format!("            {}_cells[y][x] = k;", w.name));
        t.l(format!("            if ({}_count[k] == 0) {{", w.name));
        t.l(format!("                {}_first_x[k] = (int8_t)x;", w.name));
        t.l(format!("                {}_first_y[k] = (int8_t)y;", w.name));
        t.l("            }");
        t.l(format!("            {}_count[k]++;", w.name));
        t.l("        }");
        t.l("    }");
        t.l("}");
        if let Some(pi) = map_palette {
            t.l("");
            t.l(format!("/* The level's palettes into the background's from palette {pi}, in the next vertical blank. */"));
            t.l(format!("static void {}_colours()", w.name));
            t.l("{");
            t.l(format!("    colours_from = {m}_COLOURS[{}_level];", w.name));
            t.l(format!("    colours_at = {};", pi * 16));
            t.l(format!("    colours_bytes = sizeof {m}_COLOURS[0];"));
            t.l("    colours_dirty = 1;");
            t.l("}");
        }
        if draws {
            let at = model.scenes.iter().filter_map(|s| s.map.as_ref()).find(|x| x.drawn).expect("one draws it");
            if model.scenes.iter().filter_map(|s| s.map.as_ref()).filter(|x| x.drawn).any(|x| x.x != at.x || x.y != at.y) {
                return Err(Failure(format!("{}:{}: the scenes draw the map at one place, [{}, {}]", model.scenes[0].file, at.line, at.x, at.y)));
            }
            let (tx, ty) = (at.x / 8, at.y / 8);
            let tile_rows: Vec<String> = w
                .looks
                .iter()
                .zip(&w.kinds)
                .map(|(l, k)| {
                    let ts: Vec<String> = (0..n * n).map(|i| l.tiles.as_ref().and_then(|t| t.get(i).copied().flatten()).unwrap_or(0).to_string()).collect();
                    format!("    {{ {} }},   /* {k} */", ts.join(", "))
                })
                .collect();
            let edges: Vec<String> = w.looks.iter().map(|l| l.edges.map_or("-1".to_string(), |e| e.to_string())).collect();
            let joins = w.looks.iter().any(|l| !l.joins.is_empty());
            t.l("");
            t.l(format!("/* The tiles of each kind of cell, {n} x {n} a cell in reading order; and the first of 16 tiles a kind is drawn with by its neighbours, -1 for none. */"));
            t.l(format!("static const uint16_t {m}_TILES[{m}_KIND_COUNT][{}] = {{", n * n));
            for r in tile_rows {
                t.l(r);
            }
            t.l("};");
            t.l(format!("static const int16_t {m}_EDGES[{m}_KIND_COUNT] = {{ {} }};", edges.join(", ")));
            if joins {
                t.l("/* Which kinds a kind joins, beside its own. */");
                t.l(format!("static const uint8_t {m}_JOINS[{m}_KIND_COUNT][{m}_KIND_COUNT] = {{"));
                for l in &w.looks {
                    let row: Vec<&str> = w.kinds.iter().map(|k| if l.joins.contains(k) { "1" } else { "0" }).collect();
                    t.l(format!("    {{ {} }},", row.join(", ")));
                }
                t.l("};");
            }
            t.l("");
            t.l(format!("/* Whether the cell (x, y) joins a cell of kind k: in the map, and of its kind{}. */", if joins { " or one it joins" } else { "" }));
            t.l(format!("static uint8_t {}_joins(uint8_t k, int8_t x, int8_t y)", w.name));
            t.l("{");
            t.l(format!("    if (x < 0 || x >= {m}_WIDTH || y < 0 || y >= {m}_HEIGHT) {{"));
            t.l("        return 0;");
            t.l("    }");
            if joins {
                t.l(format!("    return {}_cells[y][x] == k || {m}_JOINS[k][{}_cells[y][x]];", w.name, w.name));
            } else {
                t.l(format!("    return {}_cells[y][x] == k;", w.name));
            }
            t.l("}");
            t.l("");
            t.l(format!("/* The {} tiles of the cell (x, y) into BG1's map. */", n * n));
            t.l(format!("static void {}_draw_cell(int8_t x, int8_t y)", w.name));
            t.l("{");
            t.l(format!("    uint8_t k = {}_cells[y][x];", w.name));
            t.l(format!("    uint16_t *t = &bg_map[({ty} + y * {n}) * 32 + {tx} + x * {n}];"));
            t.l("");
            t.l(format!("    if ({m}_EDGES[k] >= 0) {{"));
            t.l(format!("        uint8_t up = {}_joins(k, x, (int8_t)(y - 1));", w.name));
            t.l(format!("        uint8_t right = {}_joins(k, (int8_t)(x + 1), y);", w.name));
            t.l(format!("        uint8_t down = {}_joins(k, x, (int8_t)(y + 1));", w.name));
            t.l(format!("        uint8_t left = {}_joins(k, (int8_t)(x - 1), y);", w.name));
            t.l("");
            t.l(format!("        for (uint8_t ty = 0; ty < {n}; ty++) {{"));
            t.l(format!("            for (uint8_t tx = 0; tx < {n}; tx++) {{"));
            t.l(format!(
                "                t[ty * 32 + tx] = (uint16_t)({m}_EDGES[k] + (ty > 0 || up) + ((tx < {} || right) << 1) + ((ty < {} || down) << 2) + ((tx > 0 || left) << 3));",
                n - 1,
                n - 1
            ));
            t.l("            }");
            t.l("        }");
            t.l("    } else {");
            t.l(format!("        for (uint8_t ty = 0; ty < {n}; ty++) {{"));
            t.l(format!("            for (uint8_t tx = 0; tx < {n}; tx++) {{"));
            t.l(format!("                t[ty * 32 + tx] = {m}_TILES[k][ty * {n} + tx];"));
            t.l("            }");
            t.l("        }");
            t.l("    }");
            t.l("    bg_map_dirty = 1;");
            t.l("}");
            t.l("");
            t.l(format!("static void {}_draw()", w.name));
            t.l("{");
            t.l(format!("    for (int8_t y = 0; y < {m}_HEIGHT; y++) {{"));
            t.l(format!("        for (int8_t x = 0; x < {m}_WIDTH; x++) {{"));
            t.l(format!("            {}_draw_cell(x, y);", w.name));
            t.l("        }");
            t.l("    }");
            t.l("}");
            t.l("");
            t.l("/* A cell of the map becomes kind k: the counts, and its tiles (and its neighbours', where edges join). */");
            t.l(format!("static void {}_set_cell(int8_t x, int8_t y, uint8_t k)", w.name));
            t.l("{");
            t.l("    uint8_t old;");
            t.l("");
            t.l(format!("    if (x < 0 || x >= {m}_WIDTH || y < 0 || y >= {m}_HEIGHT) {{"));
            t.l("        return;");
            t.l("    }");
            t.l(format!("    old = {}_cells[y][x];", w.name));
            t.l(format!("    {}_cells[y][x] = k;", w.name));
            t.l(format!("    {}_count[old]--;", w.name));
            t.l(format!("    {}_count[k]++;", w.name));
            t.l(format!("    {}_draw_cell(x, y);", w.name));
            t.l(format!("    if ({m}_EDGES[old] >= 0 || {m}_EDGES[k] >= 0) {{"));
            for (dx, dy) in [(0, -1), (1, 0), (0, 1), (-1, 0)] {
                let nx = if dx == 0 { "x".to_string() } else { format!("(int8_t)(x {} 1)", if dx > 0 { "+" } else { "-" }) };
                let ny = if dy == 0 { "y".to_string() } else { format!("(int8_t)(y {} 1)", if dy > 0 { "+" } else { "-" }) };
                let test = match (dx, dy) {
                    (0, -1) => "y > 0".to_string(),
                    (1, 0) => format!("x < {m}_WIDTH - 1"),
                    (0, 1) => format!("y < {m}_HEIGHT - 1"),
                    _ => "x > 0".to_string(),
                };
                t.l(format!("        if ({test}) {{"));
                t.l(format!("            {}_draw_cell({nx}, {ny});", w.name));
                t.l("        }");
            }
            t.l("    }");
            t.l("}");
        } else {
            t.l("");
            t.l(format!("static void {}_set_cell(int8_t x, int8_t y, uint8_t k)", w.name));
            t.l("{");
            t.l(format!("    if (x < 0 || x >= {m}_WIDTH || y < 0 || y >= {m}_HEIGHT) {{"));
            t.l("        return;");
            t.l("    }");
            t.l(format!("    {}_count[{}_cells[y][x]]--;", w.name, w.name));
            t.l(format!("    {}_cells[y][x] = k;", w.name));
            t.l(format!("    {}_count[k]++;", w.name));
            t.l("}");
        }
    }

    // prototypes: the setters, the scenes' states, the touches
    t.l("");
    for v in &model.setters {
        let var = model.variables.iter().find(|x| &x.name == v).expect("a setter's variable");
        t.l(format!("static void assets_set_{v}({} v);   /* {v} to v, and what follows when it changes */", var.c()));
    }
    for s in model.scenes.iter().filter(|s| !s.states.is_empty()) {
        t.l(format!("static void {}_go(uint8_t state);   /* the scene {} into another of its states */", s.name, s.name));
    }

    // --- the bottom: the touches, the texts, the setters, the scenes, the frame rhythm
    let b = &mut bottom;
    let touches = compiled.touches.clone();
    if !touches.is_empty() {
        b.l("");
        b.l("/* --- touching: each touch event for each actor whose hitbox meets the one actor's; once the scene's state changes, no more this tick --- */");
        b.l("static void assets_touches()");
        b.l("{");
        b.l("    uint8_t state = assets_state;");
        for (ki, oi, f) in &touches {
            let k = &model.kinds[*ki];
            let o = &model.kinds[*oi];
            let size = i64::from(model.sprite_size);
            let hb = k.behaviour.hitbox.unwrap_or([0, 0, size, size]);
            let ob = o.behaviour.hitbox.unwrap_or([0, 0, size, size]);
            // the boxes meet when -(hb.x + hb.w - ob.x) < dx < ob.x + ob.w - hb.x, dx = a->x - o.x
            let (lox, hix) = (-(hb[0] + hb[2] - ob[0]), ob[0] + ob[2] - hb[0]);
            let (loy, hiy) = (-(hb[1] + hb[3] - ob[1]), ob[1] + ob[3] - hb[1]);
            let (pi, from, to) = slots(model, *ki);
            let pool = &model.pools[pi];
            let ty = crate::generate::type_name(pool);
            b.l("");
            b.l(format!("    for (uint8_t i = {from}; i < {to}; i++) {{"));
            b.l(format!("        {ty} *a = &{}_pool[i];", pool.name));
            b.l(format!("        int16_t dx = (int16_t)(a->x - {}.x);", o.name));
            b.l(format!("        int16_t dy = (int16_t)(a->y - {}.y);", o.name));
            b.l("");
            b.l(format!("        if (a->kind == KIND_{} && dx > {lox} && dx < {hix} && dy > {loy} && dy < {hiy}) {{", upper(&k.name)));
            b.l(format!("            {f}(a);"));
            b.l("            if (assets_state != state) {");
            b.l("                return;");
            b.l("            }");
            b.l("        }");
            b.l("    }");
        }
        b.l("}");
    }

    // the texts
    let mut text_ids: Vec<(usize, Option<usize>, usize)> = Vec::new(); // (scene, state, item) with "shown"
    b.l("");
    b.l("/* --- the texts ------------------------------------------------------------------------------- */");
    b.l("static void put_text(uint16_t at, const uint16_t *tiles, uint8_t n)");
    b.l("{");
    b.l("    for (uint8_t i = 0; i < n; i++) {");
    b.l("        bg_map[at + i] = tiles[i];");
    b.l("    }");
    b.l("    bg_map_dirty = 1;");
    b.l("}");
    b.l("");
    b.l("static void put_number(uint16_t at, uint32_t value, uint8_t digits, uint16_t zero)");
    b.l("{");
    b.l("    for (uint8_t i = digits; i > 0; i--) {");
    b.l("        bg_map[at + i - 1] = (uint16_t)(zero + value % 10);");
    b.l("        value /= 10;");
    b.l("    }");
    b.l("    bg_map_dirty = 1;");
    b.l("}");
    b.l("");
    b.l("static void put_fill(uint16_t at, uint16_t tile, uint8_t n)");
    b.l("{");
    b.l("    for (uint8_t i = 0; i < n; i++) {");
    b.l("        bg_map[at + i] = tile;");
    b.l("    }");
    b.l("    bg_map_dirty = 1;");
    b.l("}");
    let text_name = |si: usize, st: Option<usize>, i: usize| match st {
        Some(st) => format!("TEXT_{}_{}_{i}", upper(&model.scenes[si].name), upper(&model.scenes[si].states[st].name)),
        None => format!("TEXT_{}_{i}", upper(&model.scenes[si].name)),
    };
    for (si, s) in model.scenes.iter().enumerate() {
        let lists: Vec<(Option<usize>, &Vec<TextItem>)> =
            std::iter::once((None, &s.text)).chain(s.states.iter().enumerate().map(|(i, st)| (Some(i), &st.text))).collect();
        for (st, items) in lists {
            for (i, item) in items.iter().enumerate() {
                if item.shown.is_some() {
                    text_ids.push((si, st, i));
                }
                if let TextWhat::Text(txt) = &item.what {
                    let ts: Vec<String> = tiles(&model.fonts[item.font], txt).iter().map(|x| x.to_string()).collect();
                    b.l(format!("static const uint16_t {}[{}] = {{ {} }};   /* {txt} */", text_name(si, st, i), ts.len(), ts.join(", ")));
                }
            }
        }
    }
    if !text_ids.is_empty() {
        b.l(format!("static uint8_t text_shown[{}];   /* of the texts with \"shown\": 0, 1, or 2 before they are drawn */", text_ids.len()));
    }
    let draw_item = |si: usize, st: Option<usize>, i: usize, item: &TextItem, ind: &str| -> String {
        let font = &model.fonts[item.font];
        match &item.what {
            TextWhat::Text(_) => format!("{ind}put_text({}, {}, {});", at(item), text_name(si, st, i), len(item)),
            TextWhat::Number { var, digits } => {
                let zero = font.tile + font.letters.iter().position(|&c| c == '0').unwrap_or(0) as i64;
                format!("{ind}put_number({}, {var}, {digits}, {zero});", at(item))
            }
        }
    };
    let hide_item = |item: &TextItem, ind: &str| -> String {
        let font = &model.fonts[item.font];
        let space = font.tile + font.letters.iter().position(|&c| c == ' ').unwrap_or(0) as i64;
        format!("{ind}put_fill({}, {space}, {});", at(item), len(item))
    };

    // the setters: a variable's new value, the texts that show it, its change events
    for v in &model.setters {
        let var = model.variables.iter().find(|x| &x.name == v).expect("a setter's variable");
        b.l("");
        b.l(format!("static void assets_set_{v}({} v)", var.c()));
        b.l("{");
        b.l(format!("    if (v == {v}) {{"));
        b.l("        return;");
        b.l("    }");
        b.l(format!("    {v} = v;"));
        for (si, s) in model.scenes.iter().enumerate() {
            let lists: Vec<(Option<usize>, &Vec<TextItem>)> =
                std::iter::once((None, &s.text)).chain(s.states.iter().enumerate().map(|(i, st)| (Some(i), &st.text))).collect();
            for (st, items) in lists {
                for (i, item) in items.iter().enumerate() {
                    if !matches!(&item.what, TextWhat::Number { var, .. } if var == v) {
                        continue;
                    }
                    let mut cond = format!("assets_scene == {}", scene_constant(&s.name, None));
                    if let Some(st) = st {
                        cond.push_str(&format!(" && assets_state == {}", scene_constant(&s.name, Some(&s.states[st].name))));
                    }
                    if item.shown.is_some() {
                        let id = text_ids.iter().position(|x| *x == (si, st, i)).expect("listed");
                        cond.push_str(&format!(" && text_shown[{id}] == 1"));
                    }
                    b.l(format!("    if ({cond}) {{"));
                    b.l(draw_item(si, st, i, item, "        "));
                    b.l("    }");
                }
            }
        }
        let event = format!("change {v}");
        if let Some((_, items)) = model.game_on.iter().find(|(n, _)| *n == event) {
            let mut ctx = scene_ctx(model, lib, passes, None, &model.game_file);
            let mut lines = Vec::new();
            ctx.items(items, "    ", &mut lines)?;
            used.extend(ctx.used);
            for l in lines {
                b.l(l);
            }
        }
        for (si, s) in model.scenes.iter().enumerate() {
            if let Some((_, items)) = s.on.iter().find(|(n, _)| *n == event) {
                let mut ctx = scene_ctx(model, lib, passes, Some(si), &s.file);
                let mut lines = Vec::new();
                ctx.items(items, "        ", &mut lines)?;
                used.extend(ctx.used);
                b.l(format!("    if (assets_scene == {}) {{", scene_constant(&s.name, None)));
                for l in lines {
                    b.l(l);
                }
                b.l("    }");
            }
        }
        b.l("}");
    }

    // the scenes
    let map_at = screen.bg1_map_at;
    for (si, s) in model.scenes.iter().enumerate() {
        let sc = scene_constant(&s.name, None);
        let rows = |items: &[Item], ind: &str, used: &mut Vec<String>| -> Result<Vec<String>, Failure> {
            let mut ctx = scene_ctx(model, lib, passes, Some(si), &s.file);
            let mut lines = Vec::new();
            ctx.items(items, ind, &mut lines)?;
            used.extend(ctx.used);
            Ok(lines)
        };
        // the states: what leaving one redraws, what entering one draws and does
        if !s.states.is_empty() {
            b.l("");
            b.l(format!("static void {}_go(uint8_t state)", s.name));
            b.l("{");
            let leaving: Vec<(usize, &SceneState)> = s.states.iter().enumerate().filter(|(_, st)| !st.text.is_empty()).collect();
            if !leaving.is_empty() {
                b.l("    switch (assets_state) {   /* what the old state's texts covered */");
                for (_, st) in &leaving {
                    b.l(format!("    case {}:", scene_constant(&s.name, Some(&st.name))));
                    for item in &st.text {
                        for l in under(model, s, item) {
                            b.l(format!("        {l}"));
                        }
                    }
                    b.l("        break;");
                }
                b.l("    }");
            }
            b.l("    assets_state = state;");
            b.l("    assets_time = 0;");
            b.l("    switch (state) {");
            for (sti, st) in s.states.iter().enumerate() {
                b.l(format!("    case {}:", scene_constant(&s.name, Some(&st.name))));
                for (i, item) in st.text.iter().enumerate() {
                    match &item.shown {
                        Some(_) => {
                            let id = text_ids.iter().position(|x| *x == (si, Some(sti), i)).expect("listed");
                            b.l(format!("        text_shown[{id}] = 2;"));
                        }
                        None => b.l(draw_item(si, Some(sti), i, item, "        ")),
                    }
                }
                if let Some((_, items)) = st.on.iter().find(|(n, _)| n == "enter") {
                    for l in rows(items, "        ", &mut used)? {
                        b.l(l);
                    }
                }
                b.l("        break;");
            }
            b.l("    }");
            b.l("}");
        }
        // entering the scene
        b.l("");
        b.l(format!("static void {}_enter()", s.name));
        b.l("{");
        b.l(format!("    assets_scene = {sc};"));
        b.l("    assets_state = ASSETS_NO_SCENE;");
        for v in model.variables.iter().filter(|v| v.scene.as_deref() == Some(&s.name)) {
            b.l(format!("    {} = {};", v.name, v.start));
        }
        b.l("    memset(bg_map, 0, sizeof bg_map);");
        b.l("    bg_map_dirty = 1;");
        if let Some(m) = &s.map {
            let w = model.map.as_ref().expect("checked");
            let mut ctx = scene_ctx(model, lib, passes, Some(si), &s.file);
            let level = ctx.formula(&m.level, None)?;
            used.extend(ctx.used);
            b.l(format!("    {}_load((uint8_t)({} % {}_LEVEL_COUNT));", w.name, cast("uint8_t", level), upper(&w.name)));
            b.l(format!("    assets_dx = {};", m.x));
            b.l(format!("    assets_dy = {};", m.y));
            if m.drawn {
                b.l(format!("    {}_draw();", w.name));
                if map_palette.is_some() {
                    b.l(format!("    {}_colours();", w.name));
                }
            }
        } else {
            b.l("    assets_dx = 0;");
            b.l("    assets_dy = 0;");
        }
        for (i, item) in s.text.iter().enumerate() {
            match &item.shown {
                Some(_) => {
                    let id = text_ids.iter().position(|x| *x == (si, None, i)).expect("listed");
                    b.l(format!("    text_shown[{id}] = 2;"));
                }
                None => b.l(draw_item(si, None, i, item, "    ")),
            }
        }
        b.l("    assets_time = 0;");
        if let Some((_, items)) = s.on.iter().find(|(n, _)| n == "enter") {
            for l in rows(items, "    ", &mut used)? {
                b.l(l);
            }
        }
        if let Some(first) = s.states.first() {
            b.l(format!("    {}_go({});", s.name, scene_constant(&s.name, Some(&first.name))));
        }
        b.l("}");
        // a tick of the scene
        b.l("");
        b.l(format!("static void {}_tick()", s.name));
        b.l("{");
        b.l("    assets_time++;");
        if let Some((_, items)) = s.on.iter().find(|(n, _)| n == "tick") {
            for l in rows(items, "    ", &mut used)? {
                b.l(l);
            }
        }
        let ticking: Vec<(usize, &SceneState)> = s.states.iter().enumerate().filter(|(_, st)| st.on.iter().any(|(n, _)| n == "tick")).collect();
        if !ticking.is_empty() {
            b.l("    switch (assets_state) {");
            for (_, st) in ticking {
                b.l(format!("    case {}:", scene_constant(&s.name, Some(&st.name))));
                let items = &st.on.iter().find(|(n, _)| n == "tick").expect("filtered").1;
                for l in rows(items, "        ", &mut used)? {
                    b.l(l);
                }
                b.l("        break;");
            }
            b.l("    }");
        }
        b.l("}");
    }
    let _ = map_at;

    // the texts with "shown", every tick
    if !text_ids.is_empty() {
        b.l("");
        b.l("/* The texts with \"shown\": drawn when they come, spaces when they go. */");
        b.l("static void assets_texts()");
        b.l("{");
        for (id, (si, st, i)) in text_ids.iter().enumerate() {
            let s = &model.scenes[*si];
            let item = match st {
                Some(st) => &s.states[*st].text[*i],
                None => &s.text[*i],
            };
            let mut ctx = scene_ctx(model, lib, passes, Some(*si), &s.file);
            let c = ctx.formula(item.shown.as_ref().expect("listed"), None)?;
            used.extend(ctx.used);
            let mut cond = format!("assets_scene == {}", scene_constant(&s.name, None));
            if let Some(st) = st {
                cond.push_str(&format!(" && assets_state == {}", scene_constant(&s.name, Some(&s.states[*st].name))));
            }
            // first tested after the first tick's rows of the scene or state that shows it
            b.l(format!("    if ({cond} && (text_shown[{id}] != 2 || assets_time != 0)) {{"));
            b.l(format!("        uint8_t now = (uint8_t)({c});"));
            b.l("");
            b.l(format!("        if (now != text_shown[{id}]) {{"));
            b.l(format!("            text_shown[{id}] = now;"));
            b.l("            if (now) {");
            b.l(draw_item(*si, *st, *i, item, "                "));
            b.l("            } else {");
            b.l(hide_item(item, "                "));
            b.l("            }");
            b.l("        }");
            b.l("    }");
        }
        b.l("}");
    }

    // the frame rhythm
    let debug: Vec<&Variable> = model.variables.iter().filter(|v| v.debug.is_some()).collect();
    b.l("");
    b.l("/* --- the frame rhythm (sdevkit/loop.h) ------------------------------------------------------------ */");
    b.l("void game_init(uint16_t seed)");
    b.l("{");
    if used.iter().chain(&compiled.includes).any(|h| h.starts_with("sdevkit/game/")) {
        b.l("    sdevkit_random_state = (uint16_t)(sdevkit_random_state ^ seed);");
    } else {
        b.l("    (void)seed;");
    }
    let size = match model.sprite_size {
        8 => "SDEVKIT_OBJ_SIZE8_L16",
        16 => "SDEVKIT_OBJ_SIZE16_L32",
        _ => "SDEVKIT_OBJ_SIZE32_L64",
    };
    b.l(format!("    sdevkit_ppu.bgmode = {};", screen.mode));
    b.l("    sdevkit_ppu.tm = SDEVKIT_BG1_ENABLE | SDEVKIT_OBJ_ENABLE;");
    b.l(format!("    sdevkit_ppu.bgnba[0] = SDEVKIT_BGNBA(0x{:04X}, 0);", screen.bg1_tiles_at));
    b.l(format!("    sdevkit_ppu.bgsc[0] = SDEVKIT_BGSC(0x{:04X}, SDEVKIT_SC_32x32);", screen.bg1_map_at));
    b.l("    sdevkit_ppu.vofs[0] = 0x3FF;                 /* the first line of the map on the first line of the screen */");
    b.l(format!("    sdevkit_ppu.obsel = SDEVKIT_OBSEL(0x{:04X}, {size});", screen.sprites_at));
    b.l("    /* the screen is off */");
    b.l(format!("    sdevkit_vram_copy(0x{:04X}, {}_tiles, {}_TILES_SIZE);", screen.bg1_tiles_at, screen.bg1_tiles, upper(&screen.bg1_tiles)));
    for (i, p) in screen.bg_palettes.iter().enumerate() {
        if let Some(w) = model.map.as_ref().filter(|w| &w.name == p) {
            b.l(format!("    sdevkit_cgram_copy({}, {}_COLOURS[0][0], sizeof {}_COLOURS[0]);", i * 16, upper(&w.name), upper(&w.name)));
        } else {
            b.l(format!("    sdevkit_cgram_copy({}, {p}_pal, {}_PAL_SIZE);", i * 16, upper(p)));
        }
    }
    b.l(format!("    sdevkit_vram_copy(0x{:04X}, {}_tiles, {}_TILES_SIZE);", screen.sprites_at, screen.sprite_tiles, upper(&screen.sprite_tiles)));
    for (i, p) in screen.sprite_palettes.iter().enumerate() {
        b.l(format!("    sdevkit_cgram_copy({}, {p}_pal, {}_PAL_SIZE);", 128 + i * 16, upper(p)));
    }
    if model.save_mark.is_some() {
        b.l("    assets_load();                       /* the saved variables; without a save, their start */");
    }
    for v in &debug {
        let label = v.name.replace('_', " ");
        let call = match v.debug {
            Some(crate::Debug::Toggle) => format!("sdevkit_dbg_toggle(\"{label}\", &{});", v.name),
            Some(crate::Debug::Action) => format!("sdevkit_dbg_action(\"{label}\", &{});", v.name),
            _ => {
                let crate::Type::Range(lo, hi) = v.ty else { unreachable!("a variable is a range") };
                format!("sdevkit_dbg_range(\"{label}\", &{}, {lo}, {hi});", v.name)
            }
        };
        b.l(format!("    {call}"));
    }
    b.l(format!("    {}_enter();", model.scenes[0].name));
    b.l(format!("    sdevkit_vram_copy(0x{:04X}, bg_map, sizeof bg_map);   /* the screen is still off */", map_at));
    b.l("    bg_map_dirty = 0;");
    b.l("    sdevkit_ppu.inidisp = 15;");
    b.l("}");
    b.l("");
    b.l("void game_tick(const uint16_t pad[SDEVKIT_PADS])");
    b.l("{");
    b.l("    sdevkit_input_update(pad);");
    if model.save_mark.is_some() {
        b.l("    sdevkit_dbg_hash(sdevkit_sram(), ASSETS_SAVE_BYTES);   /* the checks compare the save RAM too */");
    }
    // the animations stand on their first frame in a tick that starts in a still scene or state
    let mut still: Vec<String> = Vec::new();
    if model.anims.iter().any(|a| a.time.is_some()) {
        for s in &model.scenes {
            let sc = scene_constant(&s.name, None);
            if s.still {
                still.push(format!("assets_scene == {sc}"));
            } else {
                let states: Vec<String> =
                    s.states.iter().filter(|st| st.still).map(|st| format!("assets_state == {}", scene_constant(&s.name, Some(&st.name)))).collect();
                if !states.is_empty() {
                    still.push(format!("(assets_scene == {sc} && ({}))", states.join(" || ")));
                }
            }
        }
    }
    b.l("    assets_ticks++;");
    if !still.is_empty() {
        b.l(format!("    uint8_t still = (uint8_t)({});   /* the animations' first frame in this tick */", behaviour::bare(still.join(" || "))));
    }
    b.l("    switch (assets_scene) {");
    for s in &model.scenes {
        b.l(format!("    case {}:", scene_constant(&s.name, None)));
        b.l(format!("        {}_tick();", s.name));
        b.l("        break;");
    }
    b.l("    }");
    b.l("    if (assets_next_scene != ASSETS_NO_SCENE) {");
    b.l("        uint8_t next = assets_next_scene;");
    b.l("");
    b.l("        assets_next_scene = ASSETS_NO_SCENE;");
    b.l("        switch (next) {");
    for s in &model.scenes {
        b.l(format!("        case {}:", scene_constant(&s.name, None)));
        b.l(format!("            {}_enter();", s.name));
        b.l("            break;");
    }
    b.l("        }");
    b.l("    }");
    if !text_ids.is_empty() {
        b.l("    assets_texts();");
    }
    if model.anims.iter().any(|a| a.time.is_some()) {
        if still.is_empty() {
            b.l("    assets_clock = assets_ticks;");
        } else {
            b.l("    assets_clock = still ? 0 : assets_ticks;");
        }
    }
    if model.pools.iter().map(|p| p.size).sum::<usize>() > 0 {
        b.l("    assets_sprites(assets_dx, assets_dy);");
    }
    b.l("    /* what changed, for the vertical blank; what does not fit is queued again in the next tick */");
    b.l(format!("    if (bg_map_dirty && sdevkit_queue_vram(0x{:04X}, bg_map, sizeof bg_map)) {{", map_at));
    b.l("        bg_map_dirty = 0;");
    b.l("    }");
    b.l("    if (colours_dirty && sdevkit_queue_cgram(colours_at, colours_from, colours_bytes)) {");
    b.l("        colours_dirty = 0;");
    b.l("    }");
    b.l("}");
    b.l("");
    b.l("void game_vblank()");
    b.l("{");
    if model.pools.iter().map(|p| p.size).sum::<usize>() > 0 {
        b.l("    assets_sprites_copy();");
    }
    b.l("    sdevkit_commit();");
    b.l("}");

    for u in used {
        if !out.includes.contains(&u) {
            out.includes.push(u);
        }
    }
    out.top = top.lines;
    out.bottom = bottom.lines;
    Ok(out)
}

/// What a state's text covered, drawn again when it leaves: the map's cells under it, 0 beside the map.
fn under(model: &Model, s: &Scene, item: &TextItem) -> Vec<String> {
    let n = len(item);
    let drawn = s.map.as_ref().filter(|m| m.drawn);
    let Some((m, w)) = drawn.zip(model.map.as_ref()) else {
        return vec![format!("put_fill({}, 0, {n});", at(item))];
    };
    let per = i64::from(w.cell / 8);
    let (mx, my) = (m.x / 8, m.y / 8);
    let (width, height) = (w.width as i64, w.height as i64);
    let mut lines = Vec::new();
    let row = item.y - my;
    let mut cells: Vec<i64> = Vec::new();
    let mut outside: Vec<i64> = Vec::new();
    for tx in item.x..item.x + n {
        let col = tx - mx;
        if row >= 0 && row < height * per && col >= 0 && col < width * per {
            let c = col / per;
            if !cells.contains(&c) {
                cells.push(c);
            }
        } else {
            outside.push(tx);
        }
    }
    if let (Some(&first), Some(&last)) = (cells.first(), cells.last()) {
        let cy = row / per;
        if first == last {
            lines.push(format!("{}_draw_cell({first}, {cy});", w.name));
        } else {
            lines.push(format!("for (int8_t x = {first}; x <= {last}; x++) {{"));
            lines.push(format!("    {}_draw_cell(x, {cy});", w.name));
            lines.push("}".to_string());
        }
    }
    for tx in outside {
        lines.push(format!("put_fill({}, 0, 1);", item.y * 32 + tx));
    }
    lines
}
