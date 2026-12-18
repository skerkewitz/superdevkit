//! Random preprocessor input (`dampf.frontend.pp.RandomMacros`): macros that call macros, take macro names as
//! arguments and invoke them, refer to themselves, stringify and paste their parameters, take empty and variadic
//! arguments, invocations over several lines, `#undef` and redefinition, and `#if`/`#elif` with `defined` and
//! arithmetic. Valid C99 by construction: a pasted parameter only ever gets a name, a number or nothing, divisors in
//! `#if` are odd, and shift counts small.
//!
//! Every random number is drawn in Java's order, so a seed gives dampf's program (ADR-6HH0NE0Y).

use dampfr_frontend::java_random::JavaRandom;

/// A macro defined so far: name, parameter count (-1: object-like), variadic, pasted parameters.
#[derive(Clone)]
struct Def {
    name: String,
    params: i32,
    variadic: bool,
    pasted: Vec<bool>,
}

pub struct RandomMacros {
    rnd: JavaRandom,
    out: String,
    defs: Vec<Def>,
    next: i32,
}

const PUNCTUATORS: [&str; 12] = ["+", "x", "1", "(", ")", ",", "y", "2u", "-", "<<", "\"s\"", "'c'"];
const ARGUMENTS: [&str; 7] = ["a", "b + 1", "-3", "\"t\"", "x[2]", "'q'", "c  d"];

impl RandomMacros {
    pub fn new(seed: i64) -> RandomMacros {
        RandomMacros { rnd: JavaRandom::new(seed as u64), out: String::new(), defs: Vec::new(), next: 0 }
    }

    pub fn generate(mut self) -> String {
        let n = 4 + self.int(12);
        for _ in 0..n {
            if !self.defs.is_empty() && self.int(8) == 0 {
                let k = self.below(self.defs.len());
                let d = self.defs.remove(k);
                self.out += &format!("#undef {}\n", d.name);
            }
            self.define();
            if self.int(3) == 0 {
                self.conditional();
            }
            let mut u = self.int(3);
            while u >= 0 {
                self.use_line();
                u -= 1;
            }
        }
        self.out
    }

    /// `rnd.nextInt(n)`.
    fn int(&mut self, n: i32) -> i32 {
        self.rnd.next_int_below(n)
    }

    /// `rnd.nextInt(n)` for an index.
    fn below(&mut self, n: usize) -> usize {
        self.rnd.next_int_below(n as i32) as usize
    }

    fn def(&mut self) -> Def {
        let k = self.below(self.defs.len());
        self.defs[k].clone()
    }

    fn name(&mut self) -> String {
        let prefix = if self.rnd.next_boolean() { "M" } else { "f" };
        let n = self.next;
        self.next += 1;
        format!("{prefix}{n}")
    }

    fn define(&mut self) {
        let name = if self.int(6) == 0 && !self.defs.is_empty() { self.def().name } else { self.name() };
        self.defs.retain(|d| d.name != name);
        let kind = self.int(5);
        if kind == 0 {
            let body = self.body(&[], &mut Vec::new(), &name);
            self.out += &format!("#define {name} {body}\n");
            self.defs.push(Def { name, params: -1, variadic: false, pasted: Vec::new() });
            return;
        }
        let params = self.int(4);
        let variadic = self.int(5) == 0;
        let mut ps: Vec<String> = (0..params).map(|p| format!("p{p}")).collect();
        if variadic {
            ps.push("__VA_ARGS__".to_string());
        }
        let mut pasted = vec![false; ps.len()];
        let body = self.body(&ps, &mut pasted, &name);
        let mut list: Vec<String> = (0..params).map(|p| format!("p{p}")).collect();
        if variadic {
            list.push("...".to_string());
        }
        self.out += &format!("#define {name}({}) {body}\n", list.join(", "));
        self.defs.push(Def { name, params, variadic, pasted });
    }

    /// A replacement list: names, numbers, punctuators, other macros, parameters plain, # and ##.
    fn body(&mut self, ps: &[String], pasted: &mut [bool], me: &str) -> String {
        let mut parts = Vec::new();
        let n = 1 + self.int(7);
        for _ in 0..n {
            let c = self.int(10);
            if !ps.is_empty() && c < 3 {
                parts.push(ps[self.below(ps.len())].clone());
            } else if !ps.is_empty() && c == 3 {
                parts.push(format!("#{}", ps[self.below(ps.len())]));
            } else if c == 4 {
                // a paste of two names or numbers: a parameter that is pasted only ever gets those
                let a = self.paste_operand(ps, pasted);
                let b = self.paste_operand(ps, pasted);
                parts.push(format!("{a} ## {b}"));
            } else if c == 5 && !self.defs.is_empty() {
                let d = self.def();
                if d.params < 0 || self.int(4) == 0 {
                    parts.push(d.name);
                } else {
                    let args = self.args(&d, ps);
                    parts.push(format!("{}({args})", d.name));
                }
            } else if c == 6 {
                parts.push(me.to_string());
            } else {
                parts.push(PUNCTUATORS[self.below(PUNCTUATORS.len())].to_string());
            }
        }
        let gap = if self.rnd.next_boolean() { " " } else { "  " };
        parts.join(gap)
    }

    fn paste_operand(&mut self, ps: &[String], pasted: &mut [bool]) -> String {
        if !ps.is_empty() && self.rnd.next_boolean() {
            let p = self.below(ps.len());
            if ps[p] != "__VA_ARGS__" {
                pasted[p] = true;
                return ps[p].clone();
            }
        }
        if self.rnd.next_boolean() { format!("n{}", self.int(10)) } else { self.int(10).to_string() }
    }

    /// Arguments for d: a pasted parameter gets a name, a number or nothing; others anything balanced.
    fn args(&mut self, d: &Def, caller_params: &[String]) -> String {
        let mut list = Vec::new();
        let count = d.params + if d.variadic { self.int(3) } else { 0 };
        for a in 0..count {
            let au = a as usize;
            let pasted = au < d.pasted.len() && d.pasted[au] || d.variadic && a >= d.params && d.pasted[d.params as usize];
            let arg = if pasted { self.simple() } else { self.arg(caller_params, 2) };
            list.push(arg);
        }
        if d.params == 0 && !d.variadic {
            return if self.int(4) == 0 { " ".to_string() } else { String::new() };
        }
        let sep = if self.rnd.next_boolean() { "," } else { ", " };
        list.join(sep)
    }

    fn simple(&mut self) -> String {
        match self.int(3) {
            0 => String::new(),
            1 => format!("a{}", self.int(5)),
            _ => self.int(100).to_string(),
        }
    }

    fn arg(&mut self, caller_params: &[String], depth: i32) -> String {
        let c = self.int(8);
        if c == 0 {
            return String::new();
        }
        if c == 1 && !caller_params.is_empty() && !caller_params.iter().any(|p| p == "__VA_ARGS__") {
            return caller_params[self.below(caller_params.len())].clone();
        }
        if c == 2 && !self.defs.is_empty() {
            return self.def().name; // a macro name as an argument
        }
        if c == 3 && depth > 0 {
            let a = self.arg(caller_params, depth - 1);
            let b = self.arg(caller_params, depth - 1);
            return format!("({a}, {b})");
        }
        if c == 4 && depth > 0 && !self.defs.is_empty() {
            let d = self.def();
            if d.params < 0 {
                return d.name;
            }
            let args = self.args(&d, caller_params);
            return format!("{}({args})", d.name);
        }
        ARGUMENTS[self.below(ARGUMENTS.len())].to_string()
    }

    /// A line of text that invokes macros, sometimes over several lines (Java's `use`).
    fn use_line(&mut self) {
        let mut s = String::new();
        let n = 1 + self.int(4);
        let mut k = 0;
        while k < n && !self.defs.is_empty() {
            let d = self.def();
            s += &d.name;
            if d.params >= 0 && self.int(6) != 0 {
                s += if self.int(5) == 0 { "\n  (" } else { "(" };
                let a = self.args(&d, &[]);
                let a = if self.int(4) == 0 { a.replacen(',', ",\n    ", 1) } else { a };
                s += &a;
                s += ")";
            }
            s += if self.rnd.next_boolean() { " ; " } else { " + " };
            k += 1;
        }
        self.out += &s;
        self.out += "\n";
    }

    fn conditional(&mut self) {
        let e = self.expr(3);
        self.out += &format!("#if {e}\n");
        self.use_line();
        if self.rnd.next_boolean() {
            let e = self.expr(2);
            self.out += &format!("#elif {e}\n");
            self.define();
        }
        if self.rnd.next_boolean() {
            self.out += "#else\n";
            self.use_line();
        }
        self.out += "#endif\n";
    }

    fn expr(&mut self, depth: i32) -> String {
        if depth == 0 || self.int(3) == 0 {
            return match self.int(5) {
                0 => if self.defs.is_empty() { "1".to_string() } else { format!("defined({})", self.def().name) },
                1 => format!("UNDEF{}", self.int(3)),
                2 => {
                    let v = self.int(300);
                    format!("{v}{}", if self.rnd.next_boolean() { "u" } else { "" })
                }
                3 => format!("-{}", self.int(10)),
                _ => format!("0x{:x}", self.int(4096)),
            };
        }
        let a = self.expr(depth - 1);
        let b = self.expr(depth - 1);
        match self.int(12) {
            0 => format!("({a} + {b})"),
            1 => format!("({a} - {b})"),
            2 => format!("({a} * {b})"),
            3 => format!("({a} / (({b}) | 1))"),
            4 => format!("({a} % (({b}) | 1))"),
            5 => format!("({a} << ({}))", self.int(8)),
            6 => format!("({a} >> ({}))", self.int(8)),
            7 => format!("({a} < {b})"),
            8 => format!("({a} == {b})"),
            9 => format!("({a} && {b})"),
            10 => format!("(!{a} || {b})"),
            _ => {
                let z = self.expr(depth - 1);
                format!("({a} ? {b} : {z})")
            }
        }
    }
}
