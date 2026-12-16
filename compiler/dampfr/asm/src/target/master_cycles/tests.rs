use super::*;

#[test]
fn speed_matches_the_memory_map() {
    assert_eq!(speed(0x7E_1000, true), SLOW); // WRAM
    assert_eq!(speed(0x7E_1000, false), SLOW);
    assert_eq!(speed(0x00_2100, true), FAST); // PPU register
    assert_eq!(speed(0x00_4100, true), JOYPAD); // old joypad
    assert_eq!(speed(0x00_4200, true), FAST); // new joypad
    assert_eq!(speed(0x80_8000, true), FAST); // FastROM region
    assert_eq!(speed(0x80_8000, false), SLOW); // SlowROM region
    assert_eq!(speed(0x00_1000, true), SLOW); // low RAM mirror
    assert_eq!(speed(0xC0_8000, true), FAST); // ROM $C0+
    assert_eq!(speed(0x40_0000, true), SLOW); // raw ROM/WRAM region $40-$7F
}

#[test]
fn speeds_spans_internal_edges() {
    // Bank $00 from $1F00 to $4300 crosses $2000 (SLOW→FAST), $4000 (→JOYPAD), $4200 (→FAST).
    let r = speeds(0x00_1F00, 0x00_4300, true);
    assert_eq!(r.best, FAST);
    assert_eq!(r.worst, JOYPAD);
}

#[test]
fn accesses_adds_up_to_total_cycles() {
    let op = cycles65816::opcode("lda", "abs").unwrap();
    let a = accesses(op, true, true, false);
    let total = a.program + a.stack + a.direct + a.data + a.table + a.io;
    assert_eq!(total, cycles65816::cycles(op, true, true, false) as i32);
    // lda abs: 3 bytes program + 2 data (16-bit).
    assert_eq!(a.program, 3);
    assert_eq!(a.data, 2);
}

#[test]
fn accesses_rmw_has_double_operand() {
    let op = cycles65816::opcode("asl", "dp").unwrap();
    let a = accesses(op, true, true, false);
    // asl dp: 2 bytes program + 2*2 direct (RMW with 16-bit A).
    assert_eq!(a.program, 2);
    assert_eq!(a.direct, 4);
}

#[test]
fn of_lda_dp_with_fast_rom() {
    let op = cycles65816::opcode("lda", "dp").unwrap();
    let r = of(op, "dp", Some("z:dampf_frame"), true, true, false, &Code::fast());
    // lda dp (M=0): 4 cycles total; program 2*6=12, direct 2*SLOW=16, io 0 → 28.
    assert_eq!(r, Range::of(28));
}

#[test]
fn of_bne_not_taken_vs_taken() {
    let op = cycles65816::opcode("bne", "").unwrap();
    let nt = of(op, "", Some("L1"), true, true, false, &Code::fast());
    let tk = of(op, "", Some("L1"), true, true, true, &Code::fast());
    // bne: not taken 2 cycles (2 program bytes → 12), taken 3 cycles (12 program + 6 io).
    assert_eq!(nt, Range::of(12));
    assert_eq!(tk, Range::of(18));
}

#[test]
fn of_a_block_move_by_where_it_reads() {
    let op = cycles65816::opcode("mvn", "").unwrap();
    let of_bank = |o: &str, c: &Code| of(op, "", Some(o), true, true, false, c);
    // 7 cycles a byte: 3 program, 2 data, 2 io.
    assert_eq!(of_bank("#$7E,#$7E", &Code::fast()), Range::of(46));
    assert_eq!(of_bank("#^_table,#$7E", &Code::fast()), Range::of(44));
    assert_eq!(of_bank("#^_table,#$7E", &Code::slow()), Range::of(52));
}

#[test]
fn of_long_io_register_at_fast_speed() {
    let op = cycles65816::opcode("lda", "long").unwrap();
    let r = of(op, "long", Some("f:$002100"), true, true, false, &Code::fast());
    // lda long (M=0): 5 cycles; program 4*6=24, data 2*FAST=12 → 36.
    assert_eq!(r, Range::of(36));
}

#[test]
fn of_long_symbol_defaults_to_rom_speed() {
    let op = cycles65816::opcode("lda", "long").unwrap();
    let r = of(op, "long", Some("f:_g"), true, true, false, &Code::fast());
    // Symbol: ROM at code speed (FAST). Program 4*6 + data 2*FAST = 24 + 12 = 36.
    assert_eq!(r, Range::of(36));
}

#[test]
fn of_long_symbol_in_ram_is_slow() {
    let op = cycles65816::opcode("lda", "long").unwrap();
    let c = Code::with_ram_long(true, std::iter::once("_g".to_string()));
    let r = of(op, "long", Some("f:_g"), true, true, false, &c);
    // Program 24, data 2*SLOW=16 → 40.
    assert_eq!(r, Range::of(40));
}

#[test]
fn display_range_formats_single_or_interval() {
    assert_eq!(Range::of(12).to_string(), "12");
    assert_eq!(Range { best: 12, worst: 18 }.to_string(), "12-18");
}
