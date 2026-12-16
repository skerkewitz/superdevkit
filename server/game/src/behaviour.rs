//! An actor kind's behaviour (ADR-6HDA87MF): its states, its events of rows, its look, and the
//! behaviour "walk", read from its file and compiled to C.
//!
//! An event is a list of rows and actions. Every row whose condition holds runs, top to bottom; a row
//! marked `otherwise` runs only when the row before it did not (with an `if` of its own, it is the
//! next test of the chain), and a row marked `stop` ends the event when it ran. A row holds actions
//! and rows of its own. The actions: `set` a field or a variable `to` a formula, `go` to a state, `do`
//! an action of the library. The kind's rows of an event run first, then those of the state the actor
//! is in.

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
    pub walk: Option<Walk>,
    pub look: Look,
    pub on: Vec<(String, Vec<Item>)>,
    pub states: Vec<State>,
}

/// The events every kind may have; any other is the game's, sent to an actor from C.
const EVENTS: [&str; 3] = ["spawn", "tick", "cell"];

/// The fields "walk" gives an actor.
pub(crate) fn walk_fields() -> Vec<Field> {
    vec![
        Field { name: "dir".to_string(), ty: Type::Choice(["right", "up", "left", "down", "none"].iter().map(|s| s.to_string()).collect()) },
        Field { name: "sub".to_string(), ty: Type::Range(0, 255) },
    ]
}

// --- reading -------------------------------------------------------------------------------------------------

fn src(file: &File, v: &Value, what: &str) -> Result<Src, Failure> {
    match &v.v {
        V::Str(s) => Ok(Src { text: s.clone(), line: v.line }),
        V::Number(_) => Ok(Src { text: file.int(v, what)?.to_string(), line: v.line }),
        V::Bool(b) => Ok(Src { text: if *b { "1" } else { "0" }.to_string(), line: v.line }),
        _ => Err(file.fail(v.line, format!("{what} is a formula, \"14 + level\""))),
    }
}

fn flag(file: &File, m: &[(String, Value)], key: &str) -> Result<bool, Failure> {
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

fn read_items(file: &File, v: &Value, what: &str) -> Result<Vec<Item>, Failure> {
    let a = v.array().ok_or_else(|| file.fail(v.line, format!("{what} is a list of rows and actions, [ {{ \"if\": ..., \"then\": [...] }} ]")))?;
    let mut out = Vec::new();
    for x in a {
        let m = x.object().ok_or_else(|| file.fail(x.line, "a row is { \"if\": ..., \"then\": [...] }, an action { \"set\": ..., \"to\": ... }, { \"go\": ... } or { \"do\": ... }"))?;
        if json::get(m, "then").is_some() || json::get(m, "if").is_some() || json::get(m, "otherwise").is_some() {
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
            let target = file.string(t, "\"set\" (a field or a variable)")?.to_string();
            let to = json::get(m, "to").ok_or_else(|| file.fail(x.line, format!("set {target}: \"to\" is missing, the formula of its new value")))?;
            out.push(Item::Set { target, to: src(file, to, "\"to\"")? });
        } else if let Some(s) = json::get(m, "go") {
            file.object(x, "the action go", &["go"])?;
            out.push(Item::Go { state: file.string(s, "\"go\" (a state)")?.to_string(), line: s.line });
        } else if let Some(c) = json::get(m, "do") {
            file.object(x, "the action do", &["do"])?;
            out.push(Item::Do { call: src(file, c, "\"do\"")? });
        } else {
            return Err(file.fail(x.line, "a row is { \"if\": ..., \"then\": [...] }, an action { \"set\": ..., \"to\": ... }, { \"go\": ... } or { \"do\": ... }"));
        }
    }
    Ok(out)
}

fn read_on(file: &File, v: &Value, states: bool) -> Result<Vec<(String, Vec<Item>)>, Failure> {
    let m = v.object().ok_or_else(|| file.fail(v.line, "\"on\" is an object { \"tick\": [rows], ... }"))?;
    let mut out = Vec::new();
    for (name, list) in m {
        file.c_name(list, name, "the event")?;
        if name == "spawn" && states {
            return Err(file.fail(list.line, "spawn is the kind's event, not a state's: an actor is spawned before it is in a state"));
        }
        out.push((name.clone(), read_items(file, list, &format!("the event {name}"))?));
    }
    Ok(out)
}

/// The behaviour of an actor file: "one", "walk", "look", "on", "states".
pub(crate) fn read(file: &File, m: &[(String, Value)]) -> Result<Behaviour, Failure> {
    let mut b = Behaviour { one: flag(file, m, "one")?, ..Behaviour::default() };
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
        b.on = read_on(file, o, false)?;
    }
    if let Some(sv) = json::get(m, "states") {
        let sm = sv.object().filter(|s| !s.is_empty()).ok_or_else(|| file.fail(sv.line, "\"states\" is an object { \"name\": { ... } }, the first the one an actor starts in"))?;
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
                on: json::get(stm, "on").map(|o| read_on(file, o, true)).transpose()?.unwrap_or_default(),
            });
        }
    }
    Ok(b)
}

// --- compiling -----------------------------------------------------------------------------------------------

/// What the level file a kind walks on gives: its C name, its kinds of cell and the size of a cell.
#[derive(Debug, Clone)]
pub(crate) struct WalkMap {
    pub name: String,
    pub kinds: Vec<String>,
    pub cell: u32,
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
}

/// A name's meaning beside a number: its choices, as (word, C constant).
type Names = Vec<(String, String)>;

struct Ctx<'a> {
    model: &'a Model,
    lib: &'a [Entry],
    walk: Option<&'a WalkMap>,
    kind: usize,
    /// the state the code runs in, when it is known
    state: Option<usize>,
    /// the C of the pass sets: for the kind's code that runs in any state
    pass_any: String,
    pass: &'a dyn Fn(usize) -> usize,
    /// the headers of the library entries it called
    used: Vec<String>,
    file: &'a str,
}

fn upper(s: &str) -> String {
    s.to_ascii_uppercase()
}

/// The constant of a state: CAT_HOME.
pub(crate) fn state_constant(kind: &str, state: &str) -> String {
    format!("{}_{}", upper(kind), upper_id(state))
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

/// Strips the parentheses around a whole expression.
fn bare(c: String) -> String {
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
    if let Some(f) = c.strip_prefix("a->") {
        return word(f);
    }
    if let Some((x, f)) = c.split_once('.') {
        return word(x) && word(f);
    }
    word(c) || (c.starts_with('-') && c[1..].chars().all(|ch| ch.is_ascii_digit()))
}

/// C as a value of type `ty`: with a cast, unless it is one name or number or has the cast already.
fn cast(ty: &str, c: String) -> String {
    let own = format!("({ty})(");
    if simple(&c) || (c.starts_with(&own) && bare(c[ty.len() + 2..].to_string()) != c[ty.len() + 2..]) {
        c
    } else {
        format!("({ty})({c})")
    }
}

fn has_call(e: &Expr) -> bool {
    match e {
        Expr::Call(n, args) => !["if", "min", "max"].contains(&n.as_str()) || args.iter().any(has_call),
        Expr::Unary(_, x) => has_call(x),
        Expr::Binary(_, l, r) => has_call(l) || has_call(r),
        _ => false,
    }
}

impl Ctx<'_> {
    fn me(&self) -> &Kind {
        &self.model.kinds[self.kind]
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
        if let Some(w) = self.walk.filter(|_| kind.behaviour.walk.is_some()) {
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

    fn name(&mut self, n: &str, want: Option<&Names>) -> Result<(String, Option<Names>), String> {
        if let Some(w) = want
            && let Some((_, c)) = w.iter().find(|(word, _)| word == n)
        {
            return Ok((c.clone(), Some(w.clone())));
        }
        if let Some(v) = self.actor_value(self.me(), "a->", n) {
            return Ok(v);
        }
        if let Some(w) = self.walk.filter(|_| self.me().behaviour.walk.is_some()) {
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
        if let Some(i) = self.me().behaviour.states.iter().position(|s| s.name == n) {
            found.push((state_constant(&self.me().name, n), i));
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
        match self.state {
            Some(s) => (self.pass)(s).to_string(),
            None => self.pass_any.clone(),
        }
    }

    /// A value the actor gives a parameter of a library function by its name.
    fn bound(&mut self, entry: &Entry, p: &str) -> Result<String, String> {
        if p == "pass" && self.me().behaviour.walk.is_some() {
            return Ok(self.pass_c());
        }
        match self.actor_value(self.me(), "a->", p) {
            Some((c, _)) => Ok(c),
            None => Err(format!("{} takes the actor's {p} ({}), and {} has none", entry.name, entry.at, self.me().name)),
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
            "cell" if self.walk.is_some() && self.me().behaviour.walk.is_some() => {
                if args.len() != 2 {
                    return Err("cell takes two: cell(x, y), the kind of the map's cell (x, y) now".to_string());
                }
                let w = self.walk.expect("checked");
                let x = bare(self.expr(&args[0], None)?.0);
                let y = bare(self.expr(&args[1], None)?.0);
                return Ok((format!("{}_cell({}, {})", w.name, cast("int8_t", x), cast("int8_t", y)), Some(cell_names(w))));
            }
            _ => {}
        }
        let Some(entry) = self.lib.iter().find(|e| e.name == name) else {
            return Err(format!("there is no condition, value or action called {name}"));
        };
        if args.len() != entry.asks.len() {
            return Err(format!(
                "{name} takes {}: {name}({}) ({})",
                entry.asks.len(),
                entry.asks.join(", "),
                entry.at
            ));
        }
        let entry = entry.clone();
        let mut c_args = Vec::new();
        for (ty, p) in &entry.params {
            let c = match entry.asks.iter().position(|a| a == p) {
                Some(i) => {
                    // a parameter called as a field of the actor takes its choices: can_go(up)
                    let names = self.field_of(self.me(), p).and_then(|(_, n)| n);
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
                if let Some(en) = self.lib.iter().find(|x| &x.name == n)
                    && en.kind == EntryKind::Action
                {
                    return self.check_kind(n, EntryKind::Value);
                }
                args.iter().try_for_each(|a| self.no_actions(a))
            }
            Expr::Unary(_, x) => self.no_actions(x),
            Expr::Binary(_, l, r) => self.no_actions(l).and_then(|()| self.no_actions(r)),
            _ => Ok(()),
        }
    }

    fn formula(&mut self, s: &Src, want: Option<&Names>) -> Result<String, Failure> {
        let file = self.file;
        let fail = |why: String| Failure(format!("{}:{}: {}: {why}", file, s.line, s.text));
        let e = parse(&s.text).map_err(fail)?;
        self.no_actions(&e).map_err(fail)?;
        let r = self.expr(&e, want);
        r.map(|(c, _)| bare(c)).map_err(|why| Failure(format!("{}:{}: {}: {why}", self.file, s.line, s.text)))
    }

    fn assign(&mut self, target: &str, to: &Src, ind: &str, out: &mut Vec<String>) -> Result<(), Failure> {
        let file = self.file;
        let fail = |why: String| Failure(format!("{}:{}: set {target}: {why}", file, to.line));
        let (lhs, ty, names) = if let Some((actor, f)) = target.split_once('.') {
            let k = self.model.kinds.iter().find(|k| k.name == actor && k.behaviour.one).ok_or_else(|| fail(format!("{actor} is no kind with \"one\": true")))?;
            let (ty, names) = self.field_of(k, f).ok_or_else(|| fail(format!("{actor} has no field {f}")))?;
            (format!("{actor}.{f}"), ty.to_string(), names)
        } else if let Some((ty, names)) = self.field_of(self.me(), target) {
            if target == "kind" || target == "state" {
                return Err(fail(format!("{target} is not set by a row{}", if target == "state" { ": go to a state" } else { "" })));
            }
            (format!("a->{target}"), ty.to_string(), names)
        } else if let Some(v) = self.model.variables.iter().find(|v| v.name == target) {
            (target.to_string(), v.ty.c().to_string(), None)
        } else {
            return Err(fail(format!("there is no field or variable called {target}")));
        };
        let c = self.formula(to, names.as_ref())?;
        // a value of the library that gives the type already needs no cast
        let same = matches!(parse(&to.text), Ok(Expr::Call(n, _)) if self.lib.iter().any(|e| e.name == n && e.ret == ty));
        let c = if same { c } else { cast(&ty, c) };
        out.push(format!("{ind}{lhs} = {c};"));
        Ok(())
    }

    fn items(&mut self, items: &[Item], ind: &str, out: &mut Vec<String>) -> Result<(), Failure> {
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
                            return Err(Failure(format!("{}:{line}: an otherwise row follows a row with an if", self.file)));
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
                Item::Go { state, line } => {
                    let me = self.me();
                    if !me.behaviour.states.iter().any(|s| &s.name == state) {
                        return Err(Failure(format!(
                            "{}:{line}: go {state}: {} has no state called {state}{}",
                            self.file,
                            me.name,
                            if me.behaviour.states.is_empty() {
                                String::new()
                            } else {
                                format!(" (it has {})", me.behaviour.states.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", "))
                            }
                        )));
                    }
                    out.push(format!("{ind}a->state = {};", state_constant(&me.name, state)));
                }
                Item::Do { call } => {
                    let file = self.file;
                    let fail = |why: String| Failure(format!("{}:{}: {}: {why}", file, call.line, call.text));
                    let e = parse(&call.text).map_err(fail)?;
                    let Expr::Call(name, args) = &e else {
                        return Err(fail("do takes an action of the library, eat(cell_x, cell_y)".to_string()));
                    };
                    self.check_kind(name, EntryKind::Action).map_err(fail)?;
                    args.iter().try_for_each(|a| self.no_actions(a)).map_err(fail)?;
                    let (c, _) = self.call(name, args, None).map_err(fail)?;
                    out.push(format!("{ind}{c};"));
                }
            }
            chain = false;
        }
        Ok(())
    }
}

/// The rows of an event in a kind: the kind's, then those of the state the actor is in. None without any.
fn event_body(ctx: &mut Ctx, event: &str) -> Result<Option<Vec<String>>, Failure> {
    let kind = &ctx.model.kinds[ctx.kind];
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

/// How a kind's code names the set of walls it walks with (WALK_WALLS): in each state, and in its code that
/// runs in any state.
struct Passes {
    per_state: Vec<usize>,
    any: String,
}

fn walk_header(w: &WalkMap, sets: &[Vec<String>], out: &mut Compiled) {
    out.header.push(String::new());
    out.header.push(format!("/* --- walking on the map {} ----------------------------------------------------------------------- */", w.name));
    out.header.push(format!(
        "/* The game's: the kind of the cell (x, y) of the map {} now, its number in {}_KIND_LIST; off the map, what the game says. */",
        w.name,
        upper(&w.name)
    ));
    out.header.push(format!("uint8_t {}_cell(int8_t x, int8_t y);", w.name));
    out.header.push(format!(
        "enum {{ {} }};   /* the kinds of cell of {}, in a formula cell(x, y) = {} */",
        cell_names(w).iter().map(|(_, c)| c.as_str()).collect::<Vec<_>>().join(", "),
        w.name,
        w.kinds.last().map_or("wall", |k| k.as_str())
    ));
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
    out.source.push(format!(
        "    return !WALK_WALLS[pass][{}_cell((int8_t)(cell_x + SDEVKIT_GRID_DX[dir]), (int8_t)(cell_y + SDEVKIT_GRID_DY[dir]))];",
        w.name
    ));
    out.source.push("}".to_string());
}

fn speed_line(c: &str) -> String {
    if simple(c) { c.to_string() } else { format!("(uint8_t)({c})") }
}

/// The tick of a walking kind: its rows of tick, then its steps of this tick.
fn walk_tick(ctx: &mut Ctx, w: &Walk, wm: &WalkMap, t: &str, tick_rows: bool, has_cell: bool, out: &mut Compiled) -> Result<(), Failure> {
    let k = &ctx.model.kinds[ctx.kind];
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
            s.push(format!("            if (!sdevkit_grid_open((int8_t)(a->x >> {shift}), (int8_t)(a->y >> {shift}), a->dir, {})) {{", ctx.pass_any));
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
    let k = &ctx.model.kinds[ctx.kind];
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

/// Compiles the behaviours of the model's kinds.
pub(crate) fn compile(model: &Model, lib: &[Entry], walk_map: Option<&WalkMap>) -> Result<Compiled, Failure> {
    let mut out = Compiled::default();
    let mut used: Vec<String> = Vec::new();

    // the sets of walls: each state's walls without the ones it passes
    let mut sets: Vec<Vec<String>> = Vec::new();
    let mut passes: Vec<Passes> = Vec::new();
    for k in &model.kinds {
        let Some(w) = &k.behaviour.walk else {
            passes.push(Passes { per_state: Vec::new(), any: "0".to_string() });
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
        let per_state: Vec<usize> =
            k.behaviour.states.iter().map(|s| index(w.walls.iter().filter(|x| !s.passes.contains(x)).cloned().collect())).collect();
        let any = if per_state.is_empty() || per_state.iter().all(|&s| s == per_state[0]) {
            per_state.first().copied().unwrap_or(own).to_string()
        } else {
            format!("{}_PASS[a->state]", upper(&k.name))
        };
        passes.push(Passes { per_state, any });
    }
    if let Some(w) = walk_map {
        used.push("sdevkit/game/grid.h".to_string());
        walk_header(w, &sets, &mut out);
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
        if passes[ki].any.contains("_PASS[") {
            out.source.push(String::new());
            out.source.push(format!("/* The set of walls (WALK_WALLS) of each state of {}. */", k.name));
            out.source.push(format!(
                "static const uint8_t {}_PASS[{}] = {{ {} }};",
                upper(&k.name),
                passes[ki].per_state.len(),
                passes[ki].per_state.iter().map(|s| s.to_string()).collect::<Vec<_>>().join(", ")
            ));
        }
        let per_state = passes[ki].per_state.clone();
        let pass_fn = move |s: usize| per_state.get(s).copied().unwrap_or(0);
        let mut ctx = Ctx { model, lib, walk: walk_map, kind: ki, state: None, pass_any: passes[ki].any.clone(), pass: &pass_fn, used: Vec::new(), file: &k.file };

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
            let Some(body) = event_body(&mut ctx, ev)? else { continue };
            // spawn, cell and the tick of a walker are the build's to call; tick otherwise and the game's events are the game's
            let (fname, public) = match ev {
                "spawn" => (format!("{}_on_spawn", k.name), false),
                "cell" => (format!("{}_on_cell", k.name), false),
                "tick" if b.walk.is_some() => (format!("{}_on_tick", k.name), false),
                "tick" => (format!("{}_tick", k.name), true),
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
                out.spawned[pi].push((format!("KIND_{}", upper(&k.name)), fname));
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
            let per_state = passes[ki].per_state.clone();
            let pass_fn = move |s: usize| per_state.get(s).copied().unwrap_or(0);
            let mut ctx = Ctx { model, lib, walk: walk_map, kind: ki, state: None, pass_any: passes[ki].any.clone(), pass: &pass_fn, used: Vec::new(), file: &k.file };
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
            if !EVENTS.contains(&n.as_str()) {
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
