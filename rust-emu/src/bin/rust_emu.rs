//! `rust-emu` CLI: run a ROM in the Rust port and dump the final CPU state.
//!
//! Vertical slice 1: a minimal subcommand set. Grows alongside the emulator
//! (SingleStepTests runner, Java diff harness).

use std::env;
use std::fs;
use std::process::ExitCode;

use rust_emu::bus::TestBus;
use rust_emu::cpu::Cpu65816;

fn usage() -> ExitCode {
    eprintln!(
        "usage:\n  \
         rust-emu run <rom.sfc> [--cycles N]   # run a ROM against a flat-RAM bus\n  \
         rust-emu version"
    );
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let Some(cmd) = args.first() else {
        return usage();
    };
    match cmd.as_str() {
        "version" => {
            println!("rust-emu {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        "run" => {
            let Some(path) = args.get(1) else {
                return usage();
            };
            let mut budget: u64 = 10_000_000;
            if let Some(idx) = args.iter().position(|a| a == "--cycles") {
                match args.get(idx + 1).and_then(|s| s.parse::<u64>().ok()) {
                    Some(n) => budget = n,
                    None => return usage(),
                }
            }
            match run_rom(path, budget) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("rust-emu: {e}");
                    ExitCode::from(1)
                }
            }
        }
        _ => usage(),
    }
}

fn run_rom(path: &str, cycle_budget: u64) -> Result<(), String> {
    let rom = fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    let mut bus = TestBus::new();
    // Map the ROM into bank $80 (LoROM, FastROM region), mirroring the lower
    // half as a dampf-generated ROM expects. Enough to boot the simple ROMs
    // the first-slice CPU can execute.
    bus.load(0x80_8000, &rom);
    bus.load(0x00_8000, &rom);
    // Reset vector at $00:FFFC.
    bus.load(0x00_FFFC, &[0x00, 0x80]);
    let mut cpu = Cpu65816::new();
    cpu.reset(&mut bus);
    let steps = cpu.run(&mut bus, cycle_budget);
    println!(
        "steps={steps} cycles={} master={} stopped={}",
        cpu.cycles, cpu.master, cpu.stopped
    );
    println!(
        "a={:04X} x={:04X} y={:04X} s={:04X} d={:04X} dbr={:02X} pbr={:02X} pc={:04X} p={:02X} e={}",
        cpu.a, cpu.x, cpu.y, cpu.s, cpu.d, cpu.dbr, cpu.pbr, cpu.pc, cpu.p(), cpu.e as u8
    );
    Ok(())
}
