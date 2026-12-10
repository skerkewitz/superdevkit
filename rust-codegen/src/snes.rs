//! SNES memory layout and I/O constants, ported from `dampf.target.SnesTarget` (just the subset
//! the assembler, linker and ROM builder need for slice-2).

pub const DATA_BANK: i32 = 0x7E;
pub const VARIABLE_BANK: i32 = DATA_BANK;
pub const SECOND_VARIABLE_BANK: i32 = 0x7F;
pub const VARIABLES_START: i32 = 0x2000;
pub const VARIABLES_END: i32 = 0xFFFF;
pub const SECOND_VARIABLES_START: i32 = 0x0000;
pub const ROM_START: i32 = 0x8000;

pub fn variable_bytes(bank: i32) -> i32 {
    VARIABLES_END - (if bank == VARIABLE_BANK { VARIABLES_START } else { SECOND_VARIABLES_START })
}

/// Direct-page constants from `dampf.target.SnesTarget`. The frame starts at FRAME_START (0x20);
/// addresses in `[FRAME_START, DIRECT_PAGE)` reach via direct-page addressing (D = 0 in main
/// code, or relative to the page in an interrupt context).
pub const FRAME_START: i32 = 0x20;
pub const DIRECT_PAGE: i32 = 0x100;

/// Whether `[FRAME_START + offset, FRAME_START + offset + bytes)` fits in the direct page.
pub fn in_direct_page(offset: i32, bytes: i32) -> bool {
    FRAME_START + offset + bytes <= DIRECT_PAGE
}
