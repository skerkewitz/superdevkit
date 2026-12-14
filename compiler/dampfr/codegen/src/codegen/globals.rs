//! The variables and the constant data of a program as ca65 text. Port of `globals`, `data` and
//! `flush` of `dampf.backend.MirCodeGen`, and of `romSegment` / `ramSegment` of `NaiveCodeGen`.
//!
//! A constant object gets a segment of its own (`R` + its label), which the ROM builder packs
//! into a bank like a function's. A variable goes to BSS when it starts as zero, else to DATA
//! (the start-up copies its contents from ROM), and to BSS7F or DATA7F when
//! [`crate::backend::variable_banks`] put it into bank $7F. Inside a segment the variables lie in
//! the order of the module, one after the other: the 65816 needs no alignment.

use dampfr_frontend::collections::HashSet;
use std::collections::BTreeMap;
use std::fmt::Write;

use dampfr_mir::mir::{Datum, Global, Module};

use crate::snes;

/// The largest object: a ROM bank.
pub const MAX_OBJECT: i32 = 0x8000;

/// The text of a module's globals.
#[derive(Debug, Default, PartialEq)]
pub struct Globals {
    /// Every variable, in the module's order.
    pub ram: String,
    /// Every constant object, in the module's order; each is one segment.
    pub rom: Vec<String>,
}

/// `second_bank`: the variables that live in bank $7F.
pub fn emit(module: &Module, second_bank: &HashSet<String>) -> Globals {
    // the objects a 16-bit address does not reach: a pointer to one carries the bank of its label
    let far: HashSet<&str> = module.globals.iter()
        .filter(|g| g.read_only || second_bank.contains(&g.symbol))
        .map(|g| g.symbol.as_str()).collect();
    let mut out = Globals::default();
    for g in &module.globals {
        let zero = g.init.iter().all(|d| d.symbol.is_none() && d.value == 0);
        if g.read_only {
            out.rom.push(format!("\n        .segment \"R{0}\"\n{0}:\n{1}", g.symbol, data(g, &far)));
            continue;
        }
        let segment = match (zero, second_bank.contains(&g.symbol)) {
            (true, false) => "BSS",
            (true, true) => "BSS7F",
            (false, false) => "DATA",
            (false, true) => "DATA7F",
        };
        writeln!(out.ram, "\n        .segment \"{segment}\"").unwrap();
        if zero {
            let label = format!("{}:", g.symbol);
            let gap = if label.len() >= 28 { " " } else { "" };
            writeln!(out.ram, "{label:<28}{gap}.res    {}", g.size.max(1)).unwrap();
        } else {
            write!(out.ram, "{}:\n{}", g.symbol, data(g, &far)).unwrap();
        }
    }
    out
}

/// The contents of `g`: 16 bytes a line, and an address as a word and its bank on two lines.
fn data(g: &Global, far: &HashSet<&str>) -> String {
    let mut addresses: BTreeMap<i32, (&str, &Datum)> = BTreeMap::new();
    let mut bytes = vec![0u8; g.size as usize];
    for d in &g.init {
        match &d.symbol {
            Some(symbol) => {
                addresses.insert(d.offset, (symbol, d));
            }
            None => for b in 0..d.size {
                bytes[(d.offset + b) as usize] = (d.value >> (8 * b)) as u8;
            },
        }
    }
    let mut out = String::new();
    let mut line: Vec<String> = Vec::new();
    let mut o = 0;
    while o < g.size {
        if let Some((symbol, d)) = addresses.get(&o) {
            flush(&mut out, &mut line);
            let target = match d.value {
                0 => symbol.to_string(),
                offset => format!("{symbol}{offset:+}"),
            };
            if far.contains(symbol) {
                writeln!(out, "        .word   .loword({target})").unwrap();
                writeln!(out, "        .byte   ^({target}), 0").unwrap();
            } else {
                writeln!(out, "        .word   {target}").unwrap();
                writeln!(out, "        .byte   ${0:02X}, 0                  ; bank ${0:02X}: RAM", snes::VARIABLE_BANK).unwrap();
            }
            o += 4;
            continue;
        }
        line.push(format!("${:02X}", bytes[o as usize]));
        if line.len() == 16 {
            flush(&mut out, &mut line);
        }
        o += 1;
    }
    flush(&mut out, &mut line);
    out
}

fn flush(out: &mut String, line: &mut Vec<String>) {
    if !line.is_empty() {
        writeln!(out, "        .byte   {}", line.join(",")).unwrap();
        line.clear();
    }
}

#[cfg(test)]
mod tests;
