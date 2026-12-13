//! The ports between the CPU and the SNES's sound side, as `dampf.emu.Apu` has them, until a
//! program starts the SPC700: the boot code's transfer protocol (fullsnes, "SNES APU Main CPU
//! Communication Port") and the audio RAM it fills. The SPC700 itself is not ported, so a jump to
//! uploaded code sets [`Apu::running`], and what the ports answer from then on is not known.

pub struct Apu {
    aram: Vec<u8>,
    /// What the CPU wrote and what it reads, at $2140-$2143.
    from_cpu: [u8; 4],
    to_cpu: [u8; 4],
    /// The block being sent: its address, and the bytes of it that have come.
    block: Option<(u16, u16)>,
    /// The boot code has jumped to uploaded code.
    pub running: bool,
}

impl Default for Apu {
    fn default() -> Self {
        Apu { aram: vec![0; 0x1_0000], from_cpu: [0; 4], to_cpu: [0xAA, 0xBB, 0, 0], block: None, running: false }
    }
}

impl Apu {
    pub fn aram(&self) -> &[u8] {
        &self.aram
    }

    pub fn cpu_read(&self, port: u32) -> u8 {
        self.to_cpu[port as usize & 3]
    }

    pub fn cpu_write(&mut self, port: u32, value: u8) {
        self.from_cpu[port as usize & 3] = value;
        if port & 3 == 0 && !self.running {
            self.boot(value);
        }
    }

    /// The boot code's answer to a new value on port 0.
    fn boot(&mut self, kick: u8) {
        let Some((start, count)) = self.block else {
            if kick == 0xCC {
                self.begin(kick);
            }
            return;
        };
        match kick.wrapping_sub(count as u8) {
            0 => {
                self.aram[usize::from(start.wrapping_add(count))] = self.from_cpu[1];
                self.to_cpu[0] = kick;
                self.block = Some((start, count.wrapping_add(1)));
            }
            1..=127 => self.begin(kick),
            _ => {} // a value behind the index, as while the CPU changes ports: ignored
        }
    }

    /// A kick: the address from ports 2 and 3, the command on port 1.
    fn begin(&mut self, kick: u8) {
        let address = u16::from_le_bytes([self.from_cpu[2], self.from_cpu[3]]);
        self.to_cpu[0] = kick;
        if self.from_cpu[1] == 0 {
            self.running = true;
        } else {
            self.block = Some((address, 0));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_boot_code_takes_a_block_and_jumps() {
        let mut apu = Apu::default();
        assert_eq!((apu.cpu_read(0), apu.cpu_read(1)), (0xAA, 0xBB));
        for (port, value) in [(2, 0x00), (3, 0x02), (1, 1), (0, 0xCC)] {
            apu.cpu_write(port, value);
        }
        assert_eq!(apu.cpu_read(0), 0xCC);
        for (index, byte) in [0x11, 0x22].into_iter().enumerate() {
            apu.cpu_write(1, byte);
            apu.cpu_write(0, index as u8);
            assert_eq!(apu.cpu_read(0), index as u8);
        }
        assert_eq!(apu.aram()[0x200..0x203], [0x11, 0x22, 0]);
        apu.cpu_write(1, 0);
        apu.cpu_write(0, 5);
        assert!(apu.running);
    }
}
