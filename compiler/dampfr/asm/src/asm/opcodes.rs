//! Opcode lookup used by the assembler. Thin forwarder to [`crate::target::cycles65816`], which
//! holds the full table (name/length/cycles/flags).

pub use crate::target::cycles65816::opcode;

/// Check that the 256-entry opcode table is complete.
pub fn table_is_complete() -> bool {
    // Every 8-bit value must resolve to a known mnemonic+mode.
    (0u16..256u16).all(|i| !crate::target::cycles65816::name(i as u8).is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_covers_all_256_opcodes() {
        assert!(table_is_complete(), "opcode table missing or duplicate");
    }

    #[test]
    fn known_opcodes() {
        assert_eq!(opcode("rtl", ""), Some(0x6B));
        assert_eq!(opcode("sep", "#imm"), Some(0xE2));
        assert_eq!(opcode("lda", "#imm"), Some(0xA9));
        assert_eq!(opcode("sta", "abs"), Some(0x8D));
        assert_eq!(opcode("sta", "long"), Some(0x8F));
        assert_eq!(opcode("bra", ""), Some(0x80));
        assert_eq!(opcode("jsl", "long"), Some(0x22));
        assert_eq!(opcode("jml", "long"), Some(0x5C));
        assert_eq!(opcode("mvn", ""), Some(0x54));
    }
}
