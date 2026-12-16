//! The cycle table (`target::cycles65816`, written from the data sheet) against the emulator (`dampfr_emu`'s
//! 65816, validated against the SingleStepTests suite): every opcode in dampf's processor state (16-bit index
//! registers, D = 0), with an 8- and a 16-bit accumulator. Conditional branches are checked not taken and taken.
//! Instructions whose time is not fixed (block moves, STP, WAI) are left out. The case of
//! `dampf.target.CycleTableAgainstEmulatorTest`.

use dampfr_codegen::target::cycles65816;
use dampfr_emu::{Bus, Cpu65816};

/// 16 MB of zeros, with the instruction at $00:8000.
struct Ram(Vec<u8>);

impl Bus for Ram {
    fn read(&mut self, address: u32) -> u8 {
        self.0[(address & 0xFF_FFFF) as usize]
    }

    fn write(&mut self, address: u32, value: u8) {
        self.0[(address & 0xFF_FFFF) as usize] = value;
    }

    fn idle(&mut self) {}
}

/// Sets the flag a conditional branch tests so that it is taken or not; all flags start clear.
fn branch(cpu: &mut Cpu65816, op: u8, taken: bool) {
    let branches_on_set = op & 0x20 != 0; // BMI BVS BCS BEQ test a set flag
    let set = taken == branches_on_set;
    match op & 0xC0 {
        0x00 => cpu.n = set,
        0x40 => cpu.v = set,
        0x80 => cpu.c = set,
        _ => cpu.z = set,
    }
}

fn run(op: u8, m16: bool, taken: Option<bool>) -> u64 {
    let mut ram = Ram(vec![0; 1 << 24]);
    ram.0[0x8000] = op;
    let mut cpu = Cpu65816::new();
    cpu.e = false;
    cpu.set_p(if m16 { 0x00 } else { 0x20 }); // X = 0 (16-bit index), M as given, all other flags clear
    cpu.pc = 0x8000;
    cpu.s = 0x1FFF;
    if let Some(taken) = taken.filter(|_| cycles65816::is_conditional_branch(op)) {
        branch(&mut cpu, op, taken);
    }
    cpu.step(&mut ram);
    cpu.cycles
}

#[test]
fn the_table_matches_the_emulator() {
    let mut wrong = Vec::new();
    for op in 0..=255u8 {
        if matches!(op, 0x44 | 0x54 | 0xCB | 0xDB) {
            continue;
        }
        for m16 in [false, true] {
            let cases: &[Option<bool>] =
                if cycles65816::is_conditional_branch(op) { &[Some(false), Some(true)] } else { &[None] };
            for &taken in cases {
                let emu = run(op, m16, taken);
                let table = cycles65816::cycles(op, m16, true, taken == Some(true));
                if emu != u64::from(table) {
                    wrong.push(format!(
                        "{op:02X} {} m16={m16} taken={taken:?}: table {table}, emulator {emu}",
                        cycles65816::name(op)
                    ));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{} differences:\n{}", wrong.len(), wrong.join("\n"));
}
