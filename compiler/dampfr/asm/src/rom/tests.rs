use super::*;

#[test]
fn save_ram_is_rounded_up_to_what_the_header_can_say() {
    for (bytes, power) in [(1, 1), (2048, 1), (2049, 2), (8192, 3), (8193, 4), (32768, 5)] {
        let mut rom = vec![0xFF; 0x8000];
        set_sram(&mut rom, bytes);
        assert_eq!((rom[0x7FD6], rom[0x7FD8]), (2, power), "{bytes} bytes");
        let sum = rom.iter().fold(0u16, |s, b| s.wrapping_add(u16::from(*b)));
        assert_eq!(sum, u16::from_le_bytes([rom[0x7FDE], rom[0x7FDF]]), "{bytes} bytes");
    }
}

#[test]
fn banked_segments_finds_c_and_r_segments() {
    let s = r#"
        .segment "STARTUP"
        .segment "C_test_main"
        .segment "C_foo"
        .segment "R_const"
        .segment "C_test_main"
        .segment "BSS"
        "#;
    let out = banked_segments(s);
    assert_eq!(out, vec!["C_test_main", "C_foo", "R_const"]);
}
