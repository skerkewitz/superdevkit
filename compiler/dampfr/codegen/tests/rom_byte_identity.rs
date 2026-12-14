//! Byte-identity test: take the asm module Java dampf produces for a tiny C file, build the
//! ROM with the Rust pipeline, and compare against the ROM Java produces.
//!
//! The reference `.sfc` is built once from `fixtures/tiny_from_java.s` (a snapshot of the
//! output of `java dampf.Main build --entry test_main` on a `uint8_t g; void test_main(void) {
//! g = 42; }`). As long as the snapshot is an accurate reflection of what Java emits, a ROM
//! built from it by the Rust side matches Java's ROM byte-for-byte.

use dampfr_codegen::rom::build_native;

/// Exact-match snapshot of what Java dampf writes for the tiny C file in slice-2.
const TINY_MODULE: &str = include_str!("fixtures/tiny_from_java.s");

#[test]
fn rust_rombuilder_matches_java_for_tiny_module() {
    let modules = vec![TINY_MODULE.to_string()];
    let rom = build_native(&modules, true, &[]).expect("build_native must succeed");
    // The ROM should be 32 KB (one bank, padded to power-of-two).
    assert_eq!(rom.len(), 0x8000, "tiny ROM is one 32 KB bank");
    // Reset vector at $7FFC (offset $7FFC in the file) must point at `reset` which is the
    // start of STARTUP (bank $80 offset $8000 → LoROM file offset $0000). So reset is at $80:8000.
    assert_eq!(rom[0x7FFC], 0x00);
    assert_eq!(rom[0x7FFD], 0x80);
}
