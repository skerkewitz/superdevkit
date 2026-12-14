//! The CPU against the SingleStepTests 65816 suite (https://github.com/SingleStepTests/65816, MIT
//! licence), as Java's `CpuSingleStepTest` has it: per opcode, random starting states, one
//! instruction each; compared are registers, flags, memory, CPU cycles and memory accesses. Native
//! mode only.
//!
//! The tests are the files Java's test downloads into ~/.cache/dampf/65816-tests
//! (`./gradlew test -PcpuTests`); without them there is nothing to run, and the test says so.

use std::path::PathBuf;

use dampfr_emu::bus::{Bus, TestBus};
use dampfr_emu::cpu::Cpu65816;

/// What follows `"name":` in `json`, up to the bracket that closes it.
fn object<'a>(json: &'a str, name: &str) -> &'a str {
    let start = json.find(&format!("\"{name}\":")).expect(name) + name.len() + 3;
    let text = json[start..].trim_start();
    let mut depth = 0;
    let end = text.find(|c| {
        depth += match c { '[' | '{' => 1, ']' | '}' => -1, _ => 0 };
        depth == 0
    });
    &text[..=end.expect("a closed bracket")]
}

fn number(json: &str, name: &str) -> u32 {
    let start = json.find(&format!("\"{name}\":")).expect(name) + name.len() + 3;
    let text = json[start..].trim_start();
    text[..text.find(|c: char| !c.is_ascii_digit()).unwrap()].parse().unwrap()
}

/// The lists in a list, without their brackets.
fn rows(json: &str) -> Vec<&str> {
    json[1..json.len() - 1].split('[').skip(1).map(|r| r.split(']').next().unwrap()).collect()
}

fn ram(state: &str) -> Vec<(u32, u8)> {
    rows(object(state, "ram")).iter().map(|r| {
        let (address, value) = r.split_once(',').unwrap();
        (address.trim().parse().unwrap(), value.trim().parse().unwrap())
    }).collect()
}

fn registers(cpu: &Cpu65816) -> [(&'static str, u32); 10] {
    [("pc", cpu.pc.into()), ("s", cpu.s.into()), ("p", cpu.p().into()), ("a", cpu.a.into()), ("x", cpu.x.into()),
     ("y", cpu.y.into()), ("dbr", cpu.dbr.into()), ("d", cpu.d.into()), ("pbr", cpu.pbr.into()), ("e", cpu.e.into())]
}

/// What differs after the instruction of one test.
fn differences(test: &str) -> Vec<String> {
    let (before, after) = (object(test, "initial"), object(test, "final"));
    let mut bus = TestBus::new();
    for (address, value) in ram(before) {
        bus.load(address, &[value]);
    }
    let mut cpu = Cpu65816::new();
    let start = number(before, "pc") as u16;
    cpu.e = number(before, "e") != 0;
    cpu.a = number(before, "a") as u16;
    cpu.x = number(before, "x") as u16;
    cpu.y = number(before, "y") as u16;
    cpu.s = number(before, "s") as u16;
    cpu.d = number(before, "d") as u16;
    cpu.dbr = number(before, "dbr") as u8;
    cpu.pbr = number(before, "pbr") as u8;
    cpu.pc = start;
    cpu.set_p(number(before, "p") as u8);
    cpu.step(&mut bus);
    // MVN and MVP move one byte per execution and repeat themselves; a test covers the whole move
    let op = bus.peek(u32::from(cpu.pbr) << 16 | u32::from(start));
    while (op == 0x44 || op == 0x54) && cpu.pc == start {
        cpu.step(&mut bus);
    }

    let mut out = Vec::new();
    let mut check = |what: &str, got: u64, expected: u64| if got != expected {
        out.push(format!("{what}={got:X} (expected {expected:X})"));
    };
    for (name, value) in registers(&cpu) {
        check(name, value.into(), number(after, name).into());
    }
    for (address, value) in ram(after) {
        check(&format!("ram[{address:06X}]"), bus.read(address).into(), value.into());
    }
    // cycles without an address are the CPU halted by WAI or STP, which the suite records once
    let cycles: Vec<&str> = rows(object(test, "cycles")).into_iter().filter(|c| !c.starts_with("null")).collect();
    let accesses = cycles.iter().filter(|c| {
        let flags = c.split('"').nth(1).unwrap().as_bytes();
        flags[0] == b'd' || flags[1] == b'p'
    }).count();
    check("cycles", cpu.cycles, cycles.len() as u64);
    check("accesses", cpu.accesses, accesses as u64);
    out
}

#[test]
fn native_mode_matches_the_suite() {
    let folder = PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".cache/dampf/65816-tests");
    if !folder.is_dir() {
        eprintln!("skipped: no {}", folder.display());
        return;
    }
    let mut run = 0;
    let mut failures = Vec::new();
    for op in 0..=255 {
        let Ok(text) = std::fs::read_to_string(folder.join(format!("{op:02x}.n.part.json"))) else { continue };
        let complete = text.rsplit_once('\n').map_or("", |(lines, _)| lines); // the last line is cut off
        let mut failed = Vec::new();
        for test in complete.lines().filter(|l| l.contains("\"name\"")) {
            run += 1;
            let wrong = differences(test);
            if !wrong.is_empty() {
                failed.push(format!("{}: {}", &test[..30], wrong.join(" ")));
            }
        }
        if let Some(first) = failed.first() {
            failures.push(format!("{op:02X}: {} failed, first {first}", failed.len()));
        }
    }
    println!("{run} tests run");
    assert!(failures.is_empty(), "{} opcode(s) fail:\n{}", failures.len(), failures.join("\n"));
    assert!(run > 0, "no tests in {}", folder.display());
}
