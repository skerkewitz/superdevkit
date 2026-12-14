//! The ROM and the files beside it. Port of `dampf.snes.RomBuilder.buildNative`.

use std::fs;

use crate::asm::dbg_writer;
use crate::asm::obj::DbgFile;
use crate::codegen::debug_info::size_and_time;
use crate::driver::arguments::Arguments;
use crate::program::Assembly;
use crate::rom;

pub struct Written {
    pub rom: String,
    pub dbg: String,
}

/// Writes the timing report (`.timing.txt`) into the ROM's folder.
pub fn write_timing(args: &Arguments, text: &str) -> Result<(), String> {
    write_file(args, &format!("{}.timing.txt", args.base_name()), text.as_bytes()).map(|_| ())
}

/// Writes a file into the ROM's folder, which it makes if need be, and returns its path.
fn write_file(args: &Arguments, name: &str, bytes: &[u8]) -> Result<String, String> {
    let folder = args.output_folder();
    fs::create_dir_all(&folder).map_err(|e| format!("{folder}: {e}"))?;
    let path = format!("{}/{name}", folder.trim_end_matches('/'));
    fs::write(&path, bytes).map_err(|e| format!("{path}: {e}"))?;
    Ok(path)
}

/// Writes the assembly (the runtime's too), the ROM, the labels (`.lbl`) and the debug file
/// (`.dbg`), all in the ROM's folder.
pub fn write(args: &Arguments, assembly: &Assembly) -> Result<Written, String> {
    let modules = &assembly.modules;
    let base = args.base_name();
    let write = |name: &str, bytes: &[u8]| write_file(args, name, bytes);

    let mut asm_files = Vec::new();
    let names = (0..modules.len()).map(|i| format!("{}.s", rom::module_name(base, i, modules.len())));
    let texts = modules.iter().map(String::as_str);
    for (name, text) in [("dampf_runtime.s".to_string(), rom::RUNTIME_SOURCE)].into_iter().chain(names.zip(texts)) {
        let (size, mtime) = size_and_time(&write(&name, text.as_bytes())?);
        asm_files.push(DbgFile { name, size, mtime });
    }

    let mut image = rom::build_image(modules, base, args.fast_rom, &assembly.interrupts)?;
    if args.sram > 0 {
        rom::set_sram(&mut image.rom, args.sram);
    }
    let rom_name = format!("{base}.sfc");
    let rom = write(&rom_name, &image.rom)?;
    write(&format!("{base}.lbl"), rom::labels(&image).as_bytes())?;
    let dbg = write(&format!("{base}.dbg"), dbg_writer::write(&image, &asm_files, &rom_name).as_bytes())?;
    Ok(Written { rom, dbg })
}
