//! Runs each function written in assembly (DAMPF_ASM) against its C body, in `dampfr-emu`: "this
//! assembly computes what this C computes" is a fact hint, and a fact hint is checked
//! (docs/hints.md). Port of `dampf.emu.AsmCheck`, with its inputs in its order.
//!
//! The ROM holds the program, the assembly, and the C body under another label. It runs its start-up
//! until the program's entry; from that state each input calls the C body and then the assembly, each
//! from the same memory: the parameters, the variables the C body reads (as after start-up, all zero,
//! all ones, then random bytes; not those holding pointers), and the free part of bank $7F filled with
//! random bytes, into which pointer parameters point. A, X and Y start with the same random values.
//! After each call the result and all of RAM from $7E:2000 must be the same, and the assembly's cycles
//! must lie within the bounds of its analysis. The frames, the scratch registers and the stack are not
//! compared, nor are writes to I/O registers.
//!
//! Where Java runs the SPC700, because a function starts it, there is no check: [`Failure::NotPorted`].

mod inputs;
mod java_random;
pub mod of_program;

use std::ops::Range;

use dampfr_emu::bus::Bus;
use dampfr_emu::snes::{Snes, Stop};

use crate::snes::{DATA_BANK, SECOND_VARIABLE_BANK, VARIABLES_START};
use java_random::JavaRandom;

/// Master cycles for the start-up (it clears all of RAM) and for one call.
const BOOT: i64 = 200_000_000;
const CALL: i64 = 400_000_000;
/// The fewest free bytes in bank $7F the check needs for what pointer parameters point to.
pub const SCRATCH: usize = 0x1000;
const WRAM: usize = 0x2_0000;
const BANK_7F: usize = 0x1_0000;

/// A parameter: its size (1, 2 or 4 bytes) and the values it takes, in its type's reading.
#[derive(Clone, Debug)]
pub struct Param {
    pub name: String,
    pub size: usize,
    pub pointer: bool,
    pub lo: i64,
    pub hi: i64,
}

/// A variable in RAM: where it is in WRAM, and whether the check gives it other values.
pub struct Variable {
    pub name: String,
    pub at: Range<usize>,
    pub varied: bool,
}

/// One assembly function: the CPU addresses of its code and of its C body's, its parameters with
/// their places for each, the size of its result (0: none), and its bounds in master cycles.
pub struct Function {
    pub name: String,
    pub asm: u32,
    pub c: u32,
    pub params: Vec<Param>,
    pub asm_places: Vec<usize>,
    pub c_places: Vec<usize>,
    pub result_size: usize,
    pub best: i64,
    pub worst: i64,
}

#[derive(Debug, PartialEq)]
pub enum Failure {
    /// The assembly of the function with this index does something else than its C body, or breaks
    /// its bounds.
    Differs(usize, String),
    NotPorted(String),
}

/// Runs the check. `entry`: the CPU address of the program's entry, where the start-up ends;
/// `scratch`: where the free part of bank $7F starts, at least [`SCRATCH`] bytes before its end.
pub fn run(rom: Vec<u8>, entry: u32, functions: &[Function], variables: &[Variable], scratch: usize) -> Result<(), Failure> {
    assert!(scratch <= BANK_7F - SCRATCH, "the scratch memory must leave {SCRATCH} bytes of bank $7F");
    let mut snes = Snes::new(rom);
    snes.cpu.reset(&mut snes.bus);
    let end = snes.resume(BOOT, |cpu| address(cpu.pbr, cpu.pc) == entry);
    assert_eq!(end, Stop::Done, "the start-up of the check's ROM did not reach the program's entry");
    snes.bus.write(0x00_4200, 0); // no NMI or IRQ during the calls
    snes.cpu.i = true;
    let (start, stack) = (snes.bus.wram.clone(), snes.cpu.s);
    let mut check = Check { snes, start, stack, entry, variables, scratch };
    functions.iter().enumerate().try_for_each(|(n, f)| check.function(f, 0x5EED_0000 + n as u64)
        .map_err(|e| match e {
            Wrong::Function(message) => Failure::Differs(n, message),
            Wrong::SoundProcessor => Failure::NotPorted(format!(
                "the check of the assembly of '{}' against its C body: they start the SPC700", f.name)),
        }))
}

struct Check<'a> {
    snes: Snes,
    /// RAM and the stack pointer at the program's entry.
    start: Vec<u8>,
    stack: u16,
    /// Where each call returns to.
    entry: u32,
    variables: &'a [Variable],
    scratch: usize,
}

enum Wrong {
    Function(String),
    SoundProcessor,
}

struct Outcome {
    result: u32,
    ram: Vec<u8>,
    cycles: i64,
}

impl Check<'_> {
    fn function(&mut self, f: &Function, seed: u64) -> Result<(), Wrong> {
        let mut random = JavaRandom::new(seed);
        // pointer parameters point into the middle of the free part of bank $7F
        let pointer_base = i64::from(SECOND_VARIABLE_BANK) << 16 | ((self.scratch + BANK_7F) / 2) as i64;
        let mask = match f.result_size {
            0 => 0,
            1 => 0xFF,
            2 => 0xFFFF,
            _ => u32::MAX,
        };
        for (k, args) in inputs::arguments(&f.params, &mut random, pointer_base).iter().enumerate() {
            let memory = self.memory(k, &mut random);
            let registers = [(); 3].map(|_| random.below(0x1_0000) as u16);
            let (mut c_memory, mut asm_memory) = (memory.clone(), memory.clone());
            for (p, param) in f.params.iter().enumerate() {
                place(&mut c_memory[f.c_places[p]..], param, args[p], 0);
                // an 8-bit parameter's high byte is undefined in the convention: not 0 here
                place(&mut asm_memory[f.asm_places[p]..], param, args[p], random.below(256) as u8);
            }
            let c = self.call(&c_memory, f.c, registers, f, "its C body", args)?;
            let asm = self.call(&asm_memory, f.asm, registers, f, "the assembly", args)?;

            let differs = |c_does: String, asm_does: String| Err(Wrong::Function(format!(
                "the assembly does not compute what the C body of '{}' computes: {}, the C body {c_does}, the assembly {asm_does}",
                f.name, self.input_text(f, args, &memory, k))));
            let (c_result, asm_result) = (c.result & mask, asm.result & mask);
            if c_result != asm_result {
                return differs(format!("returns {}", number(c_result.into(), f.result_size)), number(asm_result.into(), f.result_size));
            }
            if let Some(at) = (VARIABLES_START as usize..WRAM).find(|&at| c.ram[at] != asm.ram[at]) {
                return differs(format!("leaves {} at ${:02X}", self.place_text(at), c.ram[at]), format!("at ${:02X}", asm.ram[at]));
            }
            if !(f.best..=f.worst).contains(&asm.cycles) {
                return Err(Wrong::Function(format!("the assembly of '{}' took {} CPU cycles for {}, outside the bounds dampf \
                    computed from it ({}..{}); is a bound comment ('; dampf: at most N') too low?", f.name, asm.cycles,
                    self.input_text(f, args, &memory, k), f.best, f.worst)));
            }
        }
        Ok(())
    }

    /// RAM for the input `k`: the varied variables with other values from the second input on, and
    /// the free part of bank $7F random.
    fn memory(&self, k: usize, random: &mut JavaRandom) -> Vec<u8> {
        let mut memory = self.start.clone();
        for v in self.variables.iter().filter(|v| v.varied && k > 0) {
            memory[v.at.clone()].fill_with(|| match k {
                1 => 0,
                2 => 0xFF,
                _ => random.below(256) as u8,
            });
        }
        random.fill(&mut memory[BANK_7F + self.scratch..]);
        memory
    }

    /// Calls the function at `at` with `memory` as RAM.
    fn call(&mut self, memory: &[u8], at: u32, registers: [u16; 3], f: &Function, what: &str, args: &[i64]) -> Result<Outcome, Wrong> {
        let (entry, stack) = (self.entry, self.stack);
        let Snes { cpu, bus } = &mut self.snes;
        bus.wram.copy_from_slice(memory);
        let back = (entry - 1).to_le_bytes(); // RTL adds one
        let top = usize::from(stack);
        bus.wram[top - 2..=top].copy_from_slice(&back[..3]);
        cpu.s = stack - 3;
        (cpu.e, cpu.m, cpu.xf, cpu.dec) = (false, false, false, false);
        (cpu.dbr, cpu.d) = (DATA_BANK as u8, 0);
        [cpu.a, cpu.x, cpu.y] = registers;
        (cpu.pbr, cpu.pc) = ((at >> 16) as u8, at as u16);
        let (cycles, limit) = (cpu.master, bus.master + CALL);

        let wrong = |problem: String| Err(Wrong::Function(format!("{what} of '{}' {problem} for {}", f.name, args_text(f, args))));
        match self.snes.resume(limit, |cpu| address(cpu.pbr, cpu.pc) == entry && cpu.s == stack) {
            Stop::Done => {}
            Stop::Limit => return wrong(format!("did not return within {} CPU cycles", CALL / 8)),
            Stop::SoundProcessor => return Err(Wrong::SoundProcessor),
        }
        let cpu = &self.snes.cpu;
        if cpu.m || cpu.xf || i32::from(cpu.dbr) != DATA_BANK || cpu.d != 0 {
            return wrong(format!("returned with another CPU state (16-bit A, X and Y, DBR ${DATA_BANK:02X}, D 0)"));
        }
        Ok(Outcome {
            result: u32::from(cpu.x) << 16 | u32::from(cpu.a),
            ram: self.snes.bus.wram.clone(),
            cycles: (cpu.master - cycles) as i64,
        })
    }

    // ---------------------------------------------------------------- messages

    fn input_text(&self, f: &Function, args: &[i64], memory: &[u8], k: usize) -> String {
        let mut out = if args.is_empty() { String::new() } else { format!("for {}", args_text(f, args)) };
        let state: Vec<String> = self.variables.iter().filter(|v| v.varied).map(|v| {
            let first = &memory[v.at.start..v.at.end.min(v.at.start + 8)];
            let digits: String = first.iter().rev().map(|b| format!("{b:02X}")).collect();
            format!("{} = ${digits}{}", v.name, if v.at.len() > 8 { "..." } else { "" })
        }).collect();
        if !state.is_empty() {
            out += if args.is_empty() { "for " } else { " with " };
            out += &state[..state.len().min(4)].join(", ");
            out += if state.len() > 4 { ", ..." } else { "" };
            out += if k == 0 { " (as after start-up)" } else { "" };
        }
        out
    }

    /// A place in WRAM: the variable there, with its offset, and the address.
    fn place_text(&self, at: usize) -> String {
        let address = format!("${}:{:04X}", if at >= BANK_7F { "7F" } else { "7E" }, at % BANK_7F);
        match self.variables.iter().find(|v| v.at.contains(&at)) {
            Some(v) if at == v.at.start => format!("{} ({address})", v.name),
            Some(v) => format!("{}+{} ({address})", v.name, at - v.at.start),
            None => address,
        }
    }
}

fn args_text(f: &Function, args: &[i64]) -> String {
    if args.is_empty() {
        return "no parameters".to_string();
    }
    f.params.iter().zip(args).map(|(p, value)| {
        let value = if p.pointer { format!("${value:06X}") } else { number(*value, p.size) };
        format!("{} = {value}", p.name)
    }).collect::<Vec<_>>().join(", ")
}

fn number(value: i64, size: usize) -> String {
    let bytes = size.clamp(1, 4);
    format!("{value} (${:0digits$X})", value & ((1 << (8 * bytes)) - 1), digits = 2 * bytes)
}

fn address(bank: u8, offset: u16) -> u32 {
    u32::from(bank) << 16 | u32::from(offset)
}

/// Writes a parameter's value into its place; `high`: the high byte of an 8-bit one.
fn place(memory: &mut [u8], p: &Param, value: i64, high: u8) {
    let value = value.to_le_bytes();
    if p.pointer {
        memory[..3].copy_from_slice(&value[..3]);
        memory[3] = 0;
    } else {
        memory[..p.size].copy_from_slice(&value[..p.size]);
        if p.size == 1 {
            memory[1] = high;
        }
    }
}
