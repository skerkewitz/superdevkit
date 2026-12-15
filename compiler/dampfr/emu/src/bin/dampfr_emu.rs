//! `dampfr-emu` CLI: runs ROMs and prints the state each one ends in, for `dampfrEmuDiff`, which compares
//! it with the state `java-side/EmuState.java` gives.

use std::env;
use std::fs;
use std::process::ExitCode;

use dampfr_emu::snes::{Snes, Stop};

/// Master cycles until a ROM counts as one that does not end.
const LIMIT: i64 = 2_000_000_000;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.split_first() {
        Some((command, [])) if command == "version" => println!("dampfr-emu {}", env!("CARGO_PKG_VERSION")),
        Some((command, roms)) if command == "state" && !roms.is_empty() => {
            for path in roms {
                match fs::read(path) {
                    Ok(rom) => println!("{path}: {}", state(rom)),
                    Err(e) => {
                        eprintln!("dampfr-emu: {path}: {e}");
                        return ExitCode::from(1);
                    }
                }
            }
        }
        _ => {
            eprintln!("usage:\n  dampfr-emu state <rom.sfc>...   # the state each ROM ends in\n  dampfr-emu version");
            return ExitCode::from(2);
        }
    }
    ExitCode::SUCCESS
}

/// Runs a ROM until it writes $21FB: the clocks, the registers and the FNV-1a of its RAM and of the audio
/// RAM.
fn state(rom: Vec<u8>) -> String {
    let mut snes = Snes::new(rom);
    let end = match snes.run(LIMIT) {
        Stop::Done => "done",
        Stop::Limit => "limit",
    };
    let (cpu, bus) = (&snes.cpu, &snes.bus);
    let fnv = |bytes: &[u8]| bytes.iter().fold(0xCBF2_9CE4_8422_2325u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x100_0000_01B3));
    let (ram, aram) = (fnv(&bus.wram), fnv(bus.apu.aram()));
    format!("{end} clock={} cycles={} master={} accesses={} interrupts={} a={:x} x={:x} y={:x} s={:x} d={:x} dbr={:x} \
        pc={:x} p={:x} ram={ram:x} aram={aram:x}", bus.master, cpu.cycles, cpu.master, cpu.accesses, cpu.interrupts, cpu.a, cpu.x, cpu.y,
        cpu.s, cpu.d, cpu.dbr, u32::from(cpu.pbr) << 16 | u32::from(cpu.pc), cpu.p())
}
