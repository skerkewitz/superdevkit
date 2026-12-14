//! Smoke test: the Rust Assembler accepts dampf's full runtime.s without errors.

use dampfr_codegen::asm::assembler::assemble;

const RUNTIME: &str = include_str!("../../../dampf/src/main/resources/dampf/snes/runtime.s");

#[test]
fn runtime_assembles_without_interrupts() {
    let defines = [("DAMPF_FASTROM", 1), ("DAMPF_BSS7F", 0), ("DAMPF_DATA7F", 0), ("DAMPF_NMI", 0), ("DAMPF_IRQ", 0)];
    let obj = assemble("dampf_runtime.s", RUNTIME, &defines).expect("runtime.s must assemble");
    // Basic sanity: STARTUP has bytes.
    assert!(obj.section("STARTUP").map(|s| s.size() > 0).unwrap_or(false),
            "STARTUP section should exist and have bytes");
    assert!(obj.section("DAMPF_CODE").map(|s| s.size() > 0).unwrap_or(false),
            "DAMPF_CODE section should exist");
    assert!(obj.section("VECTORS").map(|s| s.size() > 0).unwrap_or(false),
            "VECTORS section should exist");
    assert!(obj.section("HEADER").map(|s| s.size() > 0).unwrap_or(false),
            "HEADER section should exist");
    // Exported runtime symbols.
    assert!(obj.has_symbol("dampf_done"));
    assert!(obj.has_symbol("dampf_mul16"));
    // Imports expected.
    assert!(obj.imports.contains("dampf_entry"));
    assert!(obj.imports.contains("__BSS_RUN__"));
}
