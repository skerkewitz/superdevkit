//! Generator 3 (`dampf.exec.RandomCountingProgram`): random C programs of many small counting loops, for what
//! CountedLoops, Induction and Collapse conclude from a counter, its step and its test. Generator 2 makes each loop
//! from the values its counter shall take, with the step at the end of the round; the loops here are drawn freely
//! and the counter takes what it takes:
//! - counters of every width and sign and walking pointers, up and down, steps 1 to 7, so that a step can pass the
//!   bound and a counter can wrap;
//! - the step before, between or after the accesses of the round, now and then two steps, the second one perhaps
//!   under a condition;
//! - every comparison, either way round, with a constant, a parameter or a global, as `while`, `for`, `do` and
//!   `for (;;)` with a `break`;
//! - the index `i`, `i + k`, `(uint8_t)(i + k)` (which wraps on purpose) and `i * F + k`, in arrays of bytes, of
//!   words and of structs up to 300 bytes, where the offset of a byte's 255 passes 32,767 or 65,535;
//! - a second loop inside, over an array of its own or over the rows of one table, and walks over a whole table row
//!   by row.
//!
//! Each loop is a function that is called with several starts and bounds, 0 and the last values of the type among
//! them. Free of undefined behaviour because the generator runs every call itself ([`Env`]) and keeps only those
//! that end in time and stay inside their arrays.
//!
//! Every random number is drawn in Java's order, so a seed gives Java's program (ADR-6HH0NE0Y).

use std::collections::HashMap;
use std::rc::Rc;

use dampfr_frontend::java_random::JavaRandom;

const LOOPS: i32 = 24;
/// Loops whose calls are in one function, which test_main calls twice: too large to be inlined there as well. One
/// function with all the loops takes the compiler half a minute.
const GROUP: i32 = 4;
const CALLS: usize = 6;
/// Rounds one call may have, with those of the loop inside.
const ROUNDS: i32 = 320;
/// Sizes of the struct whose array the program has: 255 times them is below 32,767, below 65,535 and beyond.
const BIG: [i32; 12] = [3, 5, 24, 127, 128, 129, 130, 200, 256, 257, 258, 300];
const CONSTANTS: [i64; 24] = [0, 0, 0, 1, 1, 2, 3, 4, 5, 10, 12, 20, 31, 100, 126, 127, 128, 129, 200, 253, 254, 255, 256, 299];
const ARGUMENTS: [i64; 27] = [0, 0, 1, 1, 2, 3, 4, 7, 12, 13, 50, 100, 126, 127, 128, 129, 200, 254, 255, 255, 256, 299, 300, -1, -2, -100, -128];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum T {
    U8,
    S8,
    U16,
    S16,
    /// A pointer into the words, as the index of what it points to; outside 0 to the length it is undefined.
    Pointer,
}

const VALUES: [T; 5] = [T::U8, T::S8, T::U16, T::S16, T::Pointer];

impl T {
    fn c(self) -> &'static str {
        match self {
            T::U8 => "uint8_t",
            T::S8 => "int8_t",
            T::U16 => "uint16_t",
            T::S16 => "int16_t",
            T::Pointer => "const uint16_t *",
        }
    }

    fn range(self) -> (i64, i64) {
        match self {
            T::U8 => (0, 0xFF),
            T::S8 => (-0x80, 0x7F),
            T::U16 => (0, 0xFFFF),
            T::S16 => (-0x8000, 0x7FFF),
            T::Pointer => (0, 300),
        }
    }

    fn wrap(self, x: i64) -> Result<i64, Undefined> {
        let (lo, hi) = self.range();
        if self == T::Pointer {
            return if x < lo || x > hi { Err(Undefined) } else { Ok(x) };
        }
        Ok((x - lo).rem_euclid(hi - lo + 1) + lo)
    }
}

/// The call being run does what C leaves undefined, or takes too long: the program leaves it out.
#[derive(Debug)]
struct Undefined;

/// One call as the generator runs it: the values of the counters and parameters, and its rounds.
#[derive(Default)]
struct Env {
    values: HashMap<String, i64>,
    rounds: i32,
}

impl Env {
    fn round(&mut self) -> Result<(), Undefined> {
        self.rounds += 1;
        if self.rounds > ROUNDS { Err(Undefined) } else { Ok(()) }
    }

    fn get(&self, name: &str) -> i64 {
        self.values[name]
    }
}

type Value = Rc<dyn Fn(&Env) -> Result<i64, Undefined>>;
type Test = Rc<dyn Fn(&Env) -> Result<bool, Undefined>>;
/// Runs the statement; false if it left the loop.
type Effect = Rc<dyn Fn(&mut Env) -> Result<bool, Undefined>>;

#[derive(Clone)]
struct Expr {
    c: String,
    v: Value,
}

#[derive(Clone)]
struct Cond {
    c: String,
    t: Test,
}

#[derive(Clone)]
struct Stmt {
    c: String,
    run: Effect,
}

#[derive(Clone)]
struct Counter {
    name: String,
    ty: T,
}

/// A function with one loop, and the arguments of its calls.
struct Loop {
    function: String,
    n: T,
    m: T,
    globals: bool,
    calls: Vec<[i64; 2]>,
}

pub struct RandomCountingProgram {
    rnd: JavaRandom,
    big: i32,
    big_length: i32,
    names: i32,
    /// The first argument of the loop being drawn: a parameter or a global.
    n: Expr,
}

impl RandomCountingProgram {
    pub fn new(seed: i64) -> RandomCountingProgram {
        // neighbouring seeds start alike otherwise
        let mut rnd = JavaRandom::new(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15_u64 as i64) as u64);
        let big = BIG[rnd.next_int_below(BIG.len() as i32) as usize];
        RandomCountingProgram { rnd, big, big_length: 300.min(32_000 / big), names: 0, n: variable("n", "n") }
    }

    pub fn generate(mut self) -> String {
        let mut c = String::from("/* generated by RandomCountingProgram */\n#include <stdint.h>\n\n");
        c += &format!("typedef struct {{\n    uint8_t v;\n    uint8_t pad[{}];\n}} Big;\n\n", self.big - 1);
        c += &format!("uint8_t bytes[300] = {{{}}};\n", self.numbers(300, false, 0xFF));
        c += &format!("uint16_t words[300] = {{{}}};\n", self.numbers(300, false, 0xFFFF));
        c += "const uint8_t rows[12][20] = {";
        for r in 0..12 {
            let row = self.numbers(20, false, 0xFF);
            c += &format!("{{{row}{}", if r < 11 { "}, " } else { "}" });
        }
        let bigs = self.numbers(self.big_length, true, 0xFF);
        c += &format!("}};\nconst Big bigs[{}] = {{{bigs}}};\n\n", self.big_length);
        let mut callers = String::new();
        for k in 0..LOOPS {
            if k % GROUP == 0 {
                callers += &format!("{}void c{}(void)\n{{\n", if k > 0 { "}\n\n" } else { "" }, k / GROUP);
            }
            let l = loop {
                if let Some(l) = self.function(k) {
                    break l;
                }
            };
            c += &l.function;
            self.calls(k, &l, &mut c, &mut callers);
        }
        c += &callers;
        c += "}\n\nvoid test_main(void)\n{\n";
        for k in 0..2 * LOOPS / GROUP {
            c += &format!("    c{}();\n", k % (LOOPS / GROUP));
        }
        c + "}\n"
    }

    /// `rnd.nextInt(n)`.
    fn int(&mut self, n: i32) -> i32 {
        self.rnd.next_int_below(n)
    }

    /// `count` numbers, each `rnd.nextInt() & mask`, as `%d` or as a struct `{%d, {0}}`.
    fn numbers(&mut self, count: i32, structs: bool, mask: i32) -> String {
        (0..count).map(|_| {
            let v = self.rnd.next_int() & mask;
            if structs { format!("{{{v}, {{0}}}}") } else { v.to_string() }
        }).collect::<Vec<_>>().join(", ")
    }

    /// The calls of loop k: one after another with constant arguments, or from a loop over an array of arguments
    /// the compiler cannot see through (one call site: the function is inlined).
    fn calls(&mut self, k: i32, l: &Loop, c: &mut String, main: &mut String) {
        let count = l.calls.len();
        *c += &format!("uint16_t r{k}[{count}];\n");
        if self.int(6) == 0 {
            for (j, a) in l.calls.iter().take(3).enumerate() {
                *main += &indent(&call(k, l, &j.to_string(), &a[0].to_string(), &a[1].to_string()), 4);
            }
        } else {
            let arguments: Vec<String> = l.calls.iter().map(|a| format!("{}, {}", a[0], a[1])).collect();
            *c += &format!("int16_t in{k}[{}] = {{{}}};\n", 2 * count, arguments.join(", "));
            *main += &format!("    for (uint8_t j = 0; j < {count}; j++) {{\n");
            *main += &indent(&call(k, l, "j", &format!("({})in{k}[2 * j]", l.n.c()), &format!("({})in{k}[2 * j + 1]", l.m.c())), 8);
            *main += "    }\n";
        }
        *c += "\n";
    }

    // ---- one loop

    /// A loop drawn at random, with the calls it can have; none if it never does anything that is defined (Java's
    /// `loop(int)`).
    fn function(&mut self, k: i32) -> Option<Loop> {
        self.names = 0;
        let counter = if self.int(2) == 0 { T::U8 } else { VALUES[self.int(5) as usize] };
        let plain = if counter == T::Pointer { T::U16 } else { counter };
        let tn = if self.int(4) != 0 { plain } else { VALUES[self.int(4) as usize] };
        let tm = if self.int(4) != 0 { plain } else { VALUES[self.int(4) as usize] };
        let globals = self.int(4) == 0;
        self.n = variable(&if globals { format!("n{k}") } else { "n".to_string() }, "n");
        let start = if self.int(4) == 0 { self.constant() } else { self.n.clone() };
        let bound = if self.int(5) < 3 {
            self.constant()
        } else {
            variable(&if globals { format!("m{k}") } else { "m".to_string() }, "m")
        };
        let body = if self.int(10) == 0 {
            self.table()
        } else {
            let nest = self.int(4) == 0;
            self.lp(counter, start, bound, nest, &[])
        };
        let mut calls: Vec<[i64; 2]> = Vec::new();
        let mut runs = false;
        let mut tries = 0;
        while tries < 60 && calls.len() < CALLS {
            tries += 1;
            let x = ARGUMENTS[self.int(ARGUMENTS.len() as i32) as usize];
            let y = ARGUMENTS[self.int(ARGUMENTS.len() as i32) as usize];
            let a = [tn.wrap(x).unwrap(), tm.wrap(y).unwrap()];
            // at most 0x7FFF, so that it is one number in int16_t and in the parameter's type
            if a[0] > 0x7FFF || a[1] > 0x7FFF || calls.contains(&a) {
                continue;
            }
            let mut e = Env::default();
            e.values.insert("n".to_string(), a[0]);
            e.values.insert("m".to_string(), a[1]);
            if (body.run)(&mut e).is_err() {
                continue;
            }
            calls.push(a);
            runs |= e.rounds > 0;
        }
        if !runs {
            return None;
        }
        let mut f = String::new();
        if globals {
            f += &format!("{} n{k};\n{} m{k};\n", tn.c(), tm.c());
        }
        let stat = if self.rnd.next_boolean() { "static " } else { "" };
        let params = if globals {
            "(void)".to_string()
        } else {
            format!("([[maybe_unused]] {} n, [[maybe_unused]] {} m)", tn.c(), tm.c())
        };
        f += &format!("{stat}uint16_t f{k}{params}\n{{\n    uint16_t s = 0;\n{}    return s;\n}}\n", indent(&body.c, 4));
        Some(Loop { function: f, n: tn, m: tm, globals, calls })
    }

    /// A loop with a new counter, in a block of its own; `outer` are the counters around it (Java's `loop`).
    fn lp(&mut self, ty: T, start: Expr, bound: Expr, nest: bool, outer: &[Counter]) -> Stmt {
        let i = Counter { name: format!("{}{}", if ty == T::Pointer { "p" } else { "i" }, self.names), ty };
        self.names += 1;
        let mut inside = outer.to_vec();
        inside.push(i.clone());
        let size = if self.int(3) != 0 { 1 } else { 2 + self.int(6) };
        let c = size * if self.int(3) == 0 { 1 } else { -1 };
        let step = self.step(&i, c);
        let stay = self.test(&i, &bound, c);
        let form = self.int(7); // 0-2 while, 3-4 do, 5 for, 6 for (;;)
        let mut body: Vec<Stmt> = Vec::new();
        let accesses = 1 + self.int(2);
        for _ in 0..accesses {
            let a = self.access(&inside);
            body.push(a);
        }
        if nest {
            let at = self.int(body.len() as i32 + 1) as usize;
            let inner = self.inner(&i, outer);
            body.insert(at, inner);
        }
        if form != 5 {
            // before the accesses more often than not: the index is then made from the stepped counter
            let at = if self.int(3) != 0 { 0 } else { self.int(body.len() as i32 + 1) as usize };
            body.insert(at, step.clone());
        }
        if self.int(8) == 0 {
            let by = if self.int(3) != 0 { c } else { -c * 2 };
            let second = self.step(&i, by);
            let at = self.int(body.len() as i32 + 1) as usize;
            let s = if self.rnd.next_boolean() { second } else { when(self.parity(&inside), second) };
            body.insert(at, s);
        }
        if form == 6 {
            let at = self.int(body.len() as i32 + 1) as usize;
            body.insert(at, leave(stay.clone()));
        } else if self.int(10) == 0 {
            let at = self.int(body.len() as i32 + 1) as usize;
            let k = self.constant();
            let t = self.test(&i, &k, c);
            body.insert(at, leave(t));
        }
        let text = indent(&text(&body), 4);
        let head = match form {
            0..=2 => format!("while ({}) {{\n{text}}}", stay.c),
            3 | 4 => format!("do {{\n{text}}} while ({});", stay.c),
            5 => format!("for (; {}; {}) {{\n{text}}}", stay.c, &step.c[..step.c.len() - 1]),
            _ => format!("for (;;) {{\n{text}}}"),
        };
        let after = ty != T::Pointer && self.int(8) == 0;
        let first = if ty == T::Pointer { format!("words + {}", start.c) } else { format!("({})({})", ty.c(), start.c) };
        let c1 = format!("{{\n    {}{}{} = {first};\n{}{}}}", ty.c(), if ty == T::Pointer { "" } else { " " }, i.name,
            indent(&head, 4), if after { format!("    s = (uint16_t)(s * 3u + (uint16_t){});\n", i.name) } else { String::new() });
        let name = i.name;
        Stmt { c: c1, run: Rc::new(move |e: &mut Env| {
            let v = ty.wrap((start.v)(e)?)?;
            e.values.insert(name.clone(), v);
            while form >= 3 && form != 5 || (stay.t)(e)? {
                e.round()?;
                let mut left = false;
                for s in &body {
                    if !(s.run)(e)? {
                        left = true;
                        break;
                    }
                }
                if left {
                    break;
                }
                if form == 5 {
                    (step.run)(e)?;
                } else if (form == 3 || form == 4) && !(stay.t)(e)? {
                    break;
                }
            }
            Ok(true)
        }) }
    }

    /// The rows of the table one after another, upwards: what Collapse makes one loop, and what comes close (a part
    /// of each row, a step that does not divide it, a step of two rows, something done between the rows). Drawn
    /// freely, the loops are hardly ever that.
    fn table(&mut self) -> Stmt {
        let ty = if self.rnd.next_boolean() { T::U8 } else { T::U16 };
        let first = i64::from(if self.int(3) != 0 { 0 } else { self.int(12) });
        let last = i64::from(if self.int(4) != 0 { 12 } else { self.int(13) });
        let row_step = i64::from(if self.int(5) != 0 { 1 } else { 2 });
        let from = i64::from(if self.int(5) != 0 { 0 } else { self.int(20) });
        let to = i64::from(if self.int(4) != 0 { 20 } else { self.int(21) });
        let step = [1, 1, 1, 2, 3, 4, 5][self.int(7) as usize];
        let words = self.rnd.next_boolean(); // one array of words walked by rows, or the table
        let element = if words {
            self.read("words[y * 20 + x]", Rc::new(|e: &Env| Ok(e.get("y") * 20 + e.get("x"))), 300)
        } else {
            self.read("rows[y][x]", Rc::new(|e: &Env| Ok(e.get("x"))), 20)
        };
        let between = if self.int(5) == 0 { "    s ^= 5;\n" } else { "" };
        let index = self.rnd.next_boolean(); // the index itself as the counter: x from y to y + 20
        let t = ty.c();
        if index {
            let e1 = self.read("words[x]", Rc::new(|e: &Env| Ok(e.get("x"))), 300);
            let c = format!("for ({t} y = {}; y < {}; y += {}) {{\n    for ({t} x = y; x < y + {to}; x += {step}) {{\n{}    }}\n{between}}}",
                first * 20, last * 20, row_step * 20, indent(&e1.c, 8));
            return Stmt { c, run: Rc::new(move |e: &mut Env| rows(e, ty, first * 20, last * 20, row_step * 20, 0, to, step, true, &e1)) };
        }
        let c = format!("for ({t} y = {first}; y < {last}; y += {row_step}) {{\n    for ({t} x = {from}; x < {to}; x += {step}) {{\n{}    }}\n{between}}}",
            indent(&element.c, 8));
        Stmt { c, run: Rc::new(move |e: &mut Env| rows(e, ty, first, last, row_step, from, to, step, false, &element)) }
    }

    /// The loop inside: over something of its own, from the outer counter, or over the outer counter's row.
    fn inner(&mut self, o: &Counter, outer: &[Counter]) -> Stmt {
        let ty = if self.rnd.next_boolean() || o.ty == T::Pointer { T::U8 } else { o.ty };
        let mut start = self.constant();
        let mut bound = self.constant();
        if o.ty != T::Pointer && self.int(3) != 0 {
            let k = i64::from(1 + self.int(20));
            start = variable(&o.name, &o.name);
            let name = o.name.clone();
            bound = Expr { c: format!("({} + {k})", o.name), v: Rc::new(move |e: &Env| Ok(e.get(&name) + k)) };
        } else if self.int(3) == 0 {
            start = self.n.clone();
        }
        let mut around = outer.to_vec();
        around.push(o.clone());
        self.lp(ty, start, bound, false, &around)
    }

    fn step(&mut self, i: &Counter, c: i32) -> Stmt {
        let name = &i.name;
        let text = if c.abs() == 1 && self.int(4) != 0 {
            format!("{name}{}", if c > 0 { "++;" } else { "--;" })
        } else if i.ty == T::Pointer || self.rnd.next_boolean() {
            format!("{name}{}{};", if c > 0 { " += " } else { " -= " }, c.abs())
        } else {
            format!("{name} = ({})({name}{}{});", i.ty.c(), if c > 0 { " + " } else { " - " }, c.abs())
        };
        let (name, ty) = (i.name.clone(), i.ty);
        Stmt { c: text, run: Rc::new(move |e: &mut Env| {
            let v = ty.wrap(e.get(&name) + i64::from(c))?;
            e.values.insert(name.clone(), v);
            Ok(true)
        }) }
    }

    /// The loop stays while this holds: mostly a comparison that fits the direction of c, else any.
    fn test(&mut self, i: &Counter, bound: &Expr, c: i32) -> Cond {
        let fitting = if c > 0 { ["!=", "<", "<="] } else { ["!=", ">", ">="] };
        let op: &'static str = if self.int(12) == 0 {
            ["!=", "<", "<=", ">", ">=", "=="][self.int(6) as usize]
        } else {
            fitting[self.int(3) as usize]
        };
        let x = variable(&i.name, &i.name);
        let y = if i.ty == T::Pointer {
            let b = bound.v.clone();
            Expr { c: format!("words + {}", bound.c), v: Rc::new(move |e: &Env| T::Pointer.wrap(b(e)?)) }
        } else {
            bound.clone()
        };
        let (xv, yv) = (x.v.clone(), y.v.clone());
        let t: Test = Rc::new(move |e: &Env| {
            let a = xv(e)?;
            let b = yv(e)?;
            Ok(match op {
                "!=" => a != b,
                "<" => a < b,
                "<=" => a <= b,
                ">" => a > b,
                ">=" => a >= b,
                _ => a == b,
            })
        });
        if self.int(5) != 0 {
            return Cond { c: format!("{} {op} {}", x.c, y.c), t };
        }
        let swapped = if op.starts_with('<') { op.replace('<', ">") } else { op.replace('>', "<") };
        Cond { c: format!("{} {swapped} {}", y.c, x.c), t }
    }

    fn parity(&self, inside: &[Counter]) -> Cond {
        let i = inside.last().unwrap();
        if i.ty == T::Pointer {
            return Cond { c: format!("({} & 1) != 0", self.n.c), t: Rc::new(|e: &Env| Ok(e.get("n") & 1 != 0)) };
        }
        let name = i.name.clone();
        Cond { c: format!("({} & 1) != 0", i.name), t: Rc::new(move |e: &Env| Ok(e.get(&name) & 1 != 0)) }
    }

    /// Reads (now and then changes) an element whose index is made from the innermost counter.
    fn access(&mut self, inside: &[Counter]) -> Stmt {
        let i = inside.last().unwrap().clone();
        let k = if self.int(3) != 0 { 0 } else { i64::from(self.int(9) - 4) };
        let plus = if k == 0 { String::new() } else if k > 0 { format!(" + {k}") } else { format!(" - {}", -k) };
        let name = i.name.clone();
        if i.ty == T::Pointer {
            return self.read(&format!("{name}[{k}]"), Rc::new(move |e: &Env| Ok(e.get(&name) + k)), 300);
        }
        let o = inside[0].clone();
        if inside.len() > 1 && o.ty != T::Pointer && self.int(3) == 0 {
            // an element of the outer counter's row
            let (on, inn) = (o.name.clone(), name.clone());
            return self.read(&format!("rows[{}][{}]", o.name, i.name),
                Rc::new(move |e: &Env| Ok(if e.get(&on) < 0 || e.get(&on) >= 12 { -1 } else { e.get(&inn) })), 20);
        }
        let index = match self.int(8) {
            0 | 1 => Expr { c: format!("(uint8_t)({name}{plus})"), v: Rc::new(move |e: &Env| Ok((e.get(&name) + k) & 0xFF)) },
            2 => {
                let f = i64::from(2 + self.int(6));
                Expr { c: format!("{name} * {f}{plus}"), v: Rc::new(move |e: &Env| Ok(e.get(&name) * f + k)) }
            }
            _ => Expr { c: format!("{name}{plus}"), v: Rc::new(move |e: &Env| Ok(e.get(&name) + k)) },
        };
        let (access, length) = match self.int(5) {
            0 => ("bytes[%s]", 300),
            1 | 2 => ("words[%s]", 300),
            _ => ("bigs[%s].v", self.big_length),
        };
        let element = access.replace("%s", &index.c);
        if !access.starts_with("bigs") && self.int(8) == 0 {
            let r = self.read(&element, index.v, length);
            return Stmt { c: format!("{element} ^= 1;\n{}", r.c), run: r.run };
        }
        self.read(&element, index.v, length)
    }

    fn read(&mut self, element: &str, index: Value, length: i32) -> Stmt {
        let c = if self.int(3) == 0 { format!("s = (uint16_t)(s * 3u + {element});") } else { format!("s += {element};") };
        Stmt { c, run: Rc::new(move |e: &mut Env| {
            let x = index(e)?;
            if x < 0 || x >= i64::from(length) { Err(Undefined) } else { Ok(true) }
        }) }
    }

    fn constant(&mut self) -> Expr {
        let k = CONSTANTS[self.int(CONSTANTS.len() as i32) as usize];
        Expr { c: k.to_string(), v: Rc::new(move |_: &Env| Ok(k)) }
    }
}

#[allow(clippy::too_many_arguments)]
fn rows(e: &mut Env, ty: T, first: i64, last: i64, row_step: i64, from: i64, to: i64, step: i64, from_y: bool, body: &Stmt) -> Result<bool, Undefined> {
    let mut y = first;
    while y < last {
        e.round()?;
        e.values.insert("y".to_string(), y);
        let mut x = if from_y { y } else { from };
        while x < if from_y { y + to } else { to } {
            e.round()?;
            e.values.insert("x".to_string(), x);
            (body.run)(e)?;
            x = ty.wrap(x + step)?;
        }
        y = ty.wrap(y + row_step)?;
    }
    Ok(true)
}

fn call(k: i32, l: &Loop, j: &str, n: &str, m: &str) -> String {
    let result = format!("r{k}[{j}] = f{k}");
    if l.globals { format!("n{k} = {n};\nm{k} = {m};\n{result}();") } else { format!("{result}({n}, {m});") }
}

fn variable(c: &str, name: &str) -> Expr {
    let name = name.to_string();
    Expr { c: c.to_string(), v: Rc::new(move |e: &Env| Ok(e.get(&name))) }
}

fn when(c: Cond, s: Stmt) -> Stmt {
    Stmt { c: format!("if ({}) {{\n{}}}", c.c, indent(&s.c, 4)), run: Rc::new(move |e: &mut Env| Ok(!(c.t)(e)? || (s.run)(e)?)) }
}

fn leave(stay: Cond) -> Stmt {
    Stmt { c: format!("if (!({})) {{\n    break;\n}}", stay.c), run: Rc::new(move |e: &mut Env| (stay.t)(e)) }
}

fn text(body: &[Stmt]) -> String {
    body.iter().map(|b| b.c.as_str()).collect::<Vec<_>>().join("\n")
}

/// Java's `String.indent(n)`: every line `n` spaces further in, and each ended by a line feed.
fn indent(s: &str, n: usize) -> String {
    s.lines().map(|l| format!("{}{l}\n", " ".repeat(n))).collect()
}
