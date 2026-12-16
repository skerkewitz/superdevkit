//! Where the cartridge's ROM and save RAM appear: LoROM, as dampf builds, and nothing else (ADR-6HBXCFGN). The
//! LoROM and save RAM cases of `dampf.emu.MappingTest`; its HiROM case stays in Java with dampf's HiROM.

use dampfr_emu::{Bus, Snes};

/// A ROM of `size` bytes whose bytes differ from their neighbours and from those 32 and 64 KB away.
fn rom(size: usize) -> Vec<u8> {
    (0..size).map(|i| (i * 7 + (i >> 8) * 13 + (i >> 16) * 29) as u8).collect()
}

#[test]
fn lorom_maps_half_banks() {
    let mut r = rom(0x2_0000);
    r[0x7FD5] = 0x20;
    r[0xFFD5] = 0x00;
    let mut s = Snes::new(r.clone());
    assert_eq!(r[0x0000], s.bus.read(0x00_8000));
    assert_eq!(r[0x8123], s.bus.read(0x81_8123)); // bank $81 = the second 32 KB
}

#[test]
fn lorom_save_ram_is_at_bank_70_when_the_header_announces_it() {
    let mut r = rom(0x2_0000);
    r[0x7FD5] = 0x30;
    r[0x7FD6] = 0x02; // ROM, RAM and battery
    r[0x7FD8] = 0x01; // 2 KB
    let mut s = Snes::new(r.clone());
    assert_eq!(2048, s.bus.sram().len());
    s.bus.write(0x70_0000, 0x12);
    s.bus.write(0x70_07FF, 0x34);
    assert_eq!(0x12, s.bus.read(0x70_0000));
    assert_eq!(0x12, s.bus.read(0x70_0800)); // 2 KB repeat through the bank
    assert_eq!(0x34, s.bus.read(0xF0_07FF)); // $F0-$FD mirror $70-$7D
    assert_eq!(0x12, s.bus.peek(0x70_0000));
    assert_eq!(0x12, s.bus.sram()[0]);
    assert_eq!(r[0x0000], s.bus.read(0x70_8000)); // the upper half of bank $70 is ROM

    r[0x7FD6] = 0x00; // ROM only: nothing at $70:0000
    let mut none = Snes::new(r);
    assert!(none.bus.sram().is_empty());
    none.bus.write(0x70_0000, 0x12);
    assert_eq!(0, none.bus.read(0x70_0000));
}

/// A LoROM of dampf's whose data has $21, HiROM's map mode, at $FFD5 behind a valid header at $7FC0; and a ROM
/// whose only header says HiROM. Both are mapped as LoROM.
#[test]
fn a_rom_is_lorom_whatever_its_map_mode_byte_says() {
    let mut r = rom(0x2_0000);
    r[0x7FD5] = 0x30;
    r[0x7FDC] = 0x01;
    r[0x7FDD] = 0x5C; // the complement ...
    r[0x7FDE] = 0xFE;
    r[0x7FDF] = 0xA3; // ... and the checksum agree
    r[0xFFD5] = 0x21; // a byte of the game's data
    assert_eq!(r[0x0000], Snes::new(r.clone()).bus.read(0x00_8000));

    let mut hirom = rom(0x2_0000);
    hirom[0xFFD5] = 0x21;
    let mut s = Snes::new(hirom.clone());
    assert_eq!(hirom[0x8123], s.bus.read(0x81_8123)); // HiROM would read $18123 here
    assert_eq!(0, s.bus.read(0xC0_0123)); // and ROM here: in LoROM it is open bus
}
