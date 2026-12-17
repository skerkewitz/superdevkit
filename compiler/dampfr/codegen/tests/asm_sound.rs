//! The fixture `fixtures/rom/asm_sound.c` built by `dampfr compile` and run in dampfr-emu to its end: its
//! assembly function uploads a driver to the SPC700 through the boot code and asks it eight times. The driver
//! must be in the audio RAM at $0200, say $5A on port 3 and answer (v ^ $A5) + 1 for every v; the program's
//! `answers` and `total` must hold the eight answers. Building the ROM also runs the assembly against its C body
//! with the sound processor (`asm_check`), which keeps its state from one call to the next.

use std::path::{Path, PathBuf};
use std::process::Command;

use dampfr_emu::{Bus, Snes, Stop};

/// The driver as the fixture uploads it.
const DRIVER: [u8; 22] = [
    0xE4, 0xF4, 0x8F, 0x5A, 0xF7, 0x64, 0xF4, 0xF0, 0xFC, 0xE4, 0xF5, 0x48, 0xA5, 0xBC, 0xC4, 0xF5, 0xE4, 0xF4,
    0xC4, 0xF4, 0x2F, 0xEF,
];

#[test]
fn the_sound_driver_is_uploaded_and_answers_every_call() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let top = manifest.join("../../..");
    let rom = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("asm_sound.sfc");
    let run = Command::new(env!("CARGO_BIN_EXE_dampfr"))
        .args(["compile", "-o", rom.to_str().unwrap(), "-I", top.join("lib/include").to_str().unwrap(),
            "--entry", "test_main", manifest.join("fixtures/rom/asm_sound.c").to_str().unwrap()])
        .output().expect("dampfr runs");
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));

    let mut s = Snes::new(std::fs::read(&rom).unwrap());
    assert_eq!(s.run(50_000_000), Stop::Done, "the program does not end");
    assert_eq!(&s.bus.apu.aram()[0x0200..0x0200 + DRIVER.len()], &DRIVER, "the driver in the audio RAM");

    let asked: Vec<u8> = (0..8u8).map(|i| i.wrapping_mul(37).wrapping_add(3)).collect();
    let answers: Vec<u8> = asked.iter().map(|v| (v ^ 0xA5).wrapping_add(1)).collect();
    let total: u16 = answers.iter().map(|a| u16::from(*a)).sum();
    // the driver runs (port 3) and its last answer is on port 1
    assert_eq!((s.bus.read(0x00_2143), s.bus.read(0x00_2141)), (0x5A, answers[7]));
    // (no symbol file says where the globals are: the eight answers are found in WRAM, and the total after them)
    let at = s.bus.wram.windows(8).position(|w| w == answers.as_slice())
        .unwrap_or_else(|| panic!("the answers {answers:02X?} are not in WRAM"));
    let after = &s.bus.wram[at + 8..at + 16];
    assert!(after.windows(2).any(|w| u16::from_le_bytes([w[0], w[1]]) == total),
        "the total {total:#06X} is not after the answers: {after:02X?}");
}
