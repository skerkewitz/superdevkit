//! SNES memory layout and I/O constants, ported from `dampf.target.SnesTarget`.

pub const DATA_BANK: i32 = 0x7E;
pub const VARIABLE_BANK: i32 = DATA_BANK;
pub const SECOND_VARIABLE_BANK: i32 = 0x7F;
pub const FRAME_BANK: i32 = 0x7E;
pub const VARIABLES_START: i32 = 0x2000;
pub const VARIABLES_END: i32 = 0xFFFF;
pub const SECOND_VARIABLES_START: i32 = 0x0000;
pub const ROM_START: i32 = 0x8000;

pub fn variable_bytes(bank: i32) -> i32 {
    VARIABLES_END - (if bank == VARIABLE_BANK { VARIABLES_START } else { SECOND_VARIABLES_START })
}

/// A number with commas between its thousands, as dampf's messages about RAM write it (Java's `%,d`).
pub fn grouped(n: i64) -> String {
    let digits = n.to_string();
    let first = (digits.len() - 1) % 3 + 1;
    let (mut out, mut rest) = (digits[..first].to_string(), &digits[first..]);
    while !rest.is_empty() {
        out = format!("{out},{}", &rest[..3]);
        rest = &rest[3..];
    }
    out
}

/// Direct-page constants. The frame starts at FRAME_START (0x20); addresses in
/// `[FRAME_START, DIRECT_PAGE)` reach via direct-page addressing (D = 0 in main code, or
/// relative to the page in an interrupt context).
pub const FRAME_START: i32 = 0x20;
pub const DIRECT_PAGE: i32 = 0x100;
pub const STACK: i32 = 0x1E00;
pub const MAX_FRAME: i32 = STACK - FRAME_START;
/// The end of low RAM: bank 0's $0000-$1FFF, the same memory as the start of WRAM's first bank.
pub const LOW_RAM_END: i32 = 0x2000;

/// Whether a 24-bit address reaches low RAM: $0000-$1FFF of WRAM's first bank, or of a bank that
/// mirrors it ($00-$3F, $80-$BF).
pub fn in_low_ram(address: i64) -> bool {
    let bank = address >> 16;
    (address & 0xFFFF) < LOW_RAM_END as i64 && (bank == FRAME_BANK as i64 || (bank & 0x40) == 0)
}

/// Whether `[FRAME_START + offset, FRAME_START + offset + bytes)` fits in the direct page.
pub fn in_direct_page(offset: i32, bytes: i32) -> bool {
    FRAME_START + offset + bytes <= DIRECT_PAGE
}

/// How the code reaches memory at a fixed address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    /// With a 16-bit address, through the data bank (`lda abs`, `lda abs,x`).
    DataBank,
    /// With a 24-bit long address (`lda f:long`, `lda f:long,x`).
    Long,
}

/// A variable in `bank`: through the data bank if it is there, else long.
pub fn variable(bank: i32) -> Reach {
    if bank == DATA_BANK { Reach::DataBank } else { Reach::Long }
}

/// Constant data in ROM: long, since the data bank is RAM.
pub fn rom_data() -> Reach { Reach::Long }

/// An address given as a number (a pointer made from a constant, e.g. an I/O register): long.
pub fn number_reach() -> Reach { Reach::Long }

