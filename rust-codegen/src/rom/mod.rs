//! Rust port of `dampf.snes.RomBuilder.buildNative` (~420 Java LOC). Assembles the compiled
//! modules together with dampf's own runtime (bundled below via `include_str!`) and links the
//! result into a LoROM `.sfc`. Only the native-assembler path is ported (no ca65/ld65).

use crate::asm::assembler::assemble;
use crate::asm::linker::{self, Image};
use crate::asm::obj::ObjectFile;
use std::collections::HashMap;

/// The dampf SNES runtime source, bundled into the binary so the Rust pipeline needs no
/// resource lookup at runtime.
pub const RUNTIME_SOURCE: &str = include_str!("../../../compiler/src/main/resources/dampf/snes/runtime.s");

const BANK: usize = 0x8000;
const MAX_BANKS: usize = 0x80;
const HEADER_AND_VECTORS: usize = 0x40;
const FIXED: &[&str] = &["STARTUP", "DAMPF_CODE", "DATA", "DATA7F"];

/// Compiles `modules` (one or more ca65 source strings produced by the code generator) into a
/// LoROM `.sfc`. Returns the ROM bytes.
///
/// `interrupts` are the interrupts the program has a handler in C for (empty for slice-2's
/// tiny test: no DAMPF_NMI / DAMPF_IRQ).
pub fn build_native(modules: &[String], fast_rom: bool, interrupts: &[Interrupt]) -> Result<Vec<u8>, String> {
    build_image(modules, "module", fast_rom, interrupts).map(|image| image.rom)
}

/// The name of the assembly file of module `i` of `count`, without `.s`, as dampf gives it.
pub fn module_name(base: &str, i: usize, count: usize) -> String {
    if count == 1 { base.to_string() } else { format!("{base}_{}", i + 1) }
}

/// The same as [`build_native`], with everything the linker knows: the first of the image's objects
/// is the runtime, the others are the modules, named after `base`.
pub fn build_image(modules: &[String], base: &str, fast_rom: bool, interrupts: &[Interrupt]) -> Result<Image, String> {
    let defines = runtime_defines(fast_rom, interrupts, modules);
    let mut objects: Vec<ObjectFile> = Vec::new();
    objects.push(assemble("dampf_runtime.s", RUNTIME_SOURCE, &defines)?);
    let mut banked: Vec<String> = Vec::new();
    for (i, src) in modules.iter().enumerate() {
        objects.push(assemble(&format!("{}.s", module_name(base, i, modules.len())), src, &[])?);
        for seg in banked_segments(src) {
            if !banked.contains(&seg) { banked.push(seg); }
        }
    }
    let mut sizes = linker::sizes(&objects);
    sizes.entry("DATA".to_string()).or_insert(0);
    let banks = pack(&banked, &sizes)?;
    let mut image: Image = linker::link(objects, &banks)?;
    fix_header(&mut image.rom);
    Ok(image)
}

/// A hardware interrupt the compiler emits a C handler for. Empty list in slice-2 for the
/// tiny test.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Interrupt {
    Nmi,
    Irq,
}

fn runtime_defines(fast_rom: bool, interrupts: &[Interrupt], modules: &[String]) -> [(&'static str, i64); 5] {
    let has = |segment| i64::from(any_has_segment(modules, segment));
    let handles = |i| i64::from(interrupts.contains(&i));
    [
        ("DAMPF_FASTROM", i64::from(fast_rom)),
        ("DAMPF_BSS7F", has("BSS7F")),
        ("DAMPF_DATA7F", has("DATA7F")),
        ("DAMPF_NMI", handles(Interrupt::Nmi)),
        ("DAMPF_IRQ", handles(Interrupt::Irq)),
    ]
}

fn any_has_segment(modules: &[String], segment: &str) -> bool {
    let pat = format!(".segment \"{segment}\"");
    modules.iter().any(|m| {
        m.lines().any(|line| line.trim_start().starts_with(&pat))
    })
}

/// Collect the `C_*` / `R_*` segment names a module introduces, in first-seen order.
fn banked_segments(asm: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in asm.lines() {
        let t = line.trim_start();
        if let Some(rest) = t.strip_prefix(".segment") {
            let r = rest.trim_start();
            if let Some(end_quote) = r.strip_prefix('"').and_then(|s| s.find('"').map(|i| &s[..i])) {
                let name = end_quote;
                if (name.starts_with("C_") || name.starts_with("R_"))
                    && name[2..].bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                    && !out.contains(&name.to_string())
                {
                    out.push(name.to_string());
                }
            }
        }
    }
    out
}

/// Pack the banked segments into ROM banks, largest first, first-fit. Bank 0 here is $80 and
/// starts with the fixed segments (STARTUP, DAMPF_CODE, DATA, DATA7F) and reserved space for
/// HEADER+VECTORS; the rest of its space takes banked segments too.
fn pack(segments: &[String], sizes: &HashMap<String, usize>) -> Result<Vec<Vec<String>>, String> {
    let mut fixed = HEADER_AND_VECTORS;
    for f in FIXED { fixed += sizes.get(*f).copied().unwrap_or(0); }
    if fixed > BANK {
        return Err(format!("the runtime and the initial values of variables ({fixed} bytes) do not fit into bank $80"));
    }
    let mut banks: Vec<Vec<String>> = vec![vec![]];
    let mut free: Vec<usize> = vec![BANK - fixed];
    let mut order: Vec<String> = segments.to_vec();
    order.sort_by(|a, b| {
        let sa = sizes.get(a).copied().unwrap_or(0);
        let sb = sizes.get(b).copied().unwrap_or(0);
        sb.cmp(&sa).then_with(|| a.cmp(b))
    });
    for s in order {
        let size = sizes.get(&s).copied().unwrap_or(0);
        if size > BANK {
            return Err(format!("{s} is {size} bytes, more than a ROM bank (32 KB)"));
        }
        let mut b = 0;
        while b < banks.len() && free[b] < size { b += 1; }
        if b == banks.len() {
            if banks.len() == MAX_BANKS {
                return Err("the program does not fit into 4 MB of ROM".into());
            }
            banks.push(Vec::new());
            // Last byte of each extra bank stays free (one past the end of an object must stay in-bank).
            free.push(BANK - 1);
        }
        banks[b].push(s.clone());
        free[b] -= size;
    }
    Ok(banks)
}

/// Writes the ROM size, the checksum and its complement into the LoROM header ($7FC0 in the
/// file). Ported from `RomBuilder.fixHeader`.
pub fn fix_header(rom: &mut [u8]) {
    let header = 0x7FC0usize;
    let kb = rom.len() / 1024;
    rom[header + 0x17] = (31 - (kb as u32).leading_zeros()) as u8;
    rom[header + 0x1C] = 0xFF;
    rom[header + 0x1D] = 0xFF;
    rom[header + 0x1E] = 0;
    rom[header + 0x1F] = 0;
    let mut sum: u32 = 0;
    for &b in rom.iter() {
        sum = (sum + b as u32) & 0xFFFF;
    }
    let complement = sum ^ 0xFFFF;
    rom[header + 0x1C] = complement as u8;
    rom[header + 0x1D] = (complement >> 8) as u8;
    rom[header + 0x1E] = sum as u8;
    rom[header + 0x1F] = (sum >> 8) as u8;
}

/// Announces `bytes` of battery-backed save RAM in the header: the cartridge type ROM + RAM +
/// battery ($02) and the RAM size as 2^n KB, rounded up to 2, 4, 8, 16 or 32 KB; then the checksum
/// again. Ported from `RomBuilder.setSram`.
pub fn set_sram(rom: &mut [u8], bytes: u32) {
    let header = 0x7FC0usize;
    let kb = bytes.div_ceil(1024).next_power_of_two().max(2);
    rom[header + 0x16] = 0x02;
    rom[header + 0x18] = kb.ilog2() as u8;
    fix_header(rom);
}

/// The label file: the address of every exported symbol, then the labels of each file. Ported from
/// `RomBuilder.buildNative`, where the exported symbols are in the order of a hash table.
pub fn labels(image: &Image) -> String {
    let line = |name: &str, address: i64| format!("al {:06X} .{name}\n", address & 0xFF_FFFF);
    let mut out: String = image.globals.iter().map(|(name, address)| line(name, *address)).collect();
    for (object, addresses) in image.objects.iter().zip(&image.locals) {
        for s in object.symbols.iter().filter(|s| s.is_label()) {
            let short = s.name.rsplit_once("::").map_or(s.name.as_str(), |(_, short)| short);
            if !short.starts_with(':') {
                out.push_str(&line(short, addresses[&s.name]));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn save_ram_is_rounded_up_to_what_the_header_can_say() {
        for (bytes, power) in [(1, 1), (2048, 1), (2049, 2), (8192, 3), (8193, 4), (32768, 5)] {
            let mut rom = vec![0xFF; 0x8000];
            set_sram(&mut rom, bytes);
            assert_eq!((rom[0x7FD6], rom[0x7FD8]), (2, power), "{bytes} bytes");
            let sum = rom.iter().fold(0u16, |s, b| s.wrapping_add(u16::from(*b)));
            assert_eq!(sum, u16::from_le_bytes([rom[0x7FDE], rom[0x7FDF]]), "{bytes} bytes");
        }
    }

    #[test]
    fn banked_segments_finds_c_and_r_segments() {
        let s = r#"
        .segment "STARTUP"
        .segment "C_test_main"
        .segment "C_foo"
        .segment "R_const"
        .segment "C_test_main"
        .segment "BSS"
        "#;
        let out = banked_segments(s);
        assert_eq!(out, vec!["C_test_main", "C_foo", "R_const"]);
    }
}
