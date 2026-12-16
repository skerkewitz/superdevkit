//! Spot checks of the cycle table against the W65C816S data sheet, table 5-7 (native mode, D low byte 0). The
//! cases are those of `dampf.target.Cycles65816Test`.

use dampfr_asm::target::cycles65816::{cycles, length};

fn c(opcode: u8, m16: bool, x16: bool) -> u32 { cycles(opcode, m16, x16, false) }

#[test]
fn loads_and_stores_depend_on_the_accumulator_width() {
    assert_eq!(c(0xAD, false, true), 4); // lda abs, 8-bit A
    assert_eq!(c(0xAD, true, true), 5); // lda abs, 16-bit A
    assert_eq!(c(0xAF, true, true), 6); // lda long
    assert_eq!(c(0x8F, true, true), 6); // sta long
    assert_eq!(c(0xA9, true, true), 3); // lda #imm (16 bit)
    assert_eq!(c(0x85, true, true), 4); // sta dp
}

#[test]
fn indexed_reads_pay_the_index_cycle_with_16_bit_index_registers() {
    assert_eq!(c(0xBD, true, true), 6); // lda abs,x: 4 + m + x=0
    assert_eq!(c(0xBD, false, false), 4); // 8-bit A and X: 4 (+1 only on a page crossing, not modelled)
    assert_eq!(c(0xB1, true, true), 7); // lda (dp),y: 5 + m + x=0
    assert_eq!(c(0xB7, true, true), 7); // lda [dp],y: 6 + m, no index cycle
    assert_eq!(c(0x9D, true, true), 6); // sta abs,x: 5 + m (stores always pay)
}

#[test]
fn read_modify_write_costs_two_more_with_16_bit_accumulator() {
    assert_eq!(c(0xEE, true, true), 8); // inc abs
    assert_eq!(c(0xEE, false, true), 6);
    assert_eq!(c(0x0A, true, true), 2); // asl a
}

#[test]
fn control_flow() {
    assert_eq!(c(0x22, true, true), 8); // jsl
    assert_eq!(c(0x6B, true, true), 6); // rtl
    assert_eq!(c(0x4C, true, true), 3); // jmp abs
    assert_eq!(cycles(0xD0, true, true, false), 2); // bne not taken
    assert_eq!(cycles(0xD0, true, true, true), 3); // bne taken
    assert_eq!(c(0x80, true, true), 3); // bra
}

#[test]
fn index_register_instructions() {
    assert_eq!(c(0xAE, true, true), 5); // ldx abs, 16-bit X
    assert_eq!(c(0xAE, true, false), 4); // ldx abs, 8-bit X
    assert_eq!(c(0xA2, true, true), 3); // ldx #imm (16 bit)
}

#[test]
fn lengths() {
    assert_eq!(length(0xA9, true, true), 3); // lda #$1234
    assert_eq!(length(0xA9, false, true), 2); // lda #$12
    assert_eq!(length(0x22, true, true), 4); // jsl
    assert_eq!(length(0xD0, true, true), 2); // bne
    assert_eq!(length(0xE2, true, true), 2); // sep #$20
    assert_eq!(length(0xB7, true, true), 2); // lda [dp],y
    assert_eq!(length(0x6B, true, true), 1); // rtl
    assert_eq!(length(0x8D, true, true), 3); // sta abs
    assert_eq!(length(0x9F, true, true), 4); // sta long,x
}
