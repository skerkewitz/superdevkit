//! Just enough of a Super Nintendo to run dampf's programs. Port of `dampf.emu.Snes`, whose
//! documentation says what is modelled: the 65816, a LoROM cartridge (dampf's emulator also maps HiROM; this one
//! does not, ADR-6HBXCFGN), 128 KB of WRAM with
//! its mirrors, the bus's timing in master cycles, the picture's timing with its interrupts, the
//! multiplier and divider, of DMA the time it takes, and the sound side ([`Apu`]: the ports, the boot
//! code, the SPC700 and its timers, the DSP's registers). No picture and no sound is made.

use crate::apu::Apu;
use crate::bus::{Bus, master_cycles};
use crate::cpu::Cpu65816;

/// NTSC: master cycles per scanline, of which the CPU loses 40 to DRAM refresh.
const LINE: i64 = 1364;
const REFRESH: i64 = 40;
/// HVBJOY's horizontal blank, bit 6: from dot 274 of a line to dot 1 of the next (fullsnes).
const HBLANK_FROM: i64 = 4 * 274;
const HBLANK_TO: i64 = 4;
const LINES: u32 = 262;
const VBLANK_FIRST_LINE: u32 = 225;
/// The native-mode vectors, and those of emulation mode.
const NMI_VECTOR: [u16; 2] = [0xFFEA, 0xFFFA];
const IRQ_VECTOR: [u16; 2] = [0xFFEE, 0xFFFE];

/// Why a run ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    /// The caller stopped it, or the program wrote $21FB (`run` only).
    Done,
    /// The master clock passed the limit.
    Limit,
}

/// The console: the CPU and what it is connected to.
pub struct Snes {
    pub cpu: Cpu65816,
    pub bus: SnesBus,
}

impl Snes {
    pub fn new(rom: Vec<u8>) -> Snes {
        Snes { cpu: Cpu65816::new(), bus: SnesBus::new(rom) }
    }

    /// Runs on from the current state, without a reset or interrupts, until the master clock passes
    /// `limit` or `stop` says so before an instruction, which then does not run. For single
    /// functions, as the check of an assembly function against its C body runs them.
    pub fn resume(&mut self, limit: i64, mut stop: impl FnMut(&Cpu65816) -> bool) -> Stop {
        while self.bus.master < limit {
            if stop(&self.cpu) {
                return Stop::Done;
            }
            self.cpu.step(&mut self.bus);
        }
        Stop::Limit
    }

    /// Resets and runs, with interrupts, until the program writes $21FB.
    pub fn run(&mut self, limit: i64) -> Stop {
        self.run_with(limit, |_, _| {})
    }

    /// [`Snes::run`] with a hook called before every instruction, after an interrupt's entry: the
    /// first instruction of a handler is seen with the CPU already in it. The hook sees the
    /// instruction's address in `cpu.pbr` and `cpu.pc`, and the console's state, such as the line
    /// ([`SnesBus::scanline`]). As `Snes.run(limit, steps)` in dampf's emulator. The hook may take
    /// an interrupt itself ([`Cpu65816::interrupt`]), as the check of what an interrupt may touch
    /// does: the instruction that runs then is the handler's first.
    pub fn run_with(&mut self, limit: i64, mut before: impl FnMut(&mut Cpu65816, &mut SnesBus)) -> Stop {
        self.cpu.reset(&mut self.bus);
        while !self.bus.done {
            if self.bus.master >= limit {
                return Stop::Limit;
            }
            let mode = usize::from(self.cpu.e);
            if self.bus.nmi_pending {
                self.bus.nmi_pending = false;
                self.cpu.interrupt(&mut self.bus, NMI_VECTOR[mode]);
            } else if self.bus.irq_flag && !self.cpu.i {
                self.cpu.interrupt(&mut self.bus, IRQ_VECTOR[mode]);
            }
            before(&mut self.cpu, &mut self.bus);
            self.cpu.step(&mut self.bus);
        }
        Stop::Done
    }
}

pub struct SnesBus {
    rom: Vec<u8>,
    /// Bank $7E, then $7F.
    pub wram: Vec<u8>,
    /// The cartridge's save RAM, as the LoROM header announces it (empty without), at $70:0000.
    sram: Vec<u8>,
    pub apu: Apu,
    /// The program wrote $21FB.
    done: bool,
    fast_rom: bool,
    /// Master cycles since power-on.
    pub master: i64,

    // the picture's timing: the line the PPU is at, the counter latched by SLHV
    line_clock: i64,
    scanline: u32,
    /// The vertical blanks begun since power-on.
    vblanks: u64,
    latched_line: u32,
    opvct_high: bool,
    auto_joypad: bool,

    // the interrupts: NMITIMEN's NMI bit and timer mode (0 off, 1 H, 2 V, 3 HV), the timers'
    // positions, RDNMI's and TIMEUP's flags, and an NMI the CPU has still to take
    nmi_enabled: bool,
    timer_mode: u8,
    htime: u32,
    vtime: u32,
    nmi_flag: bool,
    irq_flag: bool,
    /// The vertical timer's condition, V = VTIME: the IRQ comes when it becomes true.
    v_match: bool,
    nmi_pending: bool,
    /// The joypads, in the SNES's bit layout ($4218 is pad 1).
    pub pads: [u16; 2],
    /// The DMA channels' byte counts, DASn ($43n5/$43n6): 0 is 64 KB.
    das: [u16; 8],

    // the CPU's multiplier and divider ($4202-$4206 -> $4214-$4217). The multiplier adds one bit of
    // its second factor per CPU cycle, lowest first, so a read before the 8th cycle gets a partial
    // product, as on the hardware; the divider's results have no delay
    cpu_cycle: i64,
    mul_a: u8,
    dividend: u16,
    quotient: u16,
    product: u16,
    mul_clock: i64,
    mul_steps: u32,
    mul_bits: u8,
    mul_shift: u16,
}

impl SnesBus {
    fn new(rom: Vec<u8>) -> SnesBus {
        SnesBus {
            wram: vec![0; 0x2_0000],
            sram: vec![0; sram_size(&rom)],
            rom,
            apu: Apu::default(),
            done: false,
            fast_rom: false,
            master: 0,
            line_clock: 0,
            scanline: 0,
            vblanks: 0,
            latched_line: 0,
            opvct_high: false,
            auto_joypad: false,
            nmi_enabled: false,
            timer_mode: 0,
            htime: 0x1FF,
            vtime: 0x1FF,
            nmi_flag: false,
            irq_flag: false,
            v_match: false,
            nmi_pending: false,
            pads: [0; 2],
            das: [0; 8],
            cpu_cycle: 0,
            mul_a: 0xFF,
            dividend: 0xFFFF,
            quotient: 0,
            product: 0,
            mul_clock: 0,
            mul_steps: 0,
            mul_bits: 0,
            mul_shift: 0,
        }
    }

    /// The line the picture is at, 0..261.
    pub fn scanline(&self) -> u32 {
        self.scanline
    }

    /// How many vertical blanks have begun since power-on.
    pub fn vblanks(&self) -> u64 {
        self.vblanks
    }

    /// The cartridge's save RAM: empty when the header announces none.
    pub fn sram(&self) -> &[u8] {
        &self.sram
    }

    /// A byte of the address space as the CPU sees it, without time passing or side effects: the I/O
    /// registers and open bus read as 0.
    pub fn peek(&self, address: u32) -> u8 {
        self.memory(address).unwrap_or(0)
    }

    /// The memory at `address`: WRAM, save RAM or ROM, as LoROM maps them (ADR-6HBXCFGN), 0 for open bus;
    /// `None` for the I/O registers of banks $00-$3F and $80-$BF.
    fn memory(&self, address: u32) -> Option<u8> {
        let (bank, offset) = (address >> 16 & 0xFF, address & 0xFFFF);
        if bank == 0x7E || bank == 0x7F {
            return Some(self.wram[(bank - 0x7E) as usize * 0x1_0000 + offset as usize]);
        }
        if let Some(s) = self.sram_index(bank, offset) {
            return Some(self.sram[s]);
        }
        if offset >= 0x8000 {
            return Some(self.rom[((bank & 0x7F) << 15 | offset & 0x7FFF) as usize % self.rom.len()]);
        }
        match offset {
            _ if bank & 0x40 != 0 => Some(0), // open bus, not modelled
            0..0x2000 => Some(self.wram[offset as usize]),
            _ => None,
        }
    }

    /// The index into the save RAM for an address of banks $70-$7D (and $F0-$FD), below $8000.
    fn sram_index(&self, bank: u32, offset: u32) -> Option<usize> {
        let b = bank & 0x7F;
        let there = !self.sram.is_empty() && (0x70..=0x7D).contains(&b) && offset < 0x8000;
        there.then(|| ((b - 0x70) << 15 | offset) as usize % self.sram.len())
    }

    // ---------------------------------------------------------------- time

    fn tick(&mut self, cycles: i64) {
        let before = self.line_clock;
        self.master += cycles;
        self.line_clock += cycles;
        let dot = 4 * i64::from(self.htime);
        if self.horizontal_timer() && before < dot && self.line_clock >= dot {
            self.irq_flag = true;
        }
        if self.line_clock >= LINE - REFRESH {
            self.master += REFRESH;
            self.line_clock -= LINE - REFRESH;
            self.scanline = (self.scanline + 1) % LINES;
            if self.scanline == VBLANK_FIRST_LINE {
                self.vblanks += 1;
                self.nmi_flag = true;
                self.nmi_pending |= self.nmi_enabled;
            } else if self.scanline == 0 {
                self.nmi_flag = false;
            }
            if self.horizontal_timer() && dot <= self.line_clock {
                self.irq_flag = true;
            }
            self.vertical_timer();
        }
    }

    /// Whether the IRQ comes at dot HTIME of this line.
    fn horizontal_timer(&self) -> bool {
        self.timer_mode == 1 || self.timer_mode == 3 && self.scanline == self.vtime
    }

    /// The vertical timer alone: its condition V = VTIME holds for the whole line, and the IRQ comes
    /// when it becomes true, at the start of the line or at a write of VTIME or NMITIMEN that makes
    /// it true in the middle of one (as in Mesen).
    fn vertical_timer(&mut self) {
        let matches = self.timer_mode == 2 && self.scanline == self.vtime;
        self.irq_flag |= matches && !self.v_match;
        self.v_match = matches;
    }

    /// The time of a general DMA on the channels set in `channels`; their counts end at 0.
    fn dma(&mut self, channels: u8) {
        if channels == 0 {
            return;
        }
        let mut cycles = 8;
        for (ch, das) in self.das.iter_mut().enumerate() {
            if channels >> ch & 1 != 0 {
                cycles += 8 + 8 * if *das == 0 { 0x1_0000 } else { i64::from(*das) };
                *das = 0;
            }
        }
        while cycles > 0 {
            let c = cycles.min(64);
            self.tick(c);
            cycles -= c;
        }
    }

    // ---------------------------------------------------------------- the I/O registers

    /// Runs the multiplier up to the CPU cycle before this one: a read sees the cycles before its own.
    fn run_multiplier(&mut self) {
        while self.mul_steps > 0 && self.mul_clock < self.cpu_cycle - 1 {
            self.mul_clock += 1;
            self.mul_steps -= 1;
            if self.mul_bits & 1 != 0 {
                self.product = self.product.wrapping_add(self.mul_shift);
            }
            self.mul_bits >>= 1;
            self.mul_shift <<= 1;
        }
    }

    fn read_io(&mut self, offset: u32) -> u8 {
        let vblank = self.scanline >= VBLANK_FIRST_LINE;
        match offset {
            0x2140..=0x217F => self.apu.cpu_read(offset, self.master),
            0x2137 => {
                self.latched_line = self.scanline; // SLHV: latch the counters
                0
            }
            0x213D => {
                let v = if self.opvct_high { self.latched_line >> 8 } else { self.latched_line };
                self.opvct_high = !self.opvct_high;
                v as u8
            }
            0x213F => {
                self.opvct_high = false; // STAT78: the byte order starts again
                0
            }
            0x4210 => {
                let v = flag(self.nmi_flag, 0x80) | 0x02; // RDNMI: the flag, and the CPU's version 2
                self.nmi_flag = false;
                v
            }
            0x4211 => {
                let v = flag(self.irq_flag, 0x80); // TIMEUP: reading it ends the IRQ
                self.irq_flag = false;
                v
            }
            0x4212 => {
                let hblank = self.line_clock >= HBLANK_FROM || self.line_clock < HBLANK_TO;
                let reading_pads = self.auto_joypad && vblank && self.scanline < VBLANK_FIRST_LINE + 3;
                flag(vblank, 0x80) | flag(hblank, 0x40) | flag(reading_pads, 1)
            }
            0x4214 | 0x4215 => self.quotient.to_le_bytes()[offset as usize & 1],
            0x4216 | 0x4217 => {
                self.run_multiplier();
                self.product.to_le_bytes()[offset as usize & 1]
            }
            0x4218..=0x421B => self.pads[(offset as usize - 0x4218) / 2].to_le_bytes()[offset as usize & 1],
            _ => 0,
        }
    }

    fn write_io(&mut self, offset: u32, value: u8) {
        let low = u32::from(value);
        match offset {
            0x2140..=0x217F => self.apu.cpu_write(offset, value, self.master),
            0x21FB => self.done = true,
            0x4300..=0x437F => {
                let das = &mut self.das[(offset >> 4) as usize & 7];
                match offset & 0xF {
                    5 => *das = *das & 0xFF00 | u16::from(value),
                    6 => *das = *das & 0x00FF | u16::from(value) << 8,
                    _ => {}
                }
            }
            0x420B => self.dma(value),
            0x420D => self.fast_rom = value & 1 != 0,
            0x4200 => {
                self.auto_joypad = value & 1 != 0;
                let was = self.nmi_enabled;
                self.nmi_enabled = value & 0x80 != 0;
                self.nmi_pending |= self.nmi_enabled && !was && self.nmi_flag;
                self.timer_mode = value >> 4 & 3;
                if self.timer_mode == 0 {
                    self.irq_flag = false;
                }
                self.vertical_timer();
            }
            0x4207 => self.htime = self.htime & 0x100 | low,
            0x4208 => self.htime = self.htime & 0xFF | (low & 1) << 8,
            0x4209 => {
                self.vtime = self.vtime & 0x100 | low;
                self.vertical_timer();
            }
            0x420A => {
                self.vtime = self.vtime & 0xFF | (low & 1) << 8;
                self.vertical_timer();
            }
            0x4202 => self.mul_a = value,
            0x4203 => {
                self.product = 0;
                self.mul_steps = 8;
                self.mul_bits = value;
                self.mul_shift = u16::from(self.mul_a);
                self.mul_clock = self.cpu_cycle;
                self.quotient = u16::from(value); // the hardware leaves the second factor there
            }
            0x4204 => self.dividend = self.dividend & 0xFF00 | u16::from(value),
            0x4205 => self.dividend = self.dividend & 0x00FF | u16::from(value) << 8,
            0x4206 => {
                self.mul_steps = 0;
                let divisor = u16::from(value);
                self.quotient = self.dividend.checked_div(divisor).unwrap_or(0xFFFF);
                self.product = self.dividend.checked_rem(divisor).unwrap_or(self.dividend);
            }
            _ => {} // PPU and other registers: not modelled
        }
    }
}

impl Bus for SnesBus {
    fn read(&mut self, address: u32) -> u8 {
        self.cpu_cycle += 1;
        self.tick(i64::from(self.speed(address)));
        match self.memory(address) {
            Some(value) => value,
            None => self.read_io(address & 0xFFFF),
        }
    }

    fn write(&mut self, address: u32, value: u8) {
        self.cpu_cycle += 1;
        self.tick(i64::from(self.speed(address)));
        let (bank, offset) = (address >> 16, address & 0xFFFF);
        if bank == 0x7E || bank == 0x7F {
            self.wram[(address - 0x7E_0000) as usize] = value;
        } else if let Some(s) = self.sram_index(bank, offset) {
            self.sram[s] = value;
        } else if bank & 0x40 != 0 {
            // ROM
        } else if offset < 0x2000 {
            self.wram[offset as usize] = value;
        } else {
            self.write_io(offset, value);
        }
    }

    fn idle(&mut self) {
        self.cpu_cycle += 1;
        self.tick(i64::from(master_cycles::IO));
    }

    fn speed(&self, address: u32) -> u32 {
        master_cycles::speed(address, self.fast_rom)
    }
}

fn flag(set: bool, bit: u8) -> u8 {
    if set { bit } else { 0 }
}

/// The save RAM a LoROM header announces: a cartridge type with RAM ($02: ROM, RAM and battery,
/// or $01) and the RAM size as 2^n KB at $FFD8; 0 bytes otherwise.
fn sram_size(rom: &[u8]) -> usize {
    if rom.len() < 0x8000 {
        return 0;
    }
    match (rom[0x7FD6], rom[0x7FD8]) {
        (0x01 | 0x02, size @ 1..=5) => 1024 << size,
        _ => 0,
    }
}
