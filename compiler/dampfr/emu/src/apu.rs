//! The SNES's sound side (docs/sound.md), as `dampf.emu.Apu` has it: the four ports between the CPU
//! and the SPC700, its 64 KB of audio RAM, its I/O registers and timers, the DSP's registers, and the
//! SPC700 itself in two parts.
//!
//! - Its boot code (the IPL ROM) as behaviour, not as code: Nintendo's 64 bytes are not part of the
//!   kit. It follows the transfer protocol fullsnes documents ("SNES APU Main CPU Communication
//!   Port"): $BBAA on ports 0 and 1; a block begins with its address on ports 2 and 3, a non-zero byte
//!   on port 1 and a kick on port 0, which it echoes; then byte n arrives with n on port 0 (the low 8
//!   bits), echoed; a value on port 0 that is ahead of the next index by 1 to 127 starts the next block
//!   (or, with 0 on port 1, jumps to the address). It answers at once, and jumps with the registers its
//!   code leaves: SP $EF, A, X and Y 0, the address in $00-$01.
//! - After the jump, the [`Spc700`] runs the code in the audio RAM, at 1.024 MHz against the CPU's
//!   master clock, as far as the CPU's last access to a port.
//!
//! The I/O registers at $F0-$FF: CONTROL ($F1: the three timers on or off, the ports from the CPU
//! cleared, the boot ROM mapped at $FFC0), the DSP's address and data ($F2, $F3), the ports ($F4-$F7),
//! the timers' targets ($FA-$FC) and their 4-bit counters ($FD-$FF, cleared by a read). Timers 0 and 1
//! step at 8 kHz (every 128 SPC700 cycles), timer 2 at 64 kHz (every 16); switching a timer on resets
//! it. Every write lands in the RAM too, as on the chip. A read of the boot ROM stops the emulation
//! with a panic, as Java's throws: its code is not here.
//!
//! The DSP is its registers: a write to $F3 goes to the register $F2 names. No sound is made.
//!
//! Not ported: what Java reports to the desktop's sound check (`uploadHash`, the `MessageListener`, and
//! `dampf.emu.SoundLog`), which only `dampf.emu.ExampleCheck` uses.

use crate::spc700::{Spc700, SpcBus};

const MASTER_HZ: i64 = 21_477_272;
const SPC_HZ: i64 = 1_024_000;

pub struct Apu {
    io: Io,
    spc: Spc700,
    // the boot code's state
    /// Jumped to the uploaded code.
    booted: bool,
    /// A block has begun: bytes are expected.
    in_block: bool,
    /// The block's address.
    dest: u16,
    /// The next byte's index.
    index: u8,
    /// Bytes of the block so far.
    count: u16,
    /// The master clock at the jump.
    start_master: i64,
}

/// What the SPC700 sees: the audio RAM and the registers at $F0-$FF.
struct Io {
    aram: Vec<u8>,
    dsp: [u8; 128],
    /// What the CPU wrote, the SPC700 reads at $F4-$F7.
    from_cpu: [u8; 4],
    /// What the SPC700 wrote, the CPU reads at $2140-$2143.
    to_cpu: [u8; 4],
    dsp_addr: u8,
    control: u8,
    /// SPC700 cycles, modulo 128.
    prescale: u8,
    timer_target: [u8; 3],
    timer_stage: [u16; 3],
    timer_out: [u8; 3],
}

impl Default for Apu {
    fn default() -> Self {
        Apu {
            io: Io {
                aram: vec![0; 0x1_0000],
                dsp: [0; 128],
                from_cpu: [0; 4],
                to_cpu: [0xAA, 0xBB, 0, 0],
                dsp_addr: 0,
                control: 0xB0, // after reset: the boot ROM mapped, the timers off
                prescale: 0,
                timer_target: [0; 3],
                timer_stage: [0; 3],
                timer_out: [0; 3],
            },
            spc: Spc700::new(),
            booted: false,
            in_block: false,
            dest: 0,
            index: 0,
            count: 0,
            start_master: 0,
        }
    }
}

impl Apu {
    /// The audio RAM.
    pub fn aram(&self) -> &[u8] {
        &self.io.aram
    }

    /// The DSP's register, as last written.
    pub fn dsp(&self, reg: u8) -> u8 {
        self.io.dsp[usize::from(reg & 0x7F)]
    }

    /// The boot code has jumped to uploaded code, which the SPC700 runs.
    pub fn booted(&self) -> bool {
        self.booted
    }

    /// The CPU reads port `port` (its low 2 bits) at this master clock.
    pub fn cpu_read(&mut self, port: u32, master: i64) -> u8 {
        self.catch_up(master);
        self.io.to_cpu[port as usize & 3]
    }

    /// The CPU writes port `port`.
    pub fn cpu_write(&mut self, port: u32, value: u8, master: i64) {
        self.catch_up(master);
        self.io.from_cpu[port as usize & 3] = value;
        if port & 3 == 0 && !self.booted {
            self.boot(value, master);
        }
    }

    /// The boot code's answer to a new value on port 0.
    fn boot(&mut self, p0: u8, master: i64) {
        if !self.in_block {
            if p0 == 0xCC {
                self.block(p0, master);
            }
            return;
        }
        if p0 == self.index {
            self.io.aram[usize::from(self.dest.wrapping_add(self.count))] = self.io.from_cpu[1];
            self.io.to_cpu[0] = p0;
            self.index = self.index.wrapping_add(1);
            self.count = self.count.wrapping_add(1);
            return;
        }
        if let 1..=127 = p0.wrapping_sub(self.index) {
            self.block(p0, master);
        }
        // else: a value behind the index, as while the CPU changes ports: ignored
    }

    /// A kick: the address from ports 2 and 3, the command on port 1.
    fn block(&mut self, kick: u8, master: i64) {
        let address = u16::from_le_bytes([self.io.from_cpu[2], self.io.from_cpu[3]]);
        self.io.to_cpu[0] = kick;
        if self.io.from_cpu[1] == 0 {
            self.booted = true;
            self.in_block = false;
            // the boot code jumps with jmp [$0000+x], after movw $00,ya and mov x,a with A = 0
            self.io.aram[..2].copy_from_slice(&address.to_le_bytes());
            let spc = &mut self.spc;
            spc.pc = address;
            spc.sp = 0xEF;
            (spc.a, spc.x, spc.y) = (0, 0, 0);
            spc.set_psw(0x02);
            spc.cycles = 0;
            self.start_master = master;
            return;
        }
        self.in_block = true;
        self.dest = address;
        self.index = 0;
        self.count = 0;
    }

    // ---------------------------------------------------------------- the SPC700

    /// Runs the SPC700 up to the CPU's master clock.
    fn catch_up(&mut self, master: i64) {
        if !self.booted {
            return;
        }
        let target = (master - self.start_master) * SPC_HZ / MASTER_HZ;
        while self.spc.cycles < target {
            self.spc.step(&mut self.io);
        }
    }
}

impl Io {
    /// One SPC700 cycle for the timers.
    fn tick(&mut self) {
        self.prescale = (self.prescale + 1) & 127;
        if self.prescale & 15 == 0 {
            self.timer_step(2);
            if self.prescale == 0 {
                self.timer_step(0);
                self.timer_step(1);
            }
        }
    }

    fn timer_step(&mut self, t: usize) {
        if self.control >> t & 1 == 0 {
            return;
        }
        let target = if self.timer_target[t] == 0 { 256 } else { u16::from(self.timer_target[t]) };
        self.timer_stage[t] += 1;
        if self.timer_stage[t] >= target {
            self.timer_stage[t] = 0;
            self.timer_out[t] = (self.timer_out[t] + 1) & 15;
        }
    }

    fn read_register(&mut self, address: u16) -> u8 {
        if (0xF0..=0xFF).contains(&address) {
            return match address {
                0xF2 => self.dsp_addr,
                0xF3 => self.dsp[usize::from(self.dsp_addr & 0x7F)],
                0xF4..=0xF7 => self.from_cpu[usize::from(address - 0xF4)],
                0xF8 | 0xF9 => self.aram[usize::from(address)],
                0xFD..=0xFF => std::mem::take(&mut self.timer_out[usize::from(address - 0xFD)]),
                _ => 0, // $F0, $F1, $FA-$FC are write-only
            };
        }
        if address >= 0xFFC0 && self.control & 0x80 != 0 {
            panic!("the SPC700 read ${address:04X} in the boot ROM, which dampf's emulator does not have \
                (a driver maps it out with bit 7 of CONTROL, $F1)");
        }
        self.aram[usize::from(address)]
    }

    fn write_register(&mut self, address: u16, value: u8) {
        self.aram[usize::from(address)] = value; // the RAM under the registers takes the write too
        match address {
            0xF1 => {
                for t in 0..3 {
                    if value >> t & 1 != 0 && self.control >> t & 1 == 0 {
                        self.timer_stage[t] = 0;
                        self.timer_out[t] = 0;
                    }
                }
                if value & 0x10 != 0 {
                    self.from_cpu[..2].fill(0);
                }
                if value & 0x20 != 0 {
                    self.from_cpu[2..].fill(0);
                }
                self.control = value;
            }
            0xF2 => self.dsp_addr = value,
            0xF3 => {
                if self.dsp_addr < 0x80 {
                    self.dsp[usize::from(self.dsp_addr)] = value;
                }
            }
            0xF4..=0xF7 => self.to_cpu[usize::from(address - 0xF4)] = value,
            0xFA..=0xFC => self.timer_target[usize::from(address - 0xFA)] = value,
            _ => {}
        }
    }
}

impl SpcBus for Io {
    fn read(&mut self, address: u16) -> u8 {
        self.tick();
        self.read_register(address)
    }

    fn write(&mut self, address: u16, value: u8) {
        self.tick();
        self.write_register(address, value);
    }

    fn idle(&mut self) {
        self.tick();
    }
}

/// Java's `ApuTest`: the I/O registers and timers, with small programs uploaded through the boot
/// protocol.
#[cfg(test)]
mod tests {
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
}
