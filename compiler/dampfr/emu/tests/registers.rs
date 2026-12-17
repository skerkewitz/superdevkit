//! The console around the CPU, as the programs of the execution tests use it: the end of a run at $21FB, WRAM in
//! banks $7E and $7F and its mirror, the speed of each region with and without FastROM, the sound ports, the
//! counter latch (SLHV, OPVCT, STAT78), HVBJOY, the registers that are not modelled, and of DMA and the divider
//! what is modelled. Until these tests, only `dampfrEmuDiff` ran most of this, by comparing the end state of
//! every execution test's ROM with dampf's emulator.
//!
//! The picture's timing is checked against the master clock: a line is 1,364 master cycles, the last 40 of them
//! the CPU's DRAM refresh, so the line is `master / 1364 % 262` and the dot (times 4) `master % 1364`.

use dampfr_emu::bus::master_cycles::{FAST, IO, JOYPAD, SLOW};
use dampfr_emu::snes::Stop;
use dampfr_emu::{Bus, Snes};

const LINE: i64 = 1364;
const FRAME: i64 = 262 * LINE;

/// A console with 64 KB of ROM: `code` at $8000, the reset vector pointing there.
fn console(code: &[u8]) -> Snes {
    let mut rom = vec![0u8; 0x1_0000];
    rom[..code.len()].copy_from_slice(code);
    rom[0x7FFC..0x7FFE].copy_from_slice(&[0x00, 0x80]);
    // the second 32 KB bank: its first byte marks it
    rom[0x8000] = 0x5A;
    Snes::new(rom)
}

/// The master cycles one read of `address` takes, from power-on.
fn read_cost(s: &mut Snes, address: u32) -> i64 {
    let before = s.bus.master;
    s.bus.read(address);
    s.bus.master - before
}

fn line(s: &Snes) -> u32 {
    (s.bus.master / LINE % 262) as u32
}

#[test]
fn a_write_of_21fb_ends_the_run_before_the_next_instruction() {
    // lda #1, sta $21FB, bra *
    let mut s = console(&[0xA9, 0x01, 0x8D, 0xFB, 0x21, 0x80, 0xFE]);
    assert_eq!(s.run(FRAME), Stop::Done);
    assert_eq!(s.cpu.pc, 0x8005);
    // a program that never writes it runs to the limit
    let mut s = console(&[0x80, 0xFE]);
    assert_eq!(s.run(FRAME), Stop::Limit);
    assert!(s.bus.master >= FRAME);
}

#[test]
fn wram_is_banks_7e_and_7f_and_its_first_8_kb_are_in_every_system_bank() {
    let mut s = console(&[]);
    s.bus.write(0x7E_0010, 0x11);
    s.bus.write(0x00_0020, 0x22);
    s.bus.write(0xBF_1FFF, 0x33);
    s.bus.write(0x7F_1234, 0x44);
    assert_eq!((s.bus.wram[0x10], s.bus.wram[0x20], s.bus.wram[0x1FFF], s.bus.wram[0x1_1234]), (0x11, 0x22, 0x33, 0x44));
    for bank in [0x00, 0x3F, 0x80, 0xBF] {
        assert_eq!(s.bus.read(bank << 16 | 0x0010), 0x11, "bank {bank:02X}");
        assert_eq!(s.bus.read(bank << 16 | 0x1FFF), 0x33, "bank {bank:02X}");
    }
    assert_eq!((s.bus.read(0x7E_0020), s.bus.read(0x7F_1234)), (0x22, 0x44));
    // $1234 of a system bank is bank $7E's, not $7F's
    assert_eq!(s.bus.read(0x00_1234), 0);
    // above 8 KB a system bank has the registers: $2000 is none that is modelled, and reads 0
    s.bus.write(0x7E_2000, 0x55);
    assert_eq!((s.bus.read(0x00_2000), s.bus.read(0x7E_2000)), (0, 0x55));
    // the ROM cannot be written
    s.bus.write(0x00_8000, 0x66);
    s.bus.write(0x40_8000, 0x66);
    assert_eq!((s.bus.read(0x00_8000), s.bus.read(0x81_8000)), (0, 0x5A));
}

#[test]
fn each_region_has_its_speed_and_fastrom_speeds_up_the_upper_banks() {
    let mut s = console(&[]);
    for (address, cycles) in [(0x00_0000, SLOW), (0x7E_4000, SLOW), (0x00_2140, FAST), (0x00_4016, JOYPAD),
            (0x00_4212, FAST), (0x00_6000, SLOW), (0x00_8000, SLOW), (0x80_8000, SLOW), (0xC0_0000, SLOW)] {
        assert_eq!(read_cost(&mut s, address), i64::from(cycles), "{address:06X}");
    }
    s.bus.write(0x00_420D, 1);
    for (address, cycles) in [(0x00_8000, SLOW), (0x40_0000, SLOW), (0x80_8000, FAST), (0xC0_0000, FAST), (0x80_0000, SLOW)] {
        assert_eq!(read_cost(&mut s, address), i64::from(cycles), "{address:06X} with FastROM");
    }
    s.bus.write(0x00_420D, 0);
    assert_eq!(read_cost(&mut s, 0x80_8000), i64::from(SLOW));
    let before = s.bus.master;
    s.bus.idle();
    assert_eq!(s.bus.master - before, i64::from(IO));
}

#[test]
fn the_sound_ports_are_at_2140_and_repeat_up_to_217f() {
    let mut s = console(&[]);
    // the boot code's greeting
    assert_eq!((s.bus.read(0x00_2140), s.bus.read(0x00_2141)), (0xAA, 0xBB));
    assert_eq!((s.bus.read(0x00_2144), s.bus.read(0x80_217D)), (0xAA, 0xBB));
    // an upload to $0200 as the kit starts one: the address, a nonzero byte on port 1, then $CC on port 0,
    // which the boot code answers on port 0
    for (port, value) in [(0x2141, 1), (0x2142, 0x00), (0x2143, 0x02), (0x2140, 0xCC)] {
        s.bus.write(port, value);
    }
    assert_eq!(s.bus.read(0x00_2140), 0xCC);
    // the first byte, through ports that repeat higher up
    s.bus.write(0x00_2175, 0x42);
    s.bus.write(0x00_217C, 0x00);
    assert_eq!(s.bus.read(0x00_2140), 0x00);
    assert_eq!(s.bus.apu.aram()[0x0200], 0x42);
}

#[test]
fn slhv_latches_the_line_and_opvct_reads_it_low_byte_first() {
    let mut s = console(&[]);
    let mut high = false;
    while s.bus.master < 3 * FRAME {
        for _ in 0..479 {
            s.bus.idle();
        }
        s.bus.read(0x00_2137);
        let latched = line(&s);
        for _ in 0..300 {
            s.bus.idle(); // the counter moves on, the latch does not
        }
        let [low, upper] = (latched as u16).to_le_bytes();
        assert_eq!((s.bus.read(0x00_213D), s.bus.read(0x00_213D)), (low, upper), "line {latched}");
        assert_eq!(s.bus.read(0x00_213D), low);
        // STAT78 starts the order again
        s.bus.read(0x00_213F);
        assert_eq!((s.bus.read(0x00_213D), s.bus.read(0x00_213D)), (low, upper));
        high |= latched >= 256;
    }
    assert!(high, "no latch in lines 256 to 261");
}

#[test]
fn hvbjoy_has_the_vertical_blank_the_horizontal_blank_and_the_pad_reading() {
    let mut s = console(&[]);
    let mut seen = [0u32; 8];
    for auto_joypad in [0, 1] {
        s.bus.write(0x00_4200, auto_joypad);
        let end = s.bus.master + FRAME + LINE / 3;
        while s.bus.master < end {
            let value = s.bus.read(0x00_4212);
            let (line, dot) = (line(&s), s.bus.master % LINE);
            let vblank = line >= 225;
            let hblank = dot >= 4 * 274 || dot < 4;
            let pads = auto_joypad == 1 && vblank && line < 228;
            let expected = u8::from(vblank) << 7 | u8::from(hblank) << 6 | u8::from(pads);
            assert_eq!(value, expected, "line {line}, dot {}", dot / 4);
            seen[usize::from(expected >> 5 | expected & 1)] += 1;
        }
    }
    // every combination that can be: (vblank, hblank, pads)
    for (bits, what) in [(0, "picture"), (2, "hblank"), (4, "vblank"), (6, "both"), (5, "pads"), (7, "pads in the hblank")] {
        assert!(seen[bits] > 0, "never {what}");
    }
}

#[test]
fn the_registers_that_are_not_modelled_read_0_and_take_writes_without_effect() {
    let mut s = console(&[]);
    for offset in [0x2100, 0x2118, 0x4016, 0x4300] {
        s.bus.write(offset, 0xFF);
        assert_eq!(s.bus.read(offset), 0, "{offset:04X}");
    }
    assert!(s.bus.wram.iter().all(|b| *b == 0));
}

#[test]
fn a_dma_takes_8_cycles_8_per_channel_and_8_per_byte_and_0_bytes_is_64_kb() {
    let mut s = console(&[]);
    s.bus.write(0x00_4305, 0x10); // channel 0: 16 bytes
    s.bus.write(0x00_4335, 0x00); // channel 3: 512 bytes
    s.bus.write(0x00_4336, 0x02);
    let before = s.bus.master;
    s.bus.write(0x00_420B, 0b1001);
    let cycles = i64::from(FAST) + 8 + (8 + 8 * 16) + (8 + 8 * 512);
    assert_eq!(s.bus.master - before, cycles + 40 * ((before % LINE + cycles) / (LINE - 40)));
    // the counts are used up: channel 0 again moves 64 KB, through many lines and their refreshes
    let before = s.bus.master;
    s.bus.write(0x00_420B, 1);
    let cycles = i64::from(FAST) + 8 + 8 + 8 * 0x1_0000;
    assert_eq!(s.bus.master - before, cycles + 40 * ((before % LINE + cycles) / (LINE - 40)));
    // no channel: nothing
    let before = s.bus.master;
    s.bus.write(0x00_420B, 0);
    assert_eq!(s.bus.master - before, i64::from(FAST));
}

#[test]
fn the_divider_gives_quotient_and_remainder_and_by_0_all_ones_and_the_dividend() {
    let mut s = console(&[]);
    let mut divide = |dividend: u16, divisor: u8| {
        let [low, high] = dividend.to_le_bytes();
        s.bus.write(0x00_4204, low);
        s.bus.write(0x00_4205, high);
        s.bus.write(0x00_4206, divisor);
        let word = |s: &mut Snes, at: u32| u16::from_le_bytes([s.bus.read(at), s.bus.read(at + 1)]);
        (word(&mut s, 0x00_4214), word(&mut s, 0x00_4216))
    };
    assert_eq!(divide(1000, 7), (142, 6));
    assert_eq!(divide(0xFFFF, 0xFF), (0x101, 0));
    assert_eq!(divide(5, 9), (0, 5));
    assert_eq!(divide(1234, 0), (0xFFFF, 1234));
}
