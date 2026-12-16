//! The interrupts of the console ([`Snes::run_with`], [`dampfr_emu::Cpu65816::interrupt`]): the NMI at the start
//! of the vertical blank, the timer IRQ at its line or dot, the flags RDNMI and TIMEUP, the I flag, the 8 cycles of
//! the entry and the depth the measurements use. The cases of `dampf.emu.InterruptTest`, on the same ROMs: a few
//! hand-assembled instructions, a main loop that sets NMITIMEN, HTIME and VTIME, an NMI and an IRQ handler that
//! count. The same ROMs' behaviour in Mesen is what the execution test `exec/interrupts.c` compares.

use dampfr_emu::{Bus, Snes};

const NMI_HANDLER: u32 = 0x8100;
const IRQ_HANDLER: u32 = 0x8200;
/// Master cycles of a frame: 262 lines of 1364.
const FRAME: i64 = 262 * 1364;

/// A LoROM image: main code at $8000 that sets VTIME, HTIME and NMITIMEN, clears I unless `sei`, and loops; an
/// NMI handler that reads RDNMI and counts at $0100; an IRQ handler that counts at $0102 and reads TIMEUP if `ack`.
fn rom(nmitimen: u8, vtime: u16, htime: u16, ack: bool, sei: bool) -> Snes {
    let [vlow, vhigh] = vtime.to_le_bytes();
    let [hlow, hhigh] = htime.to_le_bytes();
    let main = [
        0x18, 0xFB, // clc, xce: native mode
        0xC2, 0x30, // rep #$30
        0xA2, 0xFF, 0x1F, 0x9A, // ldx #$1FFF, txs
        0xE2, 0x20, // sep #$20
        0xA9, vlow, 0x8F, 0x09, 0x42, 0x00, // lda #, sta f:$004209
        0xA9, vhigh, 0x8F, 0x0A, 0x42, 0x00,
        0xA9, hlow, 0x8F, 0x07, 0x42, 0x00,
        0xA9, hhigh, 0x8F, 0x08, 0x42, 0x00,
        0xA9, nmitimen, 0x8F, 0x00, 0x42, 0x00,
        0xC2, 0x20, // rep #$20
        if sei { 0xEA } else { 0x58 }, // cli (or nop)
        0x1A, 0x80, 0xFD, // loop: inc a, bra loop
    ];
    let nmi = [0xE2, 0x20, 0xAF, 0x10, 0x42, 0x00, 0xC2, 0x20, 0xEE, 0x00, 0x01, 0x40];
    let irq: &[u8] = if ack {
        &[0xE2, 0x20, 0xAF, 0x11, 0x42, 0x00, 0xC2, 0x20, 0xEE, 0x02, 0x01, 0x40]
    } else {
        &[0xEE, 0x02, 0x01, 0x40]
    };
    let mut rom = vec![0u8; 0x8000];
    let mut put = |address: u32, bytes: &[u8]| {
        let at = (address - 0x8000) as usize;
        rom[at..at + bytes.len()].copy_from_slice(bytes);
    };
    put(0x8000, &main);
    put(NMI_HANDLER, &nmi);
    put(IRQ_HANDLER, irq);
    put(0xFFEA, &(NMI_HANDLER as u16).to_le_bytes());
    put(0xFFEE, &(IRQ_HANDLER as u16).to_le_bytes());
    put(0xFFFC, &[0x00, 0x80]);
    Snes::new(rom)
}

fn word(s: &Snes, address: usize) -> u16 {
    u16::from_le_bytes([s.bus.wram[address], s.bus.wram[address + 1]])
}

/// Runs `frames` frames; returns the line at each entry into `handler`.
fn lines_at(s: &mut Snes, handler: u32, frames: i64) -> Vec<u32> {
    let mut lines = Vec::new();
    s.run_with(frames * FRAME, |cpu, bus| {
        if u32::from(cpu.pbr) << 16 | u32::from(cpu.pc) == handler {
            lines.push(bus.scanline());
        }
    });
    lines
}

/// Runs the first frame's lines, then idles until the line is `line`.
fn at_line(s: &mut Snes, line: u32) {
    s.run(FRAME); // ends somewhere in the first frame's lines
    while s.bus.scanline() != line {
        s.bus.idle();
    }
}

#[test]
fn the_nmi_comes_once_per_frame_at_the_start_of_the_vertical_blank() {
    let mut s = rom(0x80, 0x1FF, 0x1FF, true, false);
    let lines = lines_at(&mut s, NMI_HANDLER, 10);
    assert_eq!(s.bus.vblanks(), lines.len() as u64);
    assert!(lines.len() >= 9, "NMIs: {}", lines.len());
    assert!(lines.iter().all(|&l| l == 225), "{lines:?}");
    assert_eq!(lines.len(), usize::from(word(&s, 0x100)));
    assert_eq!(0, word(&s, 0x102), "no IRQ without a timer");
}

#[test]
fn without_its_bit_there_is_no_nmi_but_rdnmi_still_tells_the_vertical_blank() {
    let mut s = rom(0x00, 0x1FF, 0x1FF, true, false);
    assert_eq!(Vec::<u32>::new(), lines_at(&mut s, NMI_HANDLER, 3));
    // the flag is set at line 225 and cleared by reading it
    let mut s = rom(0x00, 0x1FF, 0x1FF, true, true);
    at_line(&mut s, 230);
    assert_eq!(0x80, s.bus.read(0x00_4210) & 0x80);
    assert_eq!(0, s.bus.read(0x00_4210) & 0x80);
}

#[test]
fn the_vertical_timer_fires_at_the_start_of_its_line_once_per_frame() {
    let mut s = rom(0x20, 100, 0x1FF, true, false);
    let lines = lines_at(&mut s, IRQ_HANDLER, 10);
    assert!(lines.len() >= 9, "IRQs: {}", lines.len());
    assert!(lines.iter().all(|&l| l == 100), "{lines:?}");
    assert_eq!(lines.len(), usize::from(word(&s, 0x102)));
    assert_eq!(0, word(&s, 0x100), "no NMI without its bit");
}

#[test]
fn a_write_that_makes_the_line_vtime_fires_at_once() {
    let mut s = rom(0x00, 0x1FF, 0x1FF, true, true);
    at_line(&mut s, 100);
    s.bus.write(0x00_4200, 0x20); // the vertical timer, VTIME still $1FF
    assert_eq!(0, s.bus.read(0x00_4211));
    s.bus.write(0x00_4209, 100);
    s.bus.write(0x00_420A, 0);
    assert_eq!(0x80, s.bus.read(0x00_4211), "V = VTIME from the middle of the line");
    s.bus.write(0x00_4209, 101);
    s.bus.write(0x00_4209, 100);
    assert_eq!(0x80, s.bus.read(0x00_4211), "again, after it was false");
    s.bus.write(0x00_4209, 120);
    assert_eq!(0, s.bus.read(0x00_4211));
}

#[test]
fn the_irq_stays_until_timeup_is_read() {
    let mut s = rom(0x20, 100, 0x1FF, false, false);
    let lines = lines_at(&mut s, IRQ_HANDLER, 2);
    assert!(lines.len() > 100, "a handler that does not read TIMEUP runs again at once: {}", lines.len());
}

#[test]
fn the_i_flag_holds_the_irq_back() {
    let mut s = rom(0x20, 100, 0x1FF, true, true);
    assert_eq!(Vec::<u32>::new(), lines_at(&mut s, IRQ_HANDLER, 3));
    assert_eq!(0x80, s.bus.read(0x00_4211), "TIMEUP is set all the same");
    assert_eq!(0, s.bus.read(0x00_4211), "and cleared by the read");
}

#[test]
fn the_horizontal_timer_fires_on_every_line_at_its_dot() {
    let mut s = rom(0x10, 0x1FF, 200, true, false);
    let lines = lines_at(&mut s, IRQ_HANDLER, 3);
    assert!((3 * 262 - 2..=3 * 262 + 1).contains(&lines.len()), "IRQs in 3 frames: {}", lines.len());
    let mut both = rom(0x30, 50, 200, true, false);
    let once = lines_at(&mut both, IRQ_HANDLER, 5);
    assert!((4..=5).contains(&once.len()), "H and V: once a frame, {}", once.len());
    assert!(once.iter().all(|&l| l == 50), "{once:?}");
}

#[test]
fn the_entry_takes_eight_cycles_pushes_pbr_pc_and_p_and_sets_i() {
    let mut s = rom(0x80, 0x1FF, 0x1FF, true, false);
    let mut seen = None;
    s.run_with(2 * FRAME, |cpu, bus| {
        if u32::from(cpu.pbr) << 16 | u32::from(cpu.pc) == NMI_HANDLER && seen.is_none() {
            // the stack: P, then PC (low, high), then PBR
            let s = u32::from(cpu.s);
            let pushed = u32::from_le_bytes([bus.peek(s + 2), bus.peek(s + 3), bus.peek(s + 4), 0]);
            seen = Some((cpu.cycles - cpu.interrupt_start, cpu.i, cpu.depth, pushed));
        }
    });
    let (cycles, i, depth, pushed) = seen.expect("an NMI");
    assert_eq!(8, cycles, "cycles of the entry");
    assert!(i, "I is set");
    assert_eq!(1, depth, "depth inside the handler");
    let lp = 0x8000 + 43;
    assert!(pushed == lp || pushed == lp + 1, "the return address is in the loop: {pushed:X}");
    assert_eq!(0, s.cpu.depth, "the RTI left it");
}

#[test]
fn the_cycles_inside_interrupts_are_counted_apart() {
    let mut s = rom(0x30, 50, 200, true, false);
    s.run(3 * FRAME);
    assert!(s.cpu.interrupts >= 2);
    assert_eq!(0, s.cpu.depth);
    // each IRQ: the entry (8), the handler's SEP 3, LDA long 5, REP 3, INC abs 8 (16 bits), RTI 7
    assert_eq!(s.cpu.interrupts * (8 + 3 + 5 + 3 + 8 + 7), s.cpu.cycles_above[0], "cycles inside the interrupts");
}
