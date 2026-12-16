//! Behaviour (ADR-6HDA87MF): an actor kind's states, its events of rows, its look and the behaviour "walk",
//! read from its file, and the rows of the scenes and the game file, compiled to C.
//!
//! An event is a list of rows and actions. Every row whose condition holds runs, top to bottom; a row
//! marked `otherwise` runs only when the row before it did not (with an `if` of its own, it is the
//! next test of the chain), and a row marked `stop` ends the event when it ran. A row holds actions
//! and rows of its own. The actions: `set` a field, a variable or a cell `to` a formula, `go` to a state,
//! `do` an action of the library or of the build, `each` kind (rows for each of its actors), `tick` a kind,
//! `send` an actor one of its kind's events, and `scene`, the scene that follows when the tick is done. The
//! kind's rows of an event run first, then those of the state the actor is in.

use superdevkit_json::{self as json, V, Value};

use crate::formula::{Expr, Op, parse};
use crate::library::{Entry, EntryKind};
use crate::{Failure, Field, File, HEAD, Kind, Model, Type, upper_id};

/// A formula as written, and its line.
#[derive(Debug, Clone)]
pub(crate) struct Src {
    pub text: String,
    pub line: usize,
}

#[derive(Debug, Clone)]
pub(crate) enum Item {
    Row { cond: Option<Src>, otherwise: bool, then: Vec<Item>, stop: bool, line: usize },
    Set { target: String, to: Src },
    Go { state: String, line: usize },
    Do { call: Src },
    Each { kind: String, then: Vec<Item>, line: usize },
    Tick { kind: String, line: usize },
    Send { event: String, line: usize },
    Scene { scene: String, line: usize },
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Look {
    pub anim: Option<Src>,
    pub frame: Option<Src>,
    pub palette: Option<Src>,
}

#[derive(Debug, Clone)]
pub(crate) struct Walk {
    /// the level file whose cells it walks
    pub map: String,
    /// the kinds of cell it does not enter
    pub walls: Vec<String>,
    /// whether it leaves the map on one side and comes back on the other
    pub wrap: bool,
    /// whether it stops in front of a wall, instead of walking on
    pub stop_at_walls: bool,
    pub speed: Option<Src>,
    pub line: usize,
}

#[derive(Debug, Clone)]
pub(crate) struct State {
    pub name: String,
    pub look: Look,
    pub speed: Option<Src>,
    /// the walls it walks through in this state
    pub passes: Vec<String>,
    pub on: Vec<(String, Vec<Item>)>,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct Behaviour {
    /// the game has one actor of the kind, named in formulas and in C by the kind's name
    pub one: bool,
    /// the box that touches others: x, y, width, height from the sprite's top left corner
    pub hitbox: Option<[i64; 4]>,
    pub walk: Option<Walk>,
    pub look: Look,
    pub on: Vec<(String, Vec<Item>)>,
    pub states: Vec<State>,
}

/// Where a list of events stands, which decides the events it may have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Place {
    Kind,
    State,
    Scene,
    SceneState,
    Game,
}

/// The fields "walk" gives an actor.
pub(crate) fn walk_fields() -> Vec<Field> {
    vec![
        Field { name: "dir".to_string(), ty: Type::Choice(["right", "up", "left", "down", "none"].iter().map(|s| s.to_string()).collect()) },
        Field { name: "sub".to_string(), ty: Type::Range(0, 255) },
    ]
}

/// An event's name in C: "touch mouse" as touch_mouse.
pub(crate) fn event_c(name: &str) -> String {
    name.replace(' ', "_")
}

// --- reading -------------------------------------------------------------------------------------------------

pub(crate) fn src(file: &File, v: &Value, what: &str) -> Result<Src, Failure> {
    match &v.v {
        V::Str(s) => Ok(Src { text: s.clone(), line: v.line }),
        V::Number(_) => Ok(Src { text: file.int(v, what)?.to_string(), line: v.line }),
        V::Bool(b) => Ok(Src { text: if *b { "1" } else { "0" }.to_string(), line: v.line }),
        _ => Err(file.fail(v.line, format!("{what} is a formula, \"14 + level\""))),
    }
}

pub(crate) fn flag(file: &File, m: &[(String, Value)], key: &str) -> Result<bool, Failure> {
    match json::get(m, key).map(|v| (&v.v, v.line)) {
        None => Ok(false),
        Some((V::Bool(b), _)) => Ok(*b),
        Some((_, line)) => Err(file.fail(line, format!("\"{key}\" is true or false"))),
    }
}

fn names(file: &File, v: &Value, what: &str) -> Result<Vec<String>, Failure> {
    let a = v.array().ok_or_else(|| file.fail(v.line, format!("{what} is a list of names, [\"wall\"]")))?;
    a.iter().map(|x| file.string(x, what).map(str::to_string)).collect()
}

fn read_look(file: &File, v: &Value) -> Result<Look, Failure> {
    let m = file.object(v, "\"look\"", &["anim", "frame", "palette"])?;
    let get = |k: &str| json::get(m, k).map(|x| src(file, x, &format!("the look's {k}"))).transpose();
    Ok(Look { anim: get("anim")?, frame: get("frame")?, palette: get("palette")? })
}

const ITEMS: &str = "a row is { \"if\": ..., \"then\": [...] }, an action { \"set\": ..., \"to\": ... }, { \"go\": ... }, { \"do\": ... }, { \"each\": ..., \"then\": [...] }, { \"tick\": ... }, { \"send\": ... } or { \"scene\": ... }";

fn name_of(file: &File, m: &[(String, Value)], key: &str, x: &Value, what: &str) -> Result<(String, usize), Failure> {
    let v = json::get(m, key).expect("the key is there");
    file.object(x, &format!("the action {key}"), &[key])?;
    Ok((file.string(v, what)?.to_string(), v.line))
}

pub(crate) fn read_items(file: &File, v: &Value, what: &str) -> Result<Vec<Item>, Failure> {
    let a = v.array().ok_or_else(|| file.fail(v.line, format!("{what} is a list of rows and actions, [ {{ \"if\": ..., \"then\": [...] }} ]")))?;
    let mut out = Vec::new();
    for x in a {
        let m = x.object().ok_or_else(|| file.fail(x.line, ITEMS))?;
        if let Some(k) = json::get(m, "each") {
            let em = file.object(x, "the action each", &["each", "then"])?;
            let kind = file.string(k, "\"each\" (a kind of actor)")?.to_string();
            let then = match json::get(em, "then") {
                Some(t) => read_items(file, t, "\"then\"")?,
                None => {
                    return Err(file.fail(x.line, format!("each {kind} has no \"then\": what each of them does")));
                }
            };
            out.push(Item::Each { kind, then, line: x.line });
        } else if json::get(m, "then").is_some() || json::get(m, "if").is_some() || json::get(m, "otherwise").is_some() {
            let m = file.object(x, "a row", &["if", "otherwise", "then", "stop"])?;
            let cond = json::get(m, "if").map(|c| src(file, c, "\"if\"")).transpose()?;
            let otherwise = flag(file, m, "otherwise")?;
            if cond.is_none() && !otherwise {
                return Err(file.fail(x.line, "a row has an \"if\", or is \"otherwise\": true"));
            }
            let then = match json::get(m, "then") {
                Some(t) => read_items(file, t, "\"then\"")?,
                None => return Err(file.fail(x.line, "the row has no \"then\": what it does")),
            };
            out.push(Item::Row { cond, otherwise, then, stop: flag(file, m, "stop")?, line: x.line });
        } else if let Some(t) = json::get(m, "set") {
            let m = file.object(x, "the action set", &["set", "to"])?;
            let target = file.string(t, "\"set\" (a field, a variable or a cell)")?.to_string();
            let to = json::get(m, "to").ok_or_else(|| file.fail(x.line, format!("set {target}: \"to\" is missing, the formula of its new value")))?;
            out.push(Item::Set { target, to: src(file, to, "\"to\"")? });
        } else if json::get(m, "go").is_some() {
            let (state, line) = name_of(file, m, "go", x, "\"go\" (a state)")?;
            out.push(Item::Go { state, line });
        } else if let Some(c) = json::get(m, "do") {
            file.object(x, "the action do", &["do"])?;
            out.push(Item::Do { call: src(file, c, "\"do\"")? });
        } else if json::get(m, "tick").is_some() {
            let (kind, line) = name_of(file, m, "tick", x, "\"tick\" (a kind of actor)")?;
            out.push(Item::Tick { kind, line });
        } else if json::get(m, "send").is_some() {
            let (event, line) = name_of(file, m, "send", x, "\"send\" (an event of the actor's kind)")?;
            out.push(Item::Send { event, line });
        } else if json::get(m, "scene").is_some() {
            let (scene, line) = name_of(file, m, "scene", x, "\"scene\" (a scene)")?;
            out.push(Item::Scene { scene, line });
        } else {
            return Err(file.fail(x.line, ITEMS));
        }
    }
    Ok(out)
}

/// The events of an "on": their names are C names, or "touch KIND" and "change VARIABLE".
pub(crate) fn read_on(file: &File, v: &Value, place: Place) -> Result<Vec<(String, Vec<Item>)>, Failure> {
    let m = v.object().ok_or_else(|| file.fail(v.line, "\"on\" is an object { \"tick\": [rows], ... }"))?;
    let mut out = Vec::new();
    for (name, list) in m {
        match name.split_once(' ') {
            Some((word, of)) => {
                let fits = match word {
                    "touch" => matches!(place, Place::Kind | Place::State),
                    "change" => matches!(place, Place::Scene | Place::Game),
                    _ => false,
                };
                if !fits {
                    let which = match place {
                        Place::Kind | Place::State => "touch KIND, when the actor touches the one actor of KIND",
                        _ => "change VARIABLE, when a row gives it a new value",
                    };
                    return Err(file.fail(list.line, format!("the event '{name}': an event's name is a C name, or {which}")));
                }
                file.c_name(list, of, &format!("the event {word}: the name"))?;
            }
            None => file.c_name(list, name, "the event")?,
        }
        if name == "spawn" && place != Place::Kind {
            return Err(file.fail(list.line, "spawn is a kind's event, when its actor is spawned, before it is in a state"));
        }
        if name == "enter" && matches!(place, Place::Kind | Place::State) {
            return Err(file.fail(list.line, "enter is a scene's event, and a scene state's"));
        }
        if name == "cell" && matches!(place, Place::Scene | Place::SceneState | Place::Game) {
            return Err(file.fail(list.line, "cell is a walking actor's event"));
        }
        out.push((name.clone(), read_items(file, list, &format!("the event {name}"))?));
    }
    Ok(out)
}

/// The behaviour of an actor file: "one", "hitbox", "walk", "look", "on", "states".
pub(crate) fn read(file: &File, m: &[(String, Value)]) -> Result<Behaviour, Failure> {
    let mut b = Behaviour { one: flag(file, m, "one")?, ..Behaviour::default() };
    if let Some(h) = json::get(m, "hitbox") {
        let a = h.array().filter(|a| a.len() == 4).ok_or_else(|| file.fail(h.line, "\"hitbox\" is [x, y, width, height] from the sprite's top left corner"))?;
        let mut box_ = [0; 4];
        for (i, x) in a.iter().enumerate() {
            box_[i] = file.int_in(x, "a number of the hitbox", if i < 2 { -128 } else { 1 }, 127)?;
        }
        b.hitbox = Some(box_);
    }
    if let Some(w) = json::get(m, "walk") {
        let wm = file.object(w, "\"walk\"", &["map", "walls", "wrap", "stop_at_walls", "speed"])?;
        let map = json::get(wm, "map").ok_or_else(|| file.fail(w.line, "\"walk\" has no \"map\": the level file whose cells it walks"))?;
        b.walk = Some(Walk {
            map: file.string(map, "\"map\"")?.to_string(),
            walls: json::get(wm, "walls").map(|x| names(file, x, "\"walls\"")).transpose()?.unwrap_or_default(),
            wrap: flag(file, wm, "wrap")?,
            stop_at_walls: flag(file, wm, "stop_at_walls")?,
            speed: json::get(wm, "speed").map(|x| src(file, x, "the speed")).transpose()?,
            line: w.line,
        });
    }
    if let Some(l) = json::get(m, "look") {
        b.look = read_look(file, l)?;
    }
    if let Some(o) = json::get(m, "on") {
        b.on = read_on(file, o, Place::Kind)?;
    }
    if let Some(sv) = json::get(m, "states") {
        let sm = sv
            .object()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| file.fail(sv.line, "\"states\" is an object { \"name\": { ... } }, the first the one an actor starts in"))?;
        for (name, s) in sm {
            file.c_name(s, name, "the state")?;
            let stm = file.object(s, &format!("the state {name}"), &["look", "speed", "passes", "on"])?;
            if (json::get(stm, "speed").is_some() || json::get(stm, "passes").is_some()) && b.walk.is_none() {
                return Err(file.fail(s.line, format!("the state {name} has a speed or passes, which are walk's, and the kind does not walk")));
            }
            b.states.push(State {
                name: name.clone(),
                look: json::get(stm, "look").map(|l| read_look(file, l)).transpose()?.unwrap_or_default(),
                speed: json::get(stm, "speed").map(|x| src(file, x, "the speed")).transpose()?,
                passes: json::get(stm, "passes").map(|x| names(file, x, "\"passes\"")).transpose()?.unwrap_or_default(),
                on: json::get(stm, "on").map(|o| read_on(file, o, Place::State)).transpose()?.unwrap_or_default(),
            });
        }
    }
    Ok(b)
}

// --- compiling -----------------------------------------------------------------------------------------------

/// How a kind of cell of the map looks: the level file's `tiles` or `edges` (the build draws those), or
/// another rule (`blocks`, `auto`), which only the game draws.
#[derive(Debug, Clone, Default)]
pub(crate) struct CellLook {
    /// the 8 x 8 tiles of a cell in reading order, none for an empty one
    pub tiles: Option<Vec<Option<i64>>>,
    /// the first of 16 tiles, chosen by which neighbours join it
    pub edges: Option<i64>,
    /// the kinds it joins besides its own
    pub joins: Vec<String>,
    /// `blocks` or `auto`
    pub other: bool,
}

/// The level file the walkers walk on and the scenes play: its C name, its kinds of cell, the size of a
/// cell, and how its kinds look.
#[derive(Debug, Clone)]
pub(crate) struct WalkMap {
    pub name: String,
    pub kinds: Vec<String>,
    pub cell: u32,
    pub looks: Vec<CellLook>,
    /// the largest level's size in cells
    pub width: usize,
    pub height: usize,
}

/// The C of the behaviours, for the module `generate`.
#[derive(Debug, Default)]
pub(crate) struct Compiled {
    /// the headers assets.c includes
    pub includes: Vec<String>,
    pub header: Vec<String>,
    /// the functions, before the spawn functions that call them
    pub source: Vec<String>,
    /// for each pool: the body of its look function, when one of its kinds has a look
    pub looks: Vec<Option<Vec<String>>>,
    /// for each pool: (KIND_..., the function) of its kinds with a spawn event
    pub spawned: Vec<Vec<(String, String)>>,
    /// the touch events: (kind, the one kind it touches, the function)
    pub touches: Vec<(usize, usize, String)>,
}

/// A name's meaning beside a number: its choices, as (word, C constant).
pub(crate) type Names = Vec<(String, String)>;

/// How a kind's code names the set of walls it walks with (WALK_WALLS): in each state, and in its code
/// that runs in any state (a table by the state, or one set).
#[derive(Debug, Clone, Default)]
pub(crate) struct Passes {
    pub per_state: Vec<usize>,
    pub table: Option<String>,
    pub single: usize,
}

/// The sets of walls (each state's walls without the ones it passes) and how each kind names them.
pub(crate) fn passes(model: &Model) -> (Vec<Vec<String>>, Vec<Passes>) {
    let mut sets: Vec<Vec<String>> = Vec::new();
    let mut out: Vec<Passes> = Vec::new();
    for k in &model.kinds {
        let Some(w) = &k.behaviour.walk else {
            out.push(Passes::default());
            continue;
        };
        let mut index = |walls: Vec<String>| match sets.iter().position(|s| *s == walls) {
            Some(i) => i,
            None => {
                sets.push(walls);
                sets.len() - 1
            }
        };
        let own = index(w.walls.clone());
        let per_state: Vec<usize> = k.behaviour.states.iter().map(|s| index(w.walls.iter().filter(|x| !s.passes.contains(x)).cloned().collect())).collect();
        if per_state.is_empty() || per_state.iter().all(|&s| s == per_state[0]) {
            let single = per_state.first().copied().unwrap_or(own);
            out.push(Passes { per_state, table: None, single });
        } else {
            out.push(Passes { per_state, table: Some(format!("{}_PASS", upper(&k.name))), single: 0 });
        }
    }
    (sets, out)
}

/// What a loop over the actors of a kind does for each: the context, the pointer's name, the indent, the lines.
type EachBody<'b, 'c> = dyn FnMut(&mut Ctx<'b>, &str, &str, &mut Vec<String>) -> Result<(), Failure> + 'c;

pub(crate) struct Ctx<'a> {
    pub model: &'a Model,
    pub lib: &'a [Entry],
    /// the kind whose actor acts, and the C of the pointer to it ("a")
    pub kind: Option<usize>,
    pub ptr: String,
    /// the actor's state the code runs in, when it is known
    pub state: Option<usize>,
    pub passes: &'a [Passes],
    /// the scene whose rows these are
    pub scene: Option<usize>,
    /// how deep in `each` the rows are, for the names of their loops
    pub depth: usize,
    /// the headers of the library entries it called
    pub used: Vec<String>,
    pub file: String,
}

pub(crate) fn upper(s: &str) -> String {
    s.to_ascii_uppercase()
}

/// The constant of a state: CAT_HOME.
pub(crate) fn state_constant(kind: &str, state: &str) -> String {
    format!("{}_{}", upper(kind), upper_id(state))
}

/// The constant of a scene: SCENE_PLAY; of one of its states: SCENE_PLAY_READY.
pub(crate) fn scene_constant(scene: &str, state: Option<&str>) -> String {
    match state {
        Some(s) => format!("SCENE_{}_{}", upper(scene), upper_id(s)),
        None => format!("SCENE_{}", upper(scene)),
    }
}

fn choice_names(field: &str, ty: &Type) -> Option<Names> {
    match ty {
        Type::Choice(list) => Some(list.iter().map(|n| (n.clone(), format!("{}_{}", upper(field), upper_id(n)))).collect()),
        Type::Range(..) => None,
    }
}

/// The kinds of cell of the map, by their constants: MAZE_KIND_HOUSE.
pub(crate) fn cell_names(w: &WalkMap) -> Names {
    w.kinds.iter().map(|k| (k.clone(), format!("{}_KIND_{}", upper(&w.name), upper_id(k)))).collect()
}

fn anim_names(model: &Model) -> Names {
    model.anims.iter().map(|a| (a.name.clone(), format!("ANIM_{}", upper(&a.name)))).collect()
}

fn state_names(kind: &Kind) -> Names {
    kind.behaviour.states.iter().map(|s| (s.name.clone(), state_constant(&kind.name, &s.name))).collect()
}

/// The buttons of a joypad, as a parameter called `button` takes them.
const BUTTONS: [&str; 12] = ["b", "y", "select", "start", "up", "down", "left", "right", "a", "x", "l", "r"];

/// Strips the parentheses around a whole expression.
pub(crate) fn bare(c: String) -> String {
    if c.starts_with('(') && c.ends_with(')') {
        let mut depth = 0;
        for (i, ch) in c.char_indices() {
            match ch {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 && i < c.len() - 1 {
                        return c;
                    }
                }
                _ => {}
            }
        }
        return c[1..c.len() - 1].to_string();
    }
    c
}

/// Whether C is one name, number or field (a->dir, mouse.x), which needs no cast.
fn simple(c: &str) -> bool {
    let word = |w: &str| !w.is_empty() && w.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_');
    if let Some((p, f)) = c.split_once("->") {
        return word(p) && word(f);
    }
    if let Some((x, f)) = c.split_once('.') {
        return word(x) && word(f);
    }
    word(c) || (c.starts_with('-') && c[1..].chars().all(|ch| ch.is_ascii_digit()))
}

/// C as a value of type `ty`: with a cast, unless it is one name or number or has the cast already.
pub(crate) fn cast(ty: &str, c: String) -> String {
    let own = format!("({ty})(");
    if simple(&c) || (c.starts_with(&own) && bare(c[ty.len() + 2..].to_string()) != c[ty.len() + 2..]) { c } else { format!("({ty})({c})") }
}

fn has_call(e: &Expr) -> bool {
    match e {
        Expr::Call(n, args) => !["if", "min", "max"].contains(&n.as_str()) || args.iter().any(has_call),
        Expr::Unary(_, x) => has_call(x),
        Expr::Binary(_, l, r) => has_call(l) || has_call(r),
        _ => false,
    }
}

/// The actions the build gives `do`, beside the library's.
const BUILT_IN: [&str; 5] = ["spawn", "save", "touches", "map_colours", "colours"];

/// A pool's slot range of a kind: one-kinds at their slot, the others after every one-kind.
pub(crate) fn slots(model: &Model, ki: usize) -> (usize, usize, usize) {
    let pi = model.pools.iter().position(|p| p.kinds.contains(&ki)).expect("every kind is in a pool");
    let pool = &model.pools[pi];
    if model.kinds[ki].behaviour.one {
        let at = pool.kinds.iter().position(|&k| k == ki).unwrap_or(0);
        return (pi, at, at + 1);
    }
    let ones = pool.kinds.iter().filter(|&&k| model.kinds[k].behaviour.one).count();
    (pi, ones, pool.size)
}

impl<'a> Ctx<'a> {
    fn me(&self) -> Option<&Kind> {
        self.kind.map(|k| &self.model.kinds[k])
    }

    fn fail_at(&self, line: usize, why: impl AsRef<str>) -> Failure {
        Failure(format!("{}:{line}: {}", self.file, why.as_ref()))
    }

    /// The type of a field of a kind: a head field's, or its own.
    fn field_of(&self, kind: &Kind, name: &str) -> Option<(&'static str, Option<Names>)> {
        if let Some((_, ty, _)) = HEAD.iter().find(|(h, _, _)| *h == name) {
            return Some((ty, if name == "anim" { Some(anim_names(self.model)) } else { None }));
        }
        if name == "state" && !kind.behaviour.states.is_empty() {
            return Some(("uint8_t", Some(state_names(kind))));
        }
        let f = kind.fields.iter().find(|f| f.name == name)?;
        Some((f.ty.c(), choice_names(&f.name, &f.ty)))
    }

    /// A value of an actor: `base` is "a->" for the acting one, "mouse." for another.
    fn actor_value(&self, kind: &Kind, base: &str, name: &str) -> Option<(String, Option<Names>)> {
        if let Some(w) = self.model.map.as_ref().filter(|_| kind.behaviour.walk.is_some()) {
            let shift = w.cell.trailing_zeros();
            match name {
                "cell_x" => return Some((format!("(int8_t)({base}x >> {shift})"), None)),
                "cell_y" => return Some((format!("(int8_t)({base}y >> {shift})"), None)),
                _ => {}
            }
        }
        if name == "state" && kind.behaviour.states.is_empty() {
            return None;
        }
        self.field_of(kind, name).map(|(_, names)| (format!("{base}{name}"), names))
    }

    fn scene_state_names(&self, s: usize) -> Names {
        let scene = &self.model.scenes[s];
        scene.states.iter().map(|st| (st.name.clone(), scene_constant(&scene.name, Some(&st.name)))).collect()
    }

    fn name(&mut self, n: &str, want: Option<&Names>) -> Result<(String, Option<Names>), String> {
        if let Some(w) = want
            && let Some((_, c)) = w.iter().find(|(word, _)| word == n)
        {
            return Ok((c.clone(), Some(w.clone())));
        }
        if let Some(k) = self.me()
            && let Some(v) = self.actor_value(k, &format!("{}->", self.ptr), n)
        {
            return Ok(v);
        }
        if let Some(s) = self.scene {
            match n {
                "time" => return Ok(("assets_time".to_string(), None)),
                "state" if self.kind.is_none() && !self.model.scenes[s].states.is_empty() => {
                    return Ok(("assets_state".to_string(), Some(self.scene_state_names(s))));
                }
                _ => {}
            }
        }
        if let Some(w) = &self.model.map {
            match n {
                "map_width" => return Ok((format!("{}_WIDTH", upper(&w.name)), None)),
                "map_height" => return Ok((format!("{}_HEIGHT", upper(&w.name)), None)),
                _ => {}
            }
        }
        if n == "clock" && self.model.anims.iter().any(|a| a.time.is_some()) {
            return Ok(("assets_clock".to_string(), None));
        }
        if self.model.variables.iter().any(|v| v.name == n) {
            return Ok((n.to_string(), None));
        }
        // a choice, a state or an animation by its name alone: when every one of that name means the same number
        let mut found: Vec<(String, usize)> = Vec::new();
        for k in &self.model.kinds {
            for f in &k.fields {
                if let Type::Choice(list) = &f.ty
                    && let Some(i) = list.iter().position(|w| w == n)
                {
                    found.push((format!("{}_{}", upper(&f.name), upper_id(n)), i));
                }
            }
        }
        if let Some(k) = self.me()
            && let Some(i) = k.behaviour.states.iter().position(|s| s.name == n)
        {
            found.push((state_constant(&k.name, n), i));
        }
        if let Some(i) = self.model.anims.iter().position(|a| a.name == n) {
            found.push((format!("ANIM_{}", upper(n)), i));
        }
        match found.first() {
            Some((c, i)) if found.iter().all(|(_, j)| j == i) => Ok((c.clone(), None)),
            Some(_) => Err(format!(
                "{n} means different things here ({}): compare it with a field, as dir = {n}",
                found.iter().map(|(c, _)| c.as_str()).collect::<Vec<_>>().join(", ")
            )),
            None => Err(format!("there is no field, variable, choice, state or animation called {n} here")),
        }
    }

    fn pass_c(&self) -> String {
        let Some(k) = self.kind else {
            return "0".to_string();
        };
        let p = &self.passes[k];
        if let Some(s) = self.state {
            return p.per_state.get(s).copied().unwrap_or(p.single).to_string();
        }
        match &p.table {
            Some(t) => format!("{t}[{}->state]", self.ptr),
            None => p.single.to_string(),
        }
    }

    /// A value the actor gives a parameter of a library function by its name.
    fn bound(&mut self, entry: &Entry, p: &str) -> Result<String, String> {
        let Some(k) = self.me() else {
            return Err(format!("{} takes the actor's {p} ({}), and here no actor acts: use it in an actor's rows or in each", entry.name, entry.at));
        };
        if p == "pass" && k.behaviour.walk.is_some() {
            return Ok(self.pass_c());
        }
        match self.actor_value(k, &format!("{}->", self.ptr), p) {
            Some((c, _)) => Ok(c),
            None => Err(format!("{} takes the actor's {p} ({}), and {} has none", entry.name, entry.at, k.name)),
        }
    }

    fn expr(&mut self, e: &Expr, want: Option<&Names>) -> Result<(String, Option<Names>), String> {
        match e {
            Expr::Number(n) => Ok((n.to_string(), None)),
            Expr::Name(n) => self.name(n, want),
            Expr::Member(actor, f) => {
                let Some(k) = self.model.kinds.iter().find(|k| &k.name == actor) else {
                    return Err(format!("{actor}.{f}: there is no kind of actor called {actor}"));
                };
                if !k.behaviour.one {
                    return Err(format!("{actor}.{f}: the game may have many of {actor}; a formula names only a kind with \"one\": true"));
                }
                self.actor_value(k, &format!("{actor}."), f).ok_or_else(|| format!("{actor} has no field {f}"))
            }
            Expr::Unary(op, x) => {
                let (c, _) = self.expr(x, None)?;
                Ok((format!("({}{c})", op.c()), None))
            }
            Expr::Binary(op, l, r) => {
                let pass_on = matches!(op, Op::Add | Op::Sub);
                if matches!(op, Op::Eq | Op::Ne | Op::Lt | Op::Le | Op::Gt | Op::Ge) {
                    // a name on one side takes its meaning from the other: dir = up, up = dir
                    let (lc, rc) = match self.expr(l, None) {
                        Ok((lc, ln)) => (lc, self.expr(r, ln.as_ref())?.0),
                        Err(e) if matches!(**l, Expr::Name(_)) => {
                            let (rc, rn) = self.expr(r, None)?;
                            match rn {
                                Some(names) => (self.expr(l, Some(&names))?.0, rc),
                                None => return Err(e),
                            }
                        }
                        Err(e) => return Err(e),
                    };
                    return Ok((format!("({lc} {} {rc})", op.c()), None));
                }
                let (lc, ln) = self.expr(l, if pass_on { want } else { None })?;
                let (rc, _) = self.expr(r, if pass_on { want } else { None })?;
                Ok((format!("({lc} {} {rc})", op.c()), if pass_on { ln } else { None }))
            }
            Expr::Call(name, args) => self.call(name, args, want),
        }
    }

    /// A kind of cell of the map, by its name alone: crumb.
    fn cell_kind(&self, e: &Expr, what: &str) -> Result<String, String> {
        let w = self.model.map.as_ref().ok_or_else(|| format!("{what} reads the map, and no scene plays one"))?;
        match e {
            Expr::Name(n) => cell_names(w)
                .into_iter()
                .find(|(k, _)| k == n)
                .map(|(_, c)| c)
                .ok_or_else(|| format!("{what}: {n} is no kind of cell of the map {} (it has {})", w.name, w.kinds.join(", "))),
            _ => Err(format!("{what} takes a kind of cell of the map by its name, {what}(door)")),
        }
    }

    fn call(&mut self, name: &str, args: &[Expr], want: Option<&Names>) -> Result<(String, Option<Names>), String> {
        match name {
            "if" => {
                if args.len() != 3 {
                    return Err("if takes three: if(condition, value when it holds, value when not)".to_string());
                }
                let c = bare(self.expr(&args[0], None)?.0);
                let (a, an) = self.expr(&args[1], want)?;
                let (b, bn) = self.expr(&args[2], want.or(an.as_ref()))?;
                return Ok((format!("({c} ? {a} : {b})"), an.or(bn)));
            }
            "min" | "max" => {
                if args.len() != 2 {
                    return Err(format!("{name} takes two: {name}(a, b)"));
                }
                if args.iter().any(has_call) {
                    return Err(format!("{name} takes no calls, since it reads its values twice: give the call's value to a field first"));
                }
                let (a, _) = self.expr(&args[0], want)?;
                let (b, _) = self.expr(&args[1], want)?;
                let op = if name == "min" { "<" } else { ">" };
                return Ok((format!("({a} {op} {b} ? {a} : {b})"), None));
            }
            "cell" if self.model.map.is_some() => {
                if args.len() != 2 {
                    return Err("cell takes two: cell(x, y), the kind of the map's cell (x, y) now".to_string());
                }
                let w = self.model.map.as_ref().expect("checked");
                let x = bare(self.expr(&args[0], None)?.0);
                let y = bare(self.expr(&args[1], None)?.0);
                return Ok((format!("{}_cell({}, {})", w.name, cast("int8_t", x), cast("int8_t", y)), Some(cell_names(w))));
            }
            "count" | "find_x" | "find_y" if self.model.plays_map() => {
                if args.len() != 1 {
                    return Err(format!("{name} takes one: {name}(door), a kind of cell of the map"));
                }
                let k = self.cell_kind(&args[0], name)?;
                let w = &self.model.map.as_ref().expect("checked").name;
                let table = match name {
                    "count" => "count",
                    "find_x" => "first_x",
                    _ => "first_y",
                };
                return Ok((format!("{w}_{table}[{k}]"), None));
            }
            _ => {}
        }
        let Some(entry) = self.lib.iter().find(|e| e.name == name) else {
            return Err(format!("there is no condition, value or action called {name}"));
        };
        if args.len() != entry.asks.len() {
            return Err(format!("{name} takes {}: {name}({}) ({})", entry.asks.len(), entry.asks.join(", "), entry.at));
        }
        let entry = entry.clone();
        let mut c_args = Vec::new();
        for (ty, p) in &entry.params {
            let c = match entry.asks.iter().position(|a| a == p) {
                Some(i) => {
                    // a parameter called as a field of the actor takes its choices: can_go(up); so do button and song
                    let names = match p.as_str() {
                        "button" => Some(BUTTONS.iter().map(|b| (b.to_string(), format!("SDEVKIT_KEY_{}", upper(b)))).collect()),
                        "song" => Some(self.model.songs.iter().map(|s| (s.clone(), format!("MUSIC_{}", upper(s)))).collect()),
                        _ => self.me().and_then(|k| self.field_of(k, p)).and_then(|(_, n)| n),
                    };
                    let (c, _) = self.expr(&args[i], names.as_ref())?;
                    cast(ty, bare(c))
                }
                None => self.bound(&entry, p)?,
            };
            c_args.push(c);
        }
        if !self.used.contains(&entry.header) {
            self.used.push(entry.header.clone());
        }
        let _ = want;
        Ok((format!("{}({})", entry.c_name, c_args.join(", ")), None))
    }

    fn check_kind(&self, name: &str, expect: EntryKind) -> Result<(), String> {
        if let Some(e) = self.lib.iter().find(|e| e.name == name)
            && e.kind != expect
        {
            return Err(match expect {
                EntryKind::Action => format!("{name} is a {}, not an action: use it in a formula", e.kind.word()),
                _ => format!("{name} is an action: a row does it, {{ \"do\": \"{name}(...)\" }}"),
            });
        }
        Ok(())
    }

    /// Every call in a formula is of a value or a condition.
    fn no_actions(&self, e: &Expr) -> Result<(), String> {
        match e {
            Expr::Call(n, args) => {
                let action = match self.lib.iter().find(|x| &x.name == n) {
                    Some(en) => en.kind == EntryKind::Action,
                    None => BUILT_IN.contains(&n.as_str()),
                };
                if action {
                    return Err(format!("{n} is an action: a row does it, {{ \"do\": \"{n}(...)\" }}"));
                }
                args.iter().try_for_each(|a| self.no_actions(a))
            }
            Expr::Unary(_, x) => self.no_actions(x),
            Expr::Binary(_, l, r) => self.no_actions(l).and_then(|()| self.no_actions(r)),
            _ => Ok(()),
        }
    }

    pub(crate) fn formula(&mut self, s: &Src, want: Option<&Names>) -> Result<String, Failure> {
        let file = self.file.clone();
        let fail = |why: String| Failure(format!("{}:{}: {}: {why}", file, s.line, s.text));
        let e = parse(&s.text).map_err(fail)?;
        self.no_actions(&e).map_err(fail)?;
        let r = self.expr(&e, want);
        r.map(|(c, _)| bare(c)).map_err(|why| Failure(format!("{}:{}: {}: {why}", self.file, s.line, s.text)))
    }

    fn assign(&mut self, target: &str, to: &Src, ind: &str, out: &mut Vec<String>) -> Result<(), Failure> {
        let file = self.file.clone();
        let fail = |why: String| Failure(format!("{}:{}: set {target}: {why}", file, to.line));
        if target.starts_with("cell(") {
            let Ok(Expr::Call(_, args)) = parse(target) else {
                return Err(fail("a cell is set as cell(x, y)".to_string()));
            };
            let Some(w) = self.model.map.as_ref().filter(|_| self.model.plays_map()) else {
                return Err(fail("a cell is the map's, and no scene plays a map".to_string()));
            };
            if args.len() != 2 {
                return Err(fail("cell takes two: cell(x, y)".to_string()));
            }
            let x = bare(self.expr(&args[0], None).map_err(&fail)?.0);
            let y = bare(self.expr(&args[1], None).map_err(&fail)?.0);
            let names = cell_names(w);
            let c = self.formula(to, Some(&names))?;
            out.push(format!("{ind}{}_set_cell({}, {}, {});", w.name, cast("int8_t", x), cast("int8_t", y), cast("uint8_t", c)));
            return Ok(());
        }
        let mut setter = false;
        let (lhs, ty, names) = if let Some((actor, f)) = target.split_once('.') {
            let k =
                self.model.kinds.iter().find(|k| k.name == actor && k.behaviour.one).ok_or_else(|| fail(format!("{actor} is no kind with \"one\": true")))?;
            let (ty, names) = self.field_of(k, f).ok_or_else(|| fail(format!("{actor} has no field {f}")))?;
            (format!("{actor}.{f}"), ty.to_string(), names)
        } else if let Some((ty, names)) = self.me().and_then(|k| self.field_of(k, target)) {
            if target == "kind" || target == "state" {
                return Err(fail(format!("{target} is not set by a row{}", if target == "state" { ": go to a state" } else { "" })));
            }
            (format!("{}->{target}", self.ptr), ty.to_string(), names)
        } else if let Some(v) = self.model.variables.iter().find(|v| v.name == target) {
            setter = self.model.setters.iter().any(|s| s == target);
            (target.to_string(), v.c().to_string(), None)
        } else {
            return Err(fail(format!("there is no field or variable called {target}")));
        };
        let c = self.formula(to, names.as_ref())?;
        // a value of the library that gives the type already needs no cast
        let same = matches!(parse(&to.text), Ok(Expr::Call(n, _)) if self.lib.iter().any(|e| e.name == n && e.ret == ty));
        let c = if same { c } else { cast(&ty, c) };
        if setter {
            out.push(format!("{ind}assets_set_{lhs}({c});"));
        } else {
            out.push(format!("{ind}{lhs} = {c};"));
        }
        Ok(())
    }

    fn kind_named(&self, name: &str, line: usize, what: &str) -> Result<usize, Failure> {
        self.model
            .kinds
            .iter()
            .position(|k| k.name == name)
            .ok_or_else(|| self.fail_at(line, format!("{what} {name}: there is no kind of actor called {name} (no {name}.actor.json)")))
    }

    /// A loop over the actors of a kind, its pointer `a1`, `a2` by depth; `body` writes what each does.
    fn for_each(&mut self, ki: usize, ind: &str, out: &mut Vec<String>, body: &mut EachBody<'a, '_>) -> Result<(), Failure> {
        let model = self.model;
        let (pi, from, to) = slots(model, ki);
        let pool = &model.pools[pi];
        let t = crate::generate::type_name(pool);
        let k = &model.kinds[ki];
        let d = self.depth + 1;
        let p = format!("a{d}");
        if k.behaviour.one {
            out.push(format!("{ind}{{"));
            out.push(format!("{ind}    {t} *{p} = &{};", k.name));
            out.push(String::new());
            body(self, &p, &format!("{ind}    "), out)?;
            out.push(format!("{ind}}}"));
            return Ok(());
        }
        out.push(format!("{ind}for (uint8_t i{d} = {from}; i{d} < {to}; i{d}++) {{"));
        out.push(format!("{ind}    {t} *{p} = &{}_pool[i{d}];", pool.name));
        out.push(String::new());
        out.push(format!("{ind}    if ({p}->kind != KIND_{}) {{", upper(&k.name)));
        out.push(format!("{ind}        continue;"));
        out.push(format!("{ind}    }}"));
        body(self, &p, &format!("{ind}    "), out)?;
        out.push(format!("{ind}}}"));
        Ok(())
    }

    pub(crate) fn items(&mut self, items: &[Item], ind: &str, out: &mut Vec<String>) -> Result<(), Failure> {
        // whether the line before closes a row that an otherwise may continue
        let mut chain = false;
        for it in items {
            match it {
                Item::Row { cond, otherwise, then, stop, line } => {
                    let head = match cond {
                        Some(c) => format!("if ({})", self.formula(c, None)?),
                        None => String::new(),
                    };
                    if *otherwise {
                        if !chain {
                            return Err(self.fail_at(*line, "an otherwise row follows a row with an if"));
                        }
                        out.pop();
                        out.push(if head.is_empty() { format!("{ind}}} else {{") } else { format!("{ind}}} else {head} {{") });
                    } else {
                        out.push(format!("{ind}{head} {{"));
                    }
                    self.items(then, &format!("{ind}    "), out)?;
                    if *stop {
                        out.push(format!("{ind}    return;"));
                    }
                    out.push(format!("{ind}}}"));
                    chain = cond.is_some();
                    continue;
                }
                Item::Set { target, to } => self.assign(target, to, ind, out)?,
                Item::Go { state, line } => match self.go(state, *line)? {
                    (Some(cond), st) => {
                        out.push(format!("{ind}if ({cond}) {{"));
                        out.push(format!("{ind}    {st}"));
                        out.push(format!("{ind}}}"));
                    }
                    (None, st) => out.push(format!("{ind}{st}")),
                },
                Item::Do { call } => {
                    let file = self.file.clone();
                    let fail = |why: String| Failure(format!("{}:{}: {}: {why}", file, call.line, call.text));
                    let e = parse(&call.text).map_err(fail)?;
                    let Expr::Call(name, args) = &e else {
                        return Err(fail("do takes an action, save() or play_song(chase)".to_string()));
                    };
                    let c = match self.built_in(name, args).map_err(fail)? {
                        Some(c) => c,
                        None => {
                            self.check_kind(name, EntryKind::Action).map_err(fail)?;
                            args.iter().try_for_each(|a| self.no_actions(a)).map_err(fail)?;
                            self.call(name, args, None).map_err(fail)?.0
                        }
                    };
                    out.push(format!("{ind}{c};"));
                }
                Item::Each { kind, then, line } => {
                    let ki = self.kind_named(kind, *line, "each")?;
                    let then = then.clone();
                    let saved = (self.kind, self.ptr.clone(), self.state, self.depth);
                    self.for_each(ki, ind, out, &mut |ctx, p, inner, out| {
                        ctx.kind = Some(ki);
                        ctx.ptr = p.to_string();
                        ctx.state = None;
                        ctx.depth += 1;
                        ctx.items(&then, inner, out)
                    })?;
                    (self.kind, self.ptr, self.state, self.depth) = saved;
                }
                Item::Tick { kind, line } => {
                    let ki = self.kind_named(kind, *line, "tick")?;
                    let k = &self.model.kinds[ki];
                    let ticks = k.behaviour.walk.is_some()
                        || k.behaviour.on.iter().chain(k.behaviour.states.iter().flat_map(|s| s.on.iter())).any(|(n, _)| n == "tick");
                    if !ticks {
                        return Err(self.fail_at(*line, format!("tick {kind}: {kind} has no event tick and does not walk, so a tick does nothing")));
                    }
                    let f = format!("{}_tick", k.name);
                    if k.behaviour.one {
                        out.push(format!("{ind}{f}(&{});", k.name));
                    } else {
                        self.for_each(ki, ind, out, &mut |_, p, inner, out| {
                            out.push(format!("{inner}{f}({p});"));
                            Ok(())
                        })?;
                    }
                }
                Item::Send { event, line } => {
                    let Some(k) = self.me() else {
                        return Err(self.fail_at(*line, format!("send {event}: no actor acts here to send it to: send it in each")));
                    };
                    let has = k.behaviour.on.iter().chain(k.behaviour.states.iter().flat_map(|s| s.on.iter())).any(|(n, _)| n == event);
                    if !has || ["spawn", "tick", "cell"].contains(&event.as_str()) || event.contains(' ') {
                        return Err(self.fail_at(*line, format!("send {event}: {} has no event {event} of its own to send", k.name)));
                    }
                    out.push(format!("{ind}{}_{}({});", k.name, event, self.ptr));
                }
                Item::Scene { scene, line } => {
                    if !self.model.scenes.iter().any(|s| &s.name == scene) {
                        return Err(self
                            .fail_at(*line, format!("scene {scene}: there is no scene called {scene} (no {scene}.scene.json in the game file's \"scenes\")")));
                    }
                    out.push(format!("{ind}assets_next_scene = {};", scene_constant(scene, None)));
                }
            }
            chain = false;
        }
        Ok(())
    }

    /// The C of `go`: an actor's state, the scene's, or "scene.state" from anywhere.
    fn go(&self, state: &str, line: usize) -> Result<(Option<String>, String), Failure> {
        if let Some((scene, st)) = state.split_once('.') {
            let Some(s) = self.model.scenes.iter().find(|s| s.name == scene) else {
                return Err(self.fail_at(line, format!("go {state}: there is no scene called {scene}")));
            };
            if !s.states.iter().any(|x| x.name == st) {
                return Err(self.fail_at(line, format!("go {state}: the scene {scene} has no state called {st}")));
            }
            let call = format!("{scene}_go({});", scene_constant(scene, Some(st)));
            if self.scene.is_some_and(|si| self.model.scenes[si].name == scene) {
                return Ok((None, call));
            }
            return Ok((Some(format!("assets_scene == {}", scene_constant(scene, None))), call));
        }
        if let Some(me) = self.me() {
            if !me.behaviour.states.iter().any(|s| s.name == state) {
                return Err(self.fail_at(
                    line,
                    format!(
                        "go {state}: {} has no state called {state}{}",
                        me.name,
                        if me.behaviour.states.is_empty() {
                            String::new()
                        } else {
                            format!(" (it has {})", me.behaviour.states.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", "))
                        }
                    ),
                ));
            }
            return Ok((None, format!("{}->state = {};", self.ptr, state_constant(&me.name, state))));
        }
        let Some(si) = self.scene else {
            return Err(self.fail_at(line, format!("go {state}: no actor and no scene has states here; a scene's is named scene.state")));
        };
        let s = &self.model.scenes[si];
        if !s.states.iter().any(|x| x.name == state) {
            return Err(self.fail_at(line, format!("go {state}: the scene {} has no state called {state}", s.name)));
        }
        Ok((None, format!("{}_go({});", s.name, scene_constant(&s.name, Some(state)))))
    }

    /// The build's actions: spawn(), save(), touches(), map_colours(), colours(first, count, r, g, b).
    fn built_in(&mut self, name: &str, args: &[Expr]) -> Result<Option<String>, String> {
        if !BUILT_IN.contains(&name) || self.lib.iter().any(|e| e.name == name) {
            return Ok(None);
        }
        let arity = if name == "colours" { 5 } else { 0 };
        if args.len() != arity {
            return Err(match name {
                "colours" => {
                    "colours takes five: colours(first, count, red, green, blue), colours of the background's palettes in one colour of 8 bits a channel"
                        .to_string()
                }
                _ => format!("{name} takes nothing: {name}()"),
            });
        }
        let map_name = self.model.map.as_ref().filter(|_| self.model.plays_map()).map(|w| w.name.clone());
        let map = || map_name.clone();
        Ok(Some(match name {
            "spawn" => {
                let w = map().ok_or("spawn() spawns the actors of the scene's map, and no scene plays one")?;
                if !self.model.maps.contains(&w) {
                    return Err(format!("spawn(): no kind of actor spawns from {w}"));
                }
                format!("{w}_spawn({w}_level)")
            }
            "save" => {
                if self.model.save_mark.is_none() {
                    return Err("save(): no variable is saved".to_string());
                }
                "assets_save()".to_string()
            }
            "touches" => {
                if !self
                    .model
                    .kinds
                    .iter()
                    .any(|k| k.behaviour.on.iter().chain(k.behaviour.states.iter().flat_map(|s| s.on.iter())).any(|(n, _)| n.starts_with("touch ")))
                {
                    return Err("touches(): no kind of actor has an event touch".to_string());
                }
                "assets_touches()".to_string()
            }
            "map_colours" => {
                let w = map().ok_or("map_colours() sets the colours of the scene's map, and no scene plays one")?;
                format!("{w}_colours()")
            }
            _ => {
                let mut c = Vec::new();
                for a in args {
                    c.push(cast("uint8_t", bare(self.expr(a, None)?.0)));
                }
                format!("assets_colours({})", c.join(", "))
            }
        }))
    }
}

/// The rows of an event in a kind: the kind's, then those of the state the actor is in. None without any.
fn event_body(ctx: &mut Ctx, event: &str) -> Result<Option<Vec<String>>, Failure> {
    let kind = &ctx.model.kinds[ctx.kind.expect("a kind's event")];
    let mut out = Vec::new();
    let mut any = false;
    if let Some((_, items)) = kind.behaviour.on.iter().find(|(n, _)| n == event) {
        ctx.state = None;
        ctx.items(items, "    ", &mut out)?;
        any = true;
    }
    let cases: Vec<(usize, &Vec<Item>)> =
        kind.behaviour.states.iter().enumerate().filter_map(|(i, s)| s.on.iter().find(|(n, _)| n == event).map(|(_, items)| (i, items))).collect();
    if !cases.is_empty() {
        out.push("    switch (a->state) {".to_string());
        for (i, items) in cases {
            out.push(format!("    case {}:", state_constant(&kind.name, &kind.behaviour.states[i].name)));
            ctx.state = Some(i);
            ctx.items(items, "        ", &mut out)?;
            out.push("        break;".to_string());
        }
        out.push("    }".to_string());
        any = true;
    }
    ctx.state = None;
    Ok(if any { Some(out) } else { None })
}

fn walk_header(model: &Model, w: &WalkMap, sets: &[Vec<String>], out: &mut Compiled) {
    out.header.push(String::new());
    out.header.push(format!("/* --- walking on the map {} ----------------------------------------------------------------------- */", w.name));
    if !model.plays_map() {
        out.header.push(format!(
            "/* The game's: the kind of the cell (x, y) of the map {} now, its number in {}_KIND_LIST; off the map, what the game says. */",
            w.name,
            upper(&w.name)
        ));
    } else {
        out.header.push(format!(
            "/* The kind of the cell (x, y) of the map {} now, its number in {}_KIND_LIST; off the map, the cell on the other side. */",
            w.name,
            upper(&w.name)
        ));
    }
    out.header.push(format!("uint8_t {}_cell(int8_t x, int8_t y);", w.name));
    out.header.push(format!(
        "enum {{ {} }};   /* the kinds of cell of {}, in a formula cell(x, y) = {} */",
        cell_names(w).iter().map(|(_, c)| c.as_str()).collect::<Vec<_>>().join(", "),
        w.name,
        w.kinds.last().map_or("wall", |k| k.as_str())
    ));
    if sets.is_empty() {
        return;
    }
    out.source.push(String::new());
    out.source.push(format!("/* --- walking on the map {}: the kinds of cell each set of walls holds ------------------------------- */", w.name));
    out.source.push(format!("static const uint8_t WALK_WALLS[{}][{}_KIND_COUNT] = {{", sets.len(), upper(&w.name)));
    for s in sets {
        let row: Vec<&str> = w.kinds.iter().map(|k| if s.contains(k) { "1" } else { "0" }).collect();
        out.source.push(format!("    {{ {} }},   /* {} */", row.join(", "), if s.is_empty() { "none".to_string() } else { s.join(", ") }));
    }
    out.source.push("};".to_string());
    out.source.push(String::new());
    out.source.push("static bool sdevkit_grid_open(int8_t cell_x, int8_t cell_y, uint8_t dir, uint8_t pass)".to_string());
    out.source.push("{".to_string());
    out.source
        .push(format!("    return !WALK_WALLS[pass][{}_cell((int8_t)(cell_x + SDEVKIT_GRID_DX[dir]), (int8_t)(cell_y + SDEVKIT_GRID_DY[dir]))];", w.name));
    out.source.push("}".to_string());
}

fn speed_line(c: &str) -> String {
    if simple(c) { c.to_string() } else { format!("(uint8_t)({c})") }
}

/// The tick of a walking kind: its rows of tick, then its steps of this tick.
fn walk_tick(ctx: &mut Ctx, w: &Walk, wm: &WalkMap, t: &str, tick_rows: bool, has_cell: bool, out: &mut Compiled) -> Result<(), Failure> {
    let ki = ctx.kind.expect("a kind walks");
    let k = &ctx.model.kinds[ki];
    let b = &k.behaviour;
    let speeds: Vec<Option<&Src>> =
        if b.states.is_empty() { vec![w.speed.as_ref()] } else { b.states.iter().map(|s| s.speed.as_ref().or(w.speed.as_ref())).collect() };
    if let Some(i) = speeds.iter().position(|s| s.is_none()) {
        let whose = if b.states.is_empty() { String::new() } else { format!(" (the state {} has none)", b.states[i].name) };
        return Err(Failure(format!("{}:{}: walk has no \"speed\": sixteenths of a pixel a tick{whose}", k.file, w.line)));
    }
    let mut compiled = Vec::new();
    for (i, s) in speeds.iter().enumerate() {
        ctx.state = if b.states.is_empty() { None } else { Some(i) };
        compiled.push(ctx.formula(s.expect("checked"), None)?);
    }
    ctx.state = None;
    let pass_any = ctx.pass_c();
    let shift = wm.cell.trailing_zeros();
    let mask = wm.cell - 1;
    out.header.push(format!("void {}_tick({t} *a);   /* a tick of an actor {}: its rows of tick, then it walks */", k.name, k.name));
    let s = &mut out.source;
    s.push(String::new());
    s.push(format!("void {}_tick({t} *a)", k.name));
    s.push("{".to_string());
    s.push("    uint8_t speed;".to_string());
    s.push(String::new());
    if tick_rows {
        s.push(format!("    {}_on_tick(a);", k.name));
    }
    if compiled.iter().all(|c| *c == compiled[0]) {
        s.push(format!("    speed = {};", speed_line(&compiled[0])));
    } else {
        s.push("    switch (a->state) {".to_string());
        for (i, c) in compiled.iter().enumerate() {
            s.push(format!("    case {}:", state_constant(&k.name, &b.states[i].name)));
            s.push(format!("        speed = {};", speed_line(c)));
            s.push("        break;".to_string());
        }
        s.push("    default:".to_string());
        s.push("        speed = 0;".to_string());
        s.push("    }".to_string());
    }
    s.push("    a->sub = (uint8_t)(a->sub + speed);".to_string());
    s.push("    while (a->sub >= 16) {   /* a pixel at a time: on a cell, it may turn */".to_string());
    s.push("        a->sub = (uint8_t)(a->sub - 16);".to_string());
    if has_cell || w.stop_at_walls {
        s.push(format!("        if ((a->x & {mask}) == 0 && (a->y & {mask}) == 0) {{"));
        if has_cell {
            s.push(format!("            {}_on_cell(a);", k.name));
        }
        if w.stop_at_walls {
            s.push(format!("            if (!sdevkit_grid_open((int8_t)(a->x >> {shift}), (int8_t)(a->y >> {shift}), a->dir, {pass_any})) {{"));
            s.push("                a->sub = 0;   /* against a wall: it waits there */".to_string());
            s.push("                return;".to_string());
            s.push("            }".to_string());
        }
        s.push("        }".to_string());
    }
    s.push("        a->x = (int16_t)(a->x + SDEVKIT_GRID_DX[a->dir]);".to_string());
    s.push("        a->y = (int16_t)(a->y + SDEVKIT_GRID_DY[a->dir]);".to_string());
    if w.wrap {
        let m = upper(&wm.name);
        s.push(format!("        if (a->x < -{m}_CELL) {{   /* off one side of the map, back on the other */"));
        s.push(format!("            a->x = (int16_t)(a->x + {m}_WIDTH * {m}_CELL + {m}_CELL);"));
        s.push(format!("        }} else if (a->x > {m}_WIDTH * {m}_CELL) {{"));
        s.push(format!("            a->x = (int16_t)(a->x - {m}_WIDTH * {m}_CELL - {m}_CELL);"));
        s.push("        }".to_string());
    }
    s.push("    }".to_string());
    s.push("}".to_string());
    Ok(())
}

/// The look of an actor of the kind: its anim, frame and palette, set before it is drawn.
fn look_lines(ctx: &mut Ctx) -> Result<Vec<String>, Failure> {
    let k = &ctx.model.kinds[ctx.kind.expect("a kind's look")];
    let b = &k.behaviour;
    let one = |ctx: &mut Ctx, look: &Look, ind: &str| -> Result<Vec<String>, Failure> {
        let mut l = Vec::new();
        for (key, s) in [("anim", &look.anim), ("frame", &look.frame), ("palette", &look.palette)] {
            if let Some(s) = s {
                ctx.assign(key, s, ind, &mut l)?;
            }
        }
        Ok(l)
    };
    if !b.states.iter().any(|s| s.look.anim.is_some() || s.look.frame.is_some() || s.look.palette.is_some()) {
        return one(ctx, &b.look, "        ");
    }
    let mut lines = vec!["        switch (a->state) {".to_string()];
    for (si, s) in b.states.iter().enumerate() {
        let merged = Look {
            anim: s.look.anim.clone().or(b.look.anim.clone()),
            frame: s.look.frame.clone().or(b.look.frame.clone()),
            palette: s.look.palette.clone().or(b.look.palette.clone()),
        };
        ctx.state = Some(si);
        let l = one(ctx, &merged, "            ")?;
        if !l.is_empty() {
            lines.push(format!("        case {}:", state_constant(&k.name, &s.name)));
            lines.extend(l);
            lines.push("            break;".to_string());
        }
    }
    ctx.state = None;
    lines.push("        }".to_string());
    Ok(lines)
}

/// A context for a kind's rows.
pub(crate) fn kind_ctx<'a>(model: &'a Model, lib: &'a [Entry], passes: &'a [Passes], ki: usize) -> Ctx<'a> {
    Ctx { model, lib, kind: Some(ki), ptr: "a".to_string(), state: None, passes, scene: None, depth: 0, used: Vec::new(), file: model.kinds[ki].file.clone() }
}

/// Compiles the behaviours of the model's kinds.
pub(crate) fn compile(model: &Model, lib: &[Entry], walk_map: Option<&WalkMap>) -> Result<Compiled, Failure> {
    let mut out = Compiled::default();
    let mut used: Vec<String> = Vec::new();
    let (sets, passes) = passes(model);
    if let Some(w) = walk_map {
        if !sets.is_empty() {
            used.push("sdevkit/game/grid.h".to_string());
        }
        walk_header(model, w, &sets, &mut out);
    }

    for (ki, k) in model.kinds.iter().enumerate() {
        let b = &k.behaviour;
        let pi = model.pools.iter().position(|p| p.kinds.contains(&ki)).expect("every kind is in a pool");
        let pool = &model.pools[pi];
        let t = crate::generate::type_name(pool);
        if !b.states.is_empty() {
            out.header.push(String::new());
            let list: Vec<String> = b.states.iter().map(|s| state_constant(&k.name, &s.name)).collect();
            out.header.push(format!("enum {{ {} }};   /* the states of {}: its state */", list.join(", "), k.name));
        }
        if b.one {
            let slot = pool.kinds.iter().position(|&x| x == ki).unwrap_or(0);
            out.header.push(format!("#define {} ({}_pool[{slot}])   /* the one {} */", k.name, pool.name, k.name));
        }
        if let Some(table) = &passes[ki].table {
            out.source.push(String::new());
            out.source.push(format!("/* The set of walls (WALK_WALLS) of each state of {}. */", k.name));
            out.source.push(format!(
                "static const uint8_t {table}[{}] = {{ {} }};",
                passes[ki].per_state.len(),
                passes[ki].per_state.iter().map(|s| s.to_string()).collect::<Vec<_>>().join(", ")
            ));
        }
        let mut ctx = kind_ctx(model, lib, &passes, ki);

        let mut events: Vec<&str> = Vec::new();
        for (n, _) in b.on.iter().chain(b.states.iter().flat_map(|s| s.on.iter())) {
            if !events.contains(&n.as_str()) {
                events.push(n);
            }
        }
        if events.contains(&"cell") && b.walk.is_none() {
            return Err(Failure(format!("{}: the event cell is walk's, when the actor stands on a cell, and {} does not walk", k.file, k.name)));
        }
        let mut tick_rows = false;
        for &ev in &events {
            let touched = match ev.strip_prefix("touch ") {
                Some(other) => {
                    let Some(oi) = model.kinds.iter().position(|o| o.name == other) else {
                        return Err(Failure(format!("{}: the event {ev}: there is no kind of actor called {other}", k.file)));
                    };
                    if !model.kinds[oi].behaviour.one || oi == ki {
                        return Err(Failure(format!(
                            "{}: the event {ev}: an actor touches the one actor of a kind with \"one\": true, and {other} is none",
                            k.file
                        )));
                    }
                    Some(oi)
                }
                None => None,
            };
            let Some(body) = event_body(&mut ctx, ev)? else {
                continue;
            };
            // spawn, cell, touch and the tick of a walker are the build's to call; tick otherwise and the game's events are public
            let (fname, public) = match ev {
                "spawn" => (format!("{}_on_spawn", k.name), false),
                "cell" => (format!("{}_on_cell", k.name), false),
                "tick" if b.walk.is_some() => (format!("{}_on_tick", k.name), false),
                "tick" => (format!("{}_tick", k.name), true),
                _ if touched.is_some() => (format!("{}_{}", k.name, event_c(ev)), false),
                other => (format!("{}_{other}", k.name), true),
            };
            tick_rows |= ev == "tick";
            out.source.push(String::new());
            if public {
                let what = if ev == "tick" { "its rows of tick".to_string() } else { format!("its rows of the event {ev}") };
                out.header.push(format!("void {fname}({t} *a);   /* an actor {}: {what} */", k.name));
                out.source.push(format!("void {fname}({t} *a)"));
            } else {
                out.source.push(format!("static void {fname}({t} *a)"));
            }
            out.source.push("{".to_string());
            out.source.extend(body);
            out.source.push("}".to_string());
            if ev == "spawn" {
                while out.spawned.len() <= pi {
                    out.spawned.push(Vec::new());
                }
                out.spawned[pi].push((format!("KIND_{}", upper(&k.name)), fname.clone()));
            }
            if let Some(oi) = touched {
                out.touches.push((ki, oi, fname));
            }
        }
        if let (Some(w), Some(wm)) = (&b.walk, walk_map) {
            walk_tick(&mut ctx, w, wm, &t, tick_rows, events.contains(&"cell"), &mut out)?;
        }
        for h in ctx.used {
            if !used.contains(&h) {
                used.push(h);
            }
        }
    }

    // the looks, for the drawing
    for pool in &model.pools {
        let t = crate::generate::type_name(pool);
        let mut body = Vec::new();
        for &ki in &pool.kinds {
            let k = &model.kinds[ki];
            let mut ctx = kind_ctx(model, lib, &passes, ki);
            let lines = look_lines(&mut ctx)?;
            for h in ctx.used {
                if !used.contains(&h) {
                    used.push(h);
                }
            }
            if !lines.is_empty() {
                body.push(format!("    case KIND_{}:", upper(&k.name)));
                body.extend(lines);
                body.push("        break;".to_string());
            }
        }
        out.looks.push(if body.is_empty() {
            None
        } else {
            let mut f = vec![format!("static void look_{}({t} *a)", pool.name), "{".to_string(), "    switch (a->kind) {".to_string()];
            f.extend(body);
            f.push("    }".to_string());
            f.push("}".to_string());
            Some(f)
        });
    }
    while out.spawned.len() < model.pools.len() {
        out.spawned.push(Vec::new());
    }
    out.includes = used;
    Ok(out)
}

/// Checks what does not need the formulas: the events, states, walls and one actors of the kinds.
pub(crate) fn check(model: &Model, walk_map: Option<&WalkMap>) -> Result<(), Failure> {
    for (ki, k) in model.kinds.iter().enumerate() {
        let b = &k.behaviour;
        if let Some(w) = &b.walk {
            let wm = walk_map.expect("a walking kind has its map");
            for wall in w.walls.iter().chain(b.states.iter().flat_map(|s| s.passes.iter())) {
                if !wm.kinds.contains(wall) {
                    return Err(Failure(format!("{}: {wall} is no kind of cell of the map {} (it has {})", k.file, wm.name, wm.kinds.join(", "))));
                }
            }
            for s in &b.states {
                if let Some(p) = s.passes.iter().find(|p| !w.walls.contains(p)) {
                    return Err(Failure(format!("{}: the state {} passes {p}, which is no wall of {}", k.file, s.name, k.name)));
                }
            }
        }
        for (n, _) in b.on.iter().chain(b.states.iter().flat_map(|s| s.on.iter())) {
            if !["spawn", "tick", "cell"].contains(&n.as_str()) && !n.contains(' ') {
                let c = format!("{}_{n}", k.name);
                if model.kinds.iter().any(|o| format!("{}_tick", o.name) == c || format!("{}_spawn", o.name) == c) {
                    return Err(Failure(format!("{}: the event {n} would be the C function {c}, which is another's", k.file)));
                }
            }
        }
        if b.one {
            let pool = model.pools.iter().find(|p| p.kinds.contains(&ki)).expect("every kind is in a pool");
            let at = pool.kinds.iter().position(|&x| x == ki).unwrap_or(0);
            if pool.kinds[..at].iter().any(|&o| !model.kinds[o].behaviour.one) {
                return Err(Failure(format!(
                    "{}: {} has \"one\": true, and comes after a kind of many in the pool {}: the kinds with one actor come first, each in its slot",
                    k.file, k.name, pool.name
                )));
            }
        }
    }
    Ok(())
}
