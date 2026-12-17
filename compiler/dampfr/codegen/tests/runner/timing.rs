//! The static timing against the emulator: every call of every function and runtime routine with bounds lies
//! within them, a function with a budget (DAMPF_BUDGET) stays within it, and `test_main` as a whole lies within its
//! bounds. In master cycles, from a function's first instruction to the instruction after the JSL that called it,
//! without the interrupts that came meanwhile. Port of `dampf.exec.Timing` and of `EmulatorRunner`'s
//! measurements, on dampfr-emu's hook before every instruction ([`Snes::run_with`]).

use std::collections::HashMap;

use dampfr_emu::{Snes, Stop};
use dampfr_frontend::ast::Program;

use super::snes::{Built, LIMIT};

/// Best and worst case of each function in the timing report dampfr writes beside the ROM, by label; -1 for
/// "never" (best) and "unbounded" (worst).
pub fn bounds(report: &str) -> HashMap<String, (i64, i64)> {
    report.lines().filter(|l| !l.starts_with('#')).filter_map(|line| {
        let mut parts = line.split_whitespace();
        let number = |s: &str, word: &str| if s == word { Some(-1) } else { s.parse().ok() };
        let best = number(parts.next()?, "never")?;
        let worst = number(parts.next()?, "unbounded")?;
        Some((parts.next()?.to_string(), (best, worst)))
    }).collect()
}

/// Each function's DAMPF_BUDGET in master cycles, by its label.
pub fn budgets(program: &Program) -> HashMap<String, i64> {
    program.functions.iter().filter_map(|f| Some((dampfr_mir::lower::mir_label(&f.label), f.budget?))).collect()
}

/// A call being measured: since `start`, until control is at `return_to` again at no deeper interrupt level.
struct Call {
    function: String,
    start: u64,
    return_to: u32,
    depth: usize,
    above: u64,
}

/// What a run measured: the calls, the first ten that broke their bounds or budget, and `test_main`'s own cycles.
pub struct Measured {
    pub calls: u64,
    pub wrong: Vec<String>,
    pub test_main: Option<u64>,
}

/// Runs the ROM and measures every call of a function with bounds, and `test_main` from its first instruction to
/// `dampf_done`. An interrupt whose entry stub has bounds (`dampf_irq`, `dampf_nmi`) is measured from its first
/// cycle to the end of its RTI, without an interrupt that came during it.
pub fn measure(built: &Built, bounds: &HashMap<String, (i64, i64)>, budgets: &HashMap<String, i64>) -> Result<Measured, String> {
    let image = std::fs::read(&built.rom).map_err(|e| format!("{}: {e}", built.rom.display()))?;
    let starts: HashMap<u32, &str> = built.labels.iter()
        .filter(|(name, _)| bounds.contains_key(*name)).map(|(name, &address)| (address, name.as_str())).collect();
    let label = |name: &str| built.labels.get(name).copied().ok_or(format!("no label {name}"));
    let (main_start, main_end) = (label("_test_main")?, label("dampf_done")?);
    let mut snes = Snes::new(image.clone());
    let mut stack: Vec<Call> = Vec::new();
    let mut previous: Option<u32> = None;
    let (mut calls, mut interrupts) = (0, 0);
    let mut wrong = Vec::new();
    let mut main: (Option<u64>, Option<u64>) = (None, None);
    let stop = snes.run_with(LIMIT, |cpu, _| {
        let address = u32::from(cpu.pbr) << 16 | u32::from(cpu.pc);
        let cycles = cpu.master;
        while stack.last().is_some_and(|c| c.return_to == address && c.depth >= cpu.depth) {
            let c = stack.pop().unwrap();
            let took = (cycles - c.start - (cpu.master_above[c.depth] - c.above)) as i64;
            let (best, worst) = bounds[&c.function];
            if (took < best || worst >= 0 && took > worst) && wrong.len() < 10 {
                let worst = if worst < 0 { "unbounded".to_string() } else { worst.to_string() };
                wrong.push(format!("{} took {took} master cycles, bounds {best}..{worst}", c.function));
            }
            if let Some(&budget) = budgets.get(&c.function) && took > budget && wrong.len() < 10 {
                wrong.push(format!("{} took {took} master cycles, over its budget of {budget} (DAMPF_BUDGET)", c.function));
            }
            calls += 1;
        }
        if cpu.interrupts != interrupts {
            // an interrupt was taken right before this instruction, the first of its stub, whose label is in bank
            // $80 while the vector leads to $00
            interrupts = cpu.interrupts;
            if let Some(stub) = starts.get(&(address | 0x80_0000)) {
                stack.push(Call { function: stub.to_string(), start: cpu.interrupt_master_start,
                    return_to: cpu.interrupt_return, depth: cpu.depth, above: cpu.master_above[cpu.depth] });
            }
        } else if let Some(f) = starts.get(&address)
            && previous.is_some_and(|p| byte_at(&image, p) == Some(0x22)) { // after a JSL
            stack.push(Call { function: f.to_string(), start: cycles, return_to: previous.unwrap() + 4,
                depth: cpu.depth, above: cpu.master_above[cpu.depth] });
        }
        // test_main's own master cycles, without interrupts
        let own = cpu.master - cpu.master_above[0];
        if address == main_start && main.0.is_none() {
            main.0 = Some(own);
        } else if address == main_end && main.0.is_some() && main.1.is_none() {
            main.1 = Some(own);
        }
        previous = Some(address);
    });
    if stop == Stop::Limit {
        return Err(format!("the program did not end within {LIMIT} master cycles"));
    }
    let test_main = main.0.zip(main.1).map(|(from, to)| to - from);
    Ok(Measured { calls, wrong, test_main })
}

/// The check of `dampf.exec.Timing`: `test_main` within its bounds, and every call within its bounds and budget.
pub fn check(built: &Built, program: &Program) -> Result<(), String> {
    let report = built.rom.with_extension("timing.txt");
    let bounds = bounds(&std::fs::read_to_string(&report).map_err(|e| format!("{}: {e}", report.display()))?);
    let measured = measure(built, &bounds, &budgets(program))?;
    let took = measured.test_main.ok_or("test_main did not run to its end")? as i64;
    let (best, worst) = *bounds.get("_test_main").ok_or("no bounds for _test_main")?;
    if took < best {
        return Err(format!("test_main took {took} master cycles, the best case says {best}"));
    }
    if worst >= 0 && took > worst {
        return Err(format!("test_main took {took} master cycles, the worst case says {worst}"));
    }
    if !measured.wrong.is_empty() {
        return Err(format!("calls outside their static bounds or over their budget: {}", measured.wrong.join("; ")));
    }
    Ok(())
}

/// The byte at a CPU address in a LoROM image (banks $80 and up, $8000-$FFFF).
fn byte_at(rom: &[u8], address: u32) -> Option<u8> {
    if address & 0xFFFF < 0x8000 {
        return None;
    }
    rom.get(((address >> 16 & 0x7F) * 0x8000 + (address & 0x7FFF)) as usize).copied()
}
