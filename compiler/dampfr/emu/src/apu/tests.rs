use super::*;

/// Master cycles per SPC700 cycle, about 21.
const SPC: i64 = 21;

/// Uploads the program to $0200 as the kit does (lib/snes/sfx.c) and jumps to it.
fn boot(program: &[u8]) -> Apu {
    let mut apu = Apu::default();
    assert_eq!(apu.cpu_read(0, 0), 0xAA);
    for (port, value) in [(1, 1), (2, 0x00), (3, 0x02), (0, 0xCC)] {
        apu.cpu_write(port, value, 0);
    }
    for (i, byte) in program.iter().enumerate() {
        apu.cpu_write(1, *byte, 0);
        apu.cpu_write(0, i as u8, 0);
        assert_eq!(apu.cpu_read(0, 0), i as u8);
    }
    for (port, value) in [(2, 0x00), (3, 0x02), (1, 0), (0, program.len() as u8 + 2)] {
        apu.cpu_write(port, value, 0);
    }
    apu
}

#[test]
fn timer_zero_counts_at_its_target() {
    let mut apu = boot(&[
        0x8F, 0x10, 0xFA, // mov $FA,#16: timer 0 every 16 steps of 128 cycles
        0x8F, 0x01, 0xF1, // mov $F1,#1: timer 0 on, the boot ROM off
        0xE4, 0xFD, //       loop: mov a,$FD
        0xF0, 0xFC, //             beq loop
        0xC4, 0xF4, //       mov $F4,a: the count to port 0
        0x2F, 0xFE, //       bra *
    ]);
    let kick = 14 + 2;
    // 2,048 cycles to the first count: still the kick's echo before, the count after
    assert_eq!(apu.cpu_read(0, 1900 * SPC), kick);
    assert_eq!(apu.cpu_read(0, 2200 * SPC), 1);
    assert_eq!(apu.aram()[0xFA], 0x10); // the register's write lands in the RAM too
}

#[test]
fn the_boot_code_leaves_its_registers_and_address() {
    let mut apu = boot(&[
        0x9D, //       mov x,sp
        0xD8, 0xF5, // mov $F5,x
        0xE4, 0x01, // mov a,$01: the jump address's high byte
        0xC4, 0xF6, // mov $F6,a
        0xFC, //       inc y: 1 if the boot code left Y at 0
        0xCB, 0xF7, // mov $F7,y
        0x2F, 0xFE, // bra *
    ]);
    assert_eq!(apu.cpu_read(1, 200 * SPC), 0xEF);
    assert_eq!(apu.cpu_read(2, 200 * SPC), 0x02);
    assert_eq!(apu.cpu_read(3, 200 * SPC), 0x01);
}

#[test]
fn control_clears_the_ports_from_the_cpu() {
    let mut apu = boot(&[
        0xE4, 0xF6, //       mov a,$F6: what the CPU wrote on port 2
        0xC4, 0xF5, //       mov $F5,a
        0x8F, 0x30, 0xF1, // mov $F1,#$30: clear ports 0-3 (from the CPU)
        0xE4, 0xF6, //       mov a,$F6
        0xBC, //             inc a: 1 if the port was cleared
        0xC4, 0xF7, //       mov $F7,a
        0x2F, 0xFE, //       bra *
    ]);
    apu.cpu_write(2, 0x5A, 0);
    assert_eq!(apu.cpu_read(1, 200 * SPC), 0x5A);
    assert_eq!(apu.cpu_read(3, 200 * SPC), 0x01);
}

#[test]
fn the_dsp_takes_its_address_and_data() {
    let mut apu = boot(&[
        0x8F, 0x0C, 0xF2, // mov $F2,#$0C: MVOLL
        0x8F, 0x55, 0xF3, // mov $F3,#$55
        0xE4, 0xF3, //       mov a,$F3: read back
        0xC4, 0xF5, //       mov $F5,a
        0x2F, 0xFE, //       bra *
    ]);
    assert_eq!(apu.cpu_read(1, 200 * SPC), 0x55);
    assert_eq!(apu.dsp(0x0C), 0x55);
}

#[test]
#[should_panic(expected = "boot ROM")]
fn reading_the_boot_rom_stops() {
    let mut apu = boot(&[
        0xE5, 0xC0, 0xFF, // mov a,$FFC0 with the boot ROM still mapped
        0x2F, 0xFE,
    ]);
    apu.cpu_read(0, 200 * SPC);
}

#[test]
fn the_boot_code_takes_a_block_and_jumps() {
    let mut apu = Apu::default();
    assert_eq!((apu.cpu_read(0, 0), apu.cpu_read(1, 0)), (0xAA, 0xBB));
    for (port, value) in [(2, 0x00), (3, 0x02), (1, 1), (0, 0xCC)] {
        apu.cpu_write(port, value, 0);
    }
    assert_eq!(apu.cpu_read(0, 0), 0xCC);
    for (index, byte) in [0x11, 0x22].into_iter().enumerate() {
        apu.cpu_write(1, byte, 0);
        apu.cpu_write(0, index as u8, 0);
        assert_eq!(apu.cpu_read(0, 0), index as u8);
    }
    assert_eq!(apu.aram()[0x200..0x203], [0x11, 0x22, 0]);
    apu.cpu_write(1, 0, 0);
    apu.cpu_write(0, 5, 0);
    assert!(apu.booted());
}
