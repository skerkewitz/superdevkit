//! The SPC700 against the SingleStepTests SPC700 suite (https://github.com/SingleStepTests/spc700, MIT
//! licence), as Java's `Spc700SingleStepTest` has it: per opcode, random starting states, one
//! instruction each; compared are registers, flags and memory after it, and every bus cycle in order: a
//! read or a write and its address, or an idle cycle. Dummy reads are in that, which the timers need (a
//! read of a counter clears it).
//!
//! The tests are the files Java's test downloads into ~/.cache/dampf/spc700-tests (`./gradlew test
//! -PcpuTests`: the first ~200 KB of each opcode's file); without them there is nothing to run, and the
//! test says so.

use std::collections::HashMap;
use std::path::PathBuf;

use dampfr_emu::spc700::{Spc700, SpcBus};

/// 64 KB of RAM; the cycles as "r addr", "w addr" or "i".
#[derive(Default)]
struct TestBus {
    ram: HashMap<u16, u8>,
    cycles: Vec<String>,
}

impl SpcBus for TestBus {
    fn read(&mut self, address: u16) -> u8 {
        self.cycles.push(format!("r {address}"));
        self.ram.get(&address).copied().unwrap_or(0)
    }

    fn write(&mut self, address: u16, value: u8) {
        self.cycles.push(format!("w {address}"));
        self.ram.insert(address, value);
    }

    fn idle(&mut self) {
        self.cycles.push("i".to_string());
    }
}

/// What follows `"name":` in `json`, up to the bracket that closes it.
fn object<'a>(json: &'a str, name: &str) -> &'a str {
    let start = json.find(&format!("\"{name}\":")).expect(name) + name.len() + 3;
    let text = &json[start..];
    let mut depth = 0;
    let end = text.find(|c| {
        depth += match c { '[' | '{' => 1, ']' | '}' => -1, _ => 0 };
        depth == 0
    });
    &text[..=end.expect("a closed bracket")]
}

fn number(json: &str, name: &str) -> u16 {
    let start = json.find(&format!("\"{name}\":")).expect(name) + name.len() + 3;
    let text = &json[start..];
    text[..text.find(|c: char| !c.is_ascii_digit()).unwrap()].parse().unwrap()
}

/// The lists in a list, without their brackets.
fn rows(json: &str) -> Vec<&str> {
    json[1..json.len() - 1].split('[').skip(1).map(|r| r.split(']').next().unwrap()).collect()
}

fn ram(state: &str) -> Vec<(u16, u8)> {
    rows(object(state, "ram")).iter().map(|r| {
        let (address, value) = r.split_once(',').unwrap();
        (address.parse().unwrap(), value.parse().unwrap())
    }).collect()
}

/// What differs after the instruction of one test.
fn differences(test: &str) -> Vec<String> {
    let (before, after) = (object(test, "initial"), object(test, "final"));
    let mut bus = TestBus { ram: ram(before).into_iter().collect(), cycles: Vec::new() };
    let mut cpu = Spc700::new();
    cpu.a = number(before, "a") as u8;
    cpu.x = number(before, "x") as u8;
    cpu.y = number(before, "y") as u8;
    cpu.sp = number(before, "sp") as u8;
    cpu.pc = number(before, "pc");
    cpu.set_psw(number(before, "psw") as u8);
    cpu.step(&mut bus);

    let mut out = Vec::new();
    let mut check = |what: &str, got: i64, expected: i64| if got != expected {
        out.push(format!("{what}={got:X} (expected {expected:X})"));
    };
    check("pc", cpu.pc.into(), number(after, "pc").into());
    check("a", cpu.a.into(), number(after, "a").into());
    check("x", cpu.x.into(), number(after, "x").into());
    check("y", cpu.y.into(), number(after, "y").into());
    check("sp", cpu.sp.into(), number(after, "sp").into());
    check("psw", cpu.psw().into(), number(after, "psw").into());
    for (address, value) in ram(after) {
        check(&format!("ram[{address:04X}]"), bus.ram.get(&address).copied().unwrap_or(0).into(), value.into());
    }
    let expected: Vec<String> = rows(object(test, "cycles")).iter().map(|c| {
        let (address, kind) = (c.split(',').next().unwrap(), c.rsplit(',').next().unwrap());
        if kind == "\"wait\"" { "i".to_string() } else { format!("{} {address}", &kind[1..2]) }
    }).collect();
    check("cycle count", cpu.cycles, expected.len() as i64);
    if expected != bus.cycles {
        out.push(format!("cycles={:?} (expected {expected:?})", bus.cycles));
    }
    out
}

/// The complete test objects of the cached start of an opcode's file: one JSON array on one line,
/// whose last object the range cut off.
fn tests(raw: &str) -> Vec<&str> {
    let (mut objects, mut depth, mut start, mut in_string) = (Vec::new(), 0, 0, false);
    for (i, ch) in raw.char_indices() {
        if in_string {
            in_string = ch != '"';
            continue;
        }
        match ch {
            '"' => in_string = true,
            '{' => {
                if depth == 0 {
                    start = i;
                }
                depth += 1;
            }
            '}' => {
                depth -= 1;
                if depth == 0 {
                    objects.push(&raw[start..=i]);
                }
            }
            _ => {}
        }
    }
    objects
}

#[test]
fn every_opcode_matches_the_suite() {
    let folder = PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".cache/dampf/spc700-tests");
    if !folder.is_dir() {
        eprintln!("skipped: no {}", folder.display());
        return;
    }
    let mut run = 0;
    let mut failures = Vec::new();
    for op in 0..=255 {
        let Ok(raw) = std::fs::read_to_string(folder.join(format!("{op:02x}.part.json"))) else { continue };
        let mut failed = Vec::new();
        for test in tests(&raw) {
            run += 1;
            let wrong = differences(test);
            if !wrong.is_empty() {
                failed.push(format!("{}: {}", &test[9..16], wrong.join(" ")));
            }
        }
        if let Some(first) = failed.first() {
            failures.push(format!("{op:02X}: {} failed, first {first}", failed.len()));
        }
    }
    println!("SPC700 tests run: {run}, opcodes failing: {}", failures.len());
    assert!(failures.is_empty(), "{} opcode(s) fail:\n{}", failures.len(), failures.join("\n"));
}
