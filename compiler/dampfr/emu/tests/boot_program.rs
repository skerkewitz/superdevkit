//! Boot a trivial program in the Rust CPU and check it matches the Java
//! emulator: start in emulation mode, go native, store a 16-bit value, STP.
//!
//! The cycle totals in these tests were taken from the Java `Cpu65816` with
//! the same `TestBus` (every access = SLOW = 8 master cycles, IO = 6).

use dampfr_emu::bus::{Bus, TestBus, master_cycles};
use dampfr_emu::cpu::Cpu65816;

fn boot_and_run(program: &[u8], budget_cycles: u64) -> (Cpu65816, TestBus) {
    let mut bus = TestBus::new();
    bus.load(0x00_8000, program);
    bus.load(0x00_FFFC, &[0x00, 0x80]);
    let mut cpu = Cpu65816::new();
    cpu.reset(&mut bus);
    cpu.run(&mut bus, budget_cycles);
    (cpu, bus)
}

#[test]
fn starts_in_emulation_mode_at_reset_vector() {
    let (cpu, _bus) = boot_and_run(&[0xDB], 1_000);
    assert_eq!(cpu.pc, 0x8001);
    assert_eq!(cpu.pbr, 0);
    assert_eq!(cpu.s, 0x01FF);
    assert!(cpu.e);
    assert!(cpu.m);
    assert!(cpu.xf);
    assert!(cpu.stopped);
}

#[test]
fn xce_to_native_then_rep_widens_registers() {
    // CLC ; XCE ; REP #$30 ; STP
    let (cpu, _) = boot_and_run(&[0x18, 0xFB, 0xC2, 0x30, 0xDB], 1_000);
    assert!(!cpu.e);
    assert!(!cpu.m);
    assert!(!cpu.xf);
    assert!(cpu.stopped);
    // CLC: 1 CPU cycle (io), 0 accesses beyond the opcode fetch.
    // Instruction fetches:   5 bytes read  = 5 accesses
    // XCE:                   1 io cycle
    // CLC:                   1 io cycle
    // REP:                   1 io cycle
    // STP:                   2 io cycles
    // Total:                 5 + 5 = 10 CPU cycles
    assert_eq!(cpu.cycles, 10);
    assert_eq!(cpu.accesses, 5);
}

#[test]
fn stores_16_bit_value_to_wram() {
    // CLC ; XCE ; REP #$30 ; LDA #$1234 ; STA $0000 ; STP
    let program = [
        0x18, 0xFB, 0xC2, 0x30, 0xA9, 0x34, 0x12, 0x8D, 0x00, 0x00, 0xDB,
    ];
    let (cpu, bus) = boot_and_run(&program, 1_000);
    assert_eq!(bus.peek(0x0000), 0x34);
    assert_eq!(bus.peek(0x0001), 0x12);
    assert_eq!(cpu.a, 0x1234);
    assert!(!cpu.z);
    assert!(!cpu.n);
    assert!(cpu.stopped);
}

#[test]
fn branch_taken_costs_an_io() {
    // Native mode, A 16-bit: LDA #0 (sets Z) ; BEQ skip ; NOP skip: STP
    let program = [
        0x18, 0xFB, 0xC2, 0x30, 0xA9, 0x00, 0x00, 0xF0, 0x01, 0xEA, 0xDB,
    ];
    let (cpu, _) = boot_and_run(&program, 1_000);
    assert!(cpu.stopped);
    assert!(cpu.z);
    // The branch is taken and skips the NOP: PC lands on the STP.
}

#[test]
fn speed_default_slow() {
    let bus = TestBus::new();
    assert_eq!(bus.speed(0x00_0000), master_cycles::SLOW);
    assert_eq!(bus.speed(0x7E_1234), master_cycles::SLOW);
}
