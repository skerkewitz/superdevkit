//! A sample's conversion from WAV to BRR, with integers only (docs/sound.md, "The conversion"): the Java
//! of `superdevkit.sfx.Conversion`, step for step. Every value that needs sin, cos or pow comes from the
//! tables dev/sfx_tables.py made once, which this crate reads from the same file as the Java.
//!
//! 1. the WAV mixed to one channel of 24 bits (wav.rs);
//! 2. resampled to the rate the DSP plays at, `pitch * 32000 / 4096`: windowed sinc, the cut-off at 0.95
//!    of the lower Nyquist frequency, each output divided by the sum of the weights it used;
//! 3. the treble boost, a high shelf at a quarter of the rate (fixed point, 14 bits);
//! 4. silence trimmed at both ends (below -50 dB);
//! 5. the gain, down to 16 bits, clipped;
//! 6. encoded to BRR (brr.rs).

use std::sync::LazyLock;

use crate::brr;
use crate::wav::Wav;

pub const DSP_RATE: i32 = 32000;
const SINC_HALF: i64 = 32;

/// The tables, as the Java reads them.
struct Tables {
    sinc: Vec<i64>,
    shelf: Vec<i64>,
    gain: Vec<i64>,
    trim: i32,
}

static TABLES: LazyLock<Tables> = LazyLock::new(|| {
    let text = include_str!("../../../cli/src/main/resources/superdevkit/sfx/tables.txt");
    let mut t: [Vec<i64>; 4] = Default::default();
    for line in text.split('\n') {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let mut words = line.trim().split(' ');
        let k = match words.next() {
            Some("SINC") => 0,
            Some("SHELF") => 1,
            Some("GAIN") => 2,
            Some("TRIM") => 3,
            other => panic!("tables.txt: {other:?}"),
        };
        t[k] = words.map(|w| w.parse().expect("tables.txt: a number")).collect();
    }
    let [sinc, shelf, gain, trim] = t;
    Tables { sinc, shelf, gain, trim: trim[0] as i32 }
});

/// The settings of one sample (sfx.json); treble and gain in steps of half a dB: treble 0..36 (0 to 18
/// dB), gain -36..24 (-18 to +12 dB).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Settings {
    pub rate: i32,
    pub treble_half_db: i32,
    pub gain_half_db: i32,
    pub trim: bool,
}

/// What the conversion gives.
#[derive(Debug, Clone, PartialEq)]
pub struct Result {
    pub brr: Vec<u8>,
    pub pitch: i32,
    /// how many 16-bit samples went into the encoder
    pub samples: usize,
    pub clipped: i32,
    pub filters: [i32; 4],
    /// the 16-bit samples the encoder got
    pub input: Vec<i32>,
}

/// The DSP's pitch register for a rate: rate * 4096 / 32000, rounded, 1..0x3FFF.
pub fn pitch(rate: i32) -> i32 {
    (i64::from(rate) * 32 + 125).div_euclid(250).clamp(1, 0x3FFF) as i32
}

pub fn convert(wav: &Wav, s: &Settings) -> Result {
    let pitch = pitch(s.rate);
    let mut x = resample(&wav.mono, wav.rate, pitch);
    x = treble(x, s.treble_half_db);
    if s.trim {
        x = trim(&x);
    }
    let (y, clipped) = gain(&x, s.gain_half_db);
    let e = brr::encode(&y);
    Result { brr: e.bytes, pitch, samples: y.len(), clipped, filters: e.filters, input: y }
}

/// Resamples 24-bit samples from `in_rate` to the DSP's `pitch * 125 / 16`. Positions are in units of
/// 2^-20 input samples; the cut-off in units of 2^-16.
pub fn resample(x: &[i32], in_rate: i32, pitch: i32) -> Vec<i32> {
    let den = i64::from(pitch) * 125; // the output rate, times 16
    let num = i64::from(in_rate) * 16; // the input rate, times 16
    if num == den || x.is_empty() {
        return x.to_vec();
    }
    let sinc = &TABLES.sinc;
    let one: i64 = 1 << 20;
    let len = x.len() as i64;
    let step = (num * one * 2 + den).div_euclid(den * 2); // input samples per output sample
    let n = (len * den * 2 + num).div_euclid(num * 2).max(1);
    let cut = (95 * den * 65536).div_euclid(100 * num).min(62259); // 0.95 * min(1, ratio)
    let width = (SINC_HALF * one * 65536).div_euclid(cut); // the kernel's half width
    let mut y = Vec::with_capacity(n as usize);
    for i in 0..n {
        let t = i * step;
        let k_lo = (-(-(t - width)).div_euclid(one)).max(0); // ceil
        let k_hi = (t + width).div_euclid(one).min(len - 1);
        let (mut acc, mut wsum) = (0i64, 0i64);
        let mut k = k_lo;
        while k <= k_hi {
            let d = (t - k * one).abs();
            let j = (d * cut + (1 << 28)).div_euclid(1 << 29); // in steps of 1/128
            if (j as usize) < sinc.len() {
                let w = sinc[j as usize];
                acc += i64::from(x[k as usize]) * w;
                wsum += w;
            }
            k += 1;
        }
        y.push(if wsum > 0 { (2 * acc + wsum).div_euclid(2 * wsum) as i32 } else { 0 });
    }
    y
}

/// The high shelf at a quarter of the rate, coefficients in units of 1/16384.
pub fn treble(x: Vec<i32>, half_db: i32) -> Vec<i32> {
    if half_db <= 0 {
        return x;
    }
    let s = &TABLES.shelf[half_db as usize * 5..half_db as usize * 5 + 5];
    let (b0, b1, b2, a1, a2) = (s[0], s[1], s[2], s[3], s[4]);
    let (mut x1, mut x2, mut y1, mut y2) = (0i64, 0i64, 0i64, 0i64);
    x.iter()
        .map(|&xi| {
            let xi = i64::from(xi);
            let v = (b0 * xi + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2 + 8192).div_euclid(16384);
            x2 = x1;
            x1 = xi;
            y2 = y1;
            y1 = v;
            v as i32
        })
        .collect()
}

/// Without the samples quieter than -50 dB at the start and the end.
pub fn trim(x: &[i32]) -> Vec<i32> {
    let limit = TABLES.trim;
    let (mut a, mut b) = (0, x.len());
    while a < b && x[a].abs() < limit {
        a += 1;
    }
    while b > a && x[b - 1].abs() < limit {
        b -= 1;
    }
    x[a..b].to_vec()
}

/// 24 bits times the gain, to 16 bits, and how many samples were clipped.
pub fn gain(x: &[i32], half_db: i32) -> (Vec<i32>, i32) {
    let g = TABLES.gain[(half_db + 36) as usize];
    let mut clipped = 0;
    let y = x
        .iter()
        .map(|&xi| {
            let v = (i64::from(xi) * g + (1 << 23)).div_euclid(1 << 24);
            if v > 32767 {
                clipped += 1;
                32767
            } else if v < -32768 {
                clipped += 1;
                -32768
            } else {
                v as i32
            }
        })
        .collect();
    (y, clipped)
}

/// How many output samples at 32 kHz the DSP plays a BRR of `blocks` at `pitch`.
pub fn played(blocks: i32, pitch: i32) -> i64 {
    (i64::from(blocks) * 16 * 4096 + i64::from(pitch) - 1).div_euclid(i64::from(pitch))
}

/// The length in frames the library counts down for a voice (NTSC: 60.0988 frames a second, 532.46
/// output samples each), rounded up, plus one frame for the DSP's delay after key on.
pub fn frames(blocks: i32, pitch: i32) -> i32 {
    let out = played(blocks, pitch);
    ((out * 600988 + 320_000_000 - 1).div_euclid(320_000_000) + 1) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pitch_is_rounded_and_bounded() {
        assert_eq!(pitch(32000), 4096);
        assert_eq!(pitch(16000), 2048);
        assert_eq!(pitch(0), 1);
        assert_eq!(pitch(1_000_000), 0x3FFF);
    }

    #[test]
    fn the_tables_are_read() {
        assert!(TABLES.sinc.len() > 128 && TABLES.gain.len() == 61 && TABLES.shelf.len() == 37 * 5 && TABLES.trim > 0);
    }
}
