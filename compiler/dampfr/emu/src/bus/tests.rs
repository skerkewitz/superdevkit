use super::*;

#[test]
fn speed_matches_java_defaults() {
    use master_cycles::*;
    // $00:0000 — low WRAM, SLOW.
    assert_eq!(speed(0x00_0000, true), SLOW);
    // $00:2100 — PPU register, FAST.
    assert_eq!(speed(0x00_2100, true), FAST);
    // $00:4100 — old joypad, JOYPAD.
    assert_eq!(speed(0x00_4100, true), JOYPAD);
    // $00:4300 — DMA register, FAST.
    assert_eq!(speed(0x00_4300, true), FAST);
    // $00:8000 — ROM $00:8000 FastROM: still SLOW (bit 0 of fast ROM only
    // selects banks >= $80).
    assert_eq!(speed(0x00_8000, true), SLOW);
    // $80:8000 — ROM, FastROM.
    assert_eq!(speed(0x80_8000, true), FAST);
    assert_eq!(speed(0x80_8000, false), SLOW);
    // $7E:0000 — WRAM bank 0, SLOW.
    assert_eq!(speed(0x7E_0000, true), SLOW);
    // $C0:0000 — a bank from $C0 up, FastROM.
    assert_eq!(speed(0xC0_0000, true), FAST);
    assert_eq!(speed(0xC0_0000, false), SLOW);
}
