//! Opcode lookup used by the assembler. Thin forwarder to [`crate::target::cycles65816`], which
//! holds the full table (name/length/cycles/flags).

pub use crate::target::cycles65816::opcode;

/// Check that the 256-entry opcode table is complete.
pub fn table_is_complete() -> bool {
    // Every 8-bit value must resolve to a known mnemonic+mode.
    (0u16..256u16).all(|i| !crate::target::cycles65816::name(i as u8).is_empty())
}

#[cfg(test)]
mod tests;
