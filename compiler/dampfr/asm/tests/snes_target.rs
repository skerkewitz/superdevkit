//! The target's facts as the runtime (`dampf/snes/runtime.s`) has them too: the runtime is SNES code written by
//! hand, so what it sets up and names must be what the code generator asks `snes` and `target::snes_target`. The
//! cases are those of `dampf.target.SnesTargetTest`.

use dampfr_asm::rom::RUNTIME_SOURCE;
use dampfr_asm::snes::{self, DATA_BANK, LOW_RAM_END, VARIABLE_BANK};
use dampfr_asm::target::snes_target;

#[test]
fn the_runtime_sets_the_data_bank_and_the_stack() {
    assert!(RUNTIME_SOURCE.contains(&format!("pea     ${DATA_BANK:02X}{DATA_BANK:02X}")), "DBR at start-up");
    assert!(RUNTIME_SOURCE.contains(&format!("mvn     #^__DATA_LOAD__, #${VARIABLE_BANK:02X}")),
        "the variables' initial values are copied into their bank");
    assert!(RUNTIME_SOURCE.contains(&format!("ldx     #${:04X}", LOW_RAM_END - 1)), "the stack's top");
    assert_eq!(snes_target::DATA_BANK, DATA_BANK);
}

/// The value of the runtime's equate `name = $...`, at the start of a line.
fn equate(name: &str) -> i32 {
    let value = RUNTIME_SOURCE.lines()
        .filter_map(|line| line.strip_prefix(name))
        .find_map(|rest| rest.trim_start().strip_prefix('='))
        .and_then(|rest| rest.trim_start().strip_prefix('$'))
        .unwrap_or_else(|| panic!("no equate {name}"));
    let digits: String = value.chars().take_while(char::is_ascii_hexdigit).collect();
    i32::from_str_radix(&digits, 16).unwrap()
}

#[test]
fn the_runtime_names_the_same_multiplier_registers() {
    assert_eq!(equate("WRMPYA"), snes_target::WRMPYA);
    assert_eq!(equate("WRMPYB"), snes_target::WRMPYB);
    assert_eq!(equate("RDMPY"), snes_target::RDMPY);
}

#[test]
fn the_direct_page_ends_after_224_bytes_of_frames() {
    assert!(snes::in_direct_page(0xDE, 2));
    assert!(!snes::in_direct_page(0xDF, 2));
    assert!(snes::in_direct_page(0xDC, 4));
    assert!(!snes::in_direct_page(0xDD, 4));
}

#[test]
fn low_ram_is_in_wrams_first_bank_and_its_mirrors() {
    assert!(snes::in_low_ram(0x7E1FFF));
    assert!(snes::in_low_ram(0x001E00));
    assert!(snes::in_low_ram(0x800020));
    assert!(!snes::in_low_ram(0x7E2000));
    assert!(!snes::in_low_ram(0x7F0020));
    assert!(!snes::in_low_ram(0x400020));
}

/// The sizes in the messages about RAM, as dampf writes them (Java's `%,d`).
#[test]
fn numbers_are_grouped_by_thousands() {
    assert_eq!(snes::grouped(0), "0");
    assert_eq!(snes::grouped(999), "999");
    assert_eq!(snes::grouped(1000), "1,000");
    assert_eq!(snes::grouped(57343), "57,343");
    assert_eq!(snes::grouped(180000), "180,000");
    assert_eq!(snes::grouped(1234567), "1,234,567");
}
