//! A test program on the SNES: built by `dampfr build` with the kit's headers, run in dampfr-emu until the runtime
//! writes $21FB, and the globals read from WRAM at the addresses of the label file dampfr writes beside the ROM.
//! Port of `dampf.exec.EmulatorRunner`'s run.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use dampfr_emu::{Snes, Stop};

use super::observed::Observed;
use super::pc::Values;

/// Master cycles of a frame (NTSC).
pub const FRAME: i64 = 357_366;
/// Short test programs: at most about 600 frames.
pub const LIMIT: i64 = 600 * FRAME;

/// A program as `dampfr build` wrote it: the ROM, and the address of every label.
pub struct Built {
    pub rom: PathBuf,
    pub labels: HashMap<String, u32>,
}

/// `source` built with entry `test_main` into `work`, as `<name>.sfc` with its `.lbl`, `.dbg` and timing report.
pub fn build(source: &Path, work: &Path) -> Result<Built, String> {
    let name = source.file_stem().unwrap().to_string_lossy();
    let rom = work.join(format!("{name}.sfc"));
    let out = Command::new(env!("CARGO_BIN_EXE_dampfr"))
        .args(["build", "-o", &rom.display().to_string(), "-I", &super::kit_include().display().to_string(),
            "--entry", "test_main", &source.display().to_string()])
        .output().map_err(|e| format!("dampfr: {e}"))?;
    if !out.status.success() {
        return Err(format!("dampfr build {}: {}{}", source.display(), String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)));
    }
    let lbl = rom.with_extension("lbl");
    let text = std::fs::read_to_string(&lbl).map_err(|e| format!("{}: {e}", lbl.display()))?;
    Ok(Built { rom, labels: labels(&text) })
}

/// The labels of a label file (`al 7E2000 .name`), by name.
pub fn labels(text: &str) -> HashMap<String, u32> {
    text.lines().filter_map(|line| {
        let mut parts = line.split_whitespace();
        match (parts.next(), parts.next(), parts.next(), parts.next()) {
            (Some("al"), Some(address), Some(name), None) =>
                Some((name.strip_prefix('.')?.to_string(), u32::from_str_radix(address, 16).ok()?)),
            _ => None,
        }
    }).collect()
}

/// The ROM run to its end; the globals' values as their types hold them, and the master cycles it took. A
/// global the ROM leaves out, since no code that runs touches it, has its initial value.
pub fn run(built: &Built, globals: &[Observed]) -> Result<(Values, i64), String> {
    run_for(built, globals, LIMIT)
}

/// [`run`] with another limit, in master cycles.
pub fn run_for(built: &Built, globals: &[Observed], limit: i64) -> Result<(Values, i64), String> {
    let rom = std::fs::read(&built.rom).map_err(|e| format!("{}: {e}", built.rom.display()))?;
    let mut snes = Snes::new(rom);
    if snes.run(limit) == Stop::Limit {
        return Err(format!("the program did not end within {limit} master cycles"));
    }
    Ok((values(built, globals, &snes.bus.wram), snes.bus.master))
}

/// The globals' values in the WRAM a run left, as their types hold them. A global the ROM leaves out, since no code
/// that runs touches it, has its initial value.
pub fn values(built: &Built, globals: &[Observed], wram: &[u8]) -> Values {
    globals.iter().map(|g| {
        let value = match built.labels.get(&dampfr_mir::lower::mir_label(&g.label)) {
            None => g.initial,
            Some(&base) => {
                let at = wram_index(base) + g.offset as usize;
                let bytes = usize::from(g.ty.bits / 8);
                let raw = wram[at..at + bytes].iter().rev().fold(0i64, |v, b| v << 8 | i64::from(*b));
                g.ty.wrap(raw)
            }
        };
        (g.path.clone(), value)
    }).collect()
}

/// Where a variable's address is in WRAM: bank $7F from $10000, the first bank ($7E, or its 8 KB in bank $00) from 0.
fn wram_index(address: u32) -> usize {
    match address >> 16 {
        0x7E | 0x7F => (address - 0x7E_0000) as usize,
        _ => (address & 0xFFFF) as usize,
    }
}
