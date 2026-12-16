//! The CPU's 8 x 8 multiplier: one bit of the second factor per CPU cycle, lowest first, so that code reading the
//! product too early fails here as it would on a console. Where the line lies was compared with Mesen: the
//! runtime's multiplication with one cycle less of waiting gives wrong products in both. The cases of
//! `dampf.emu.MultiplierTest`.

use dampfr_emu::{Bus, Snes};

const WRMPYA: u32 = 0x00_4202;
const WRMPYB: u32 = 0x00_4203;
const RDMPYL: u32 = 0x00_4216;

fn snes() -> Snes {
    Snes::new(vec![0; 0x2_0000])
}

fn idle(s: &mut Snes, cycles: u32) {
    for _ in 0..cycles {
        s.bus.idle();
    }
}

/// The low byte of the product, read after `cycles` CPU cycles between the write and the read.
fn low_after(a: u8, b: u8, cycles: u32) -> u8 {
    let mut s = snes();
    s.bus.write(WRMPYA, a);
    s.bus.write(WRMPYB, b);
    idle(&mut s, cycles);
    s.bus.read(RDMPYL)
}

#[test]
fn after_eight_cycles_the_product_is_there() {
    for a in [0u8, 1, 3, 0x5A, 0x80, 0xFF] {
        for b in [0u8, 1, 2, 0x7F, 0x80, 0xA5, 0xFF] {
            assert_eq!((u16::from(a) * u16::from(b)) as u8, low_after(a, b, 8), "{a} * {b}");
        }
    }
}

#[test]
fn before_that_only_the_low_bits_of_the_second_factor_have_counted() {
    for cycles in 0..8 {
        let b = 0xFFu8;
        let partial = 0xFF * (u32::from(b) & ((1 << cycles) - 1));
        assert_eq!(partial as u8, low_after(0xFF, b, cycles), "{cycles} cycles");
    }
}

#[test]
fn a_second_multiplication_starts_afresh() {
    let mut s = snes();
    s.bus.write(WRMPYA, 200);
    s.bus.write(WRMPYB, 100);
    idle(&mut s, 8);
    assert_eq!((200 * 100) as u8, s.bus.read(RDMPYL));
    assert_eq!(((200 * 100) >> 8) as u8, s.bus.read(RDMPYL + 1));
    s.bus.write(WRMPYB, 3); // the first factor stays
    idle(&mut s, 8);
    assert_eq!((600 & 0xFF) as u8, s.bus.read(RDMPYL));
    assert_eq!((600 >> 8) as u8, s.bus.read(RDMPYL + 1));
}
