//! The Rust converter against the Java's: the WAVs of the Java test `SfxTest` (made the same way, sample
//! for sample) must give the bytes the Java converter gave, which are checked in under
//! cli/src/test/resources/superdevkit/sfx/golden. A change to the conversion fails here as it does there.

use std::path::Path;

use superdevkit_sfx::conversion::{self, Settings};
use superdevkit_sfx::wav;

struct Case {
    name: &'static str,
    rate: u32,
    channels: u16,
    bits: u16,
    is_float: bool,
    frames: i64,
    to_rate: i32,
    treble: f64,
    gain: f64,
    trim: bool,
}

/// SfxTest.CASES
const CASES: [Case; 6] = [
    Case { name: "pcm16_44k", rate: 44100, channels: 1, bits: 16, is_float: false, frames: 9000, to_rate: 16000, treble: 6.0, gain: 0.0, trim: true },
    Case { name: "pcm24_22k_stereo", rate: 22050, channels: 2, bits: 24, is_float: false, frames: 5000, to_rate: 11000, treble: 9.0, gain: 2.5, trim: true },
    Case { name: "float_48k", rate: 48000, channels: 1, bits: 32, is_float: true, frames: 6000, to_rate: 32000, treble: 0.0, gain: -3.0, trim: false },
    Case { name: "pcm8_8k_up", rate: 8000, channels: 1, bits: 8, is_float: false, frames: 1200, to_rate: 16000, treble: 18.0, gain: 12.0, trim: true },
    Case { name: "pcm16_32k_same", rate: 32000, channels: 1, bits: 16, is_float: false, frames: 3000, to_rate: 32000, treble: 3.0, gain: 0.0, trim: false },
    Case { name: "pcm32_96k_stereo_low", rate: 96000, channels: 2, bits: 32, is_float: false, frames: 20000, to_rate: 2000, treble: 0.0, gain: -18.0, trim: true },
];

fn le(out: &mut Vec<u8>, v: i64, n: usize) {
    for k in 0..n {
        out.push((v >> (8 * k)) as u8);
    }
}

/// SfxTest.makeWav: a square wave sweeping down, noise from a fixed LCG, an envelope, silence at both ends.
fn make_wav(c: &Case) -> Vec<u8> {
    let bytes = usize::from(c.bits / 8);
    let mut data = Vec::new();
    let mut seed: i64 = 12345;
    let lead = c.frames / 10;
    for i in 0..c.frames {
        let env = if i < lead || i >= c.frames - lead { 0 } else { (i - lead).min(c.frames - lead - i) };
        let env = (env * 64).min(65535);
        let period = 20 + i * 200 / c.frames;
        let square: i64 = if (i / period) % 2 == 0 { 20000 } else { -20000 };
        seed = (seed.wrapping_mul(1103515245).wrapping_add(12345)) & 0x7FFF_FFFF;
        let noise = ((seed >> 16) as i32 % 8000 - 4000) as i64;
        for ch in 0..c.channels {
            // Java's long division rounds towards zero, as Rust's does
            let v16 = (square + if ch == 0 { noise } else { -noise }) * env / 65536;
            if c.is_float {
                let bits = ((v16 as f64 / 32768.0) as f32).to_bits();
                le(&mut data, i64::from(bits), 4);
            } else {
                let v = match c.bits {
                    8 => (v16 >> 8) + 128,
                    16 => v16,
                    24 => v16 * 256 + (i & 255),
                    _ => v16 * 65536 + ((i * 77) & 0xFFFF),
                };
                le(&mut data, v, bytes);
            }
        }
    }
    let mut f = b"RIFF".to_vec();
    le(&mut f, 4 + 8 + 16 + 8 + data.len() as i64, 4);
    f.extend_from_slice(b"WAVEfmt ");
    le(&mut f, 16, 4);
    le(&mut f, if c.is_float { 3 } else { 1 }, 2);
    le(&mut f, i64::from(c.channels), 2);
    le(&mut f, i64::from(c.rate), 4);
    le(&mut f, i64::from(c.rate) * i64::from(c.channels) * bytes as i64, 4);
    le(&mut f, i64::from(c.channels) * bytes as i64, 2);
    le(&mut f, i64::from(c.bits), 2);
    f.extend_from_slice(b"data");
    le(&mut f, data.len() as i64, 4);
    f.extend_from_slice(&data);
    f
}

#[test]
fn the_converter_gives_the_bytes_the_java_gave() {
    let golden = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../cli/src/test/resources/superdevkit/sfx/golden");
    let mut differ = Vec::new();
    for c in &CASES {
        let w = wav::read(&make_wav(c)).unwrap();
        let settings = Settings {
            rate: c.to_rate,
            // Java's Math.round: half up
            treble_half_db: (c.treble * 2.0 + 0.5).floor() as i32,
            gain_half_db: (c.gain * 2.0 + 0.5).floor() as i32,
            trim: c.trim,
        };
        let brr = conversion::convert(&w, &settings).brr;
        let expected = std::fs::read(golden.join(format!("{}.brr", c.name))).unwrap();
        if brr != expected {
            differ.push(format!("{} ({} bytes, the Java's {})", c.name, brr.len(), expected.len()));
        }
    }
    assert!(differ.is_empty(), "not the Java's bytes: {differ:?}");
}
