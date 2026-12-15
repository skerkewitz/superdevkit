//! A WAV file as the converter reads it: PCM of 8, 16, 24 or 32 bits, or 32-bit float, any number of
//! channels, mixed to one channel of 24-bit integers. The Java of `superdevkit.sfx.Wav`, rule for rule:
//! 8 bits are unsigned (`(b - 128) << 16`), 16 bits are shifted up by 8, 24 bits are taken as they are,
//! 32-bit PCM is shifted down by 8 (rounding towards minus infinity), a float `f` becomes
//! `floor(f * 8388608 + 0.5)` clamped to 24 bits; the channels of a frame are added and divided by their
//! number, rounding towards minus infinity.

#[derive(Debug, Clone, PartialEq)]
pub struct Wav {
    /// frames per second
    pub rate: i32,
    /// the frames, mixed to one channel, 24 bits each
    pub mono: Vec<i32>,
    pub channels: i32,
    pub bits: i32,
    pub is_float: bool,
}

/// Why a file is not a WAV the converter reads.
#[derive(Debug, PartialEq)]
pub struct FormatError(pub String);

impl std::fmt::Display for FormatError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

fn fail<T>(why: impl Into<String>) -> Result<T, FormatError> {
    Err(FormatError(why.into()))
}

pub fn read(f: &[u8]) -> Result<Wav, FormatError> {
    if f.len() < 12 || !tag(f, 0, b"RIFF") || !tag(f, 8, b"WAVE") {
        return fail("not a WAV file (no RIFF/WAVE header)");
    }
    let mut format: i32 = -1;
    let mut channels = 0;
    let mut rate = 0;
    let mut bits = 0;
    let mut data_at: Option<usize> = None;
    let mut data_len = 0usize;
    let mut p = 12usize;
    while p + 8 <= f.len() {
        let mut len = u32(f, p + 4);
        let body = p + 8;
        // a truncated last chunk: take what is there (Java's int is negative above 2^31)
        if len < 0 || body as i64 + i64::from(len) > f.len() as i64 {
            len = (f.len() - body) as i32;
        }
        let len = len as usize;
        if tag(f, p, b"fmt ") {
            if len < 16 {
                return fail("the fmt chunk is too short");
            }
            format = u16(f, body);
            channels = u16(f, body + 2);
            rate = u32(f, body + 4);
            bits = u16(f, body + 14);
            if format == 0xFFFE && len >= 26 {
                format = u16(f, body + 24); // WAVE_FORMAT_EXTENSIBLE: the sub-format's first two bytes
            }
        } else if tag(f, p, b"data") {
            data_at = Some(body);
            data_len = len;
        }
        p = body + len + (len & 1);
    }
    if format < 0 {
        return fail("no fmt chunk");
    }
    let Some(data_at) = data_at else { return fail("no data chunk") };
    let is_float = format == 3;
    if format != 1 && !is_float {
        return fail(format!("format {format} is not PCM or float (compressed WAV is not read)"));
    }
    if if is_float { bits != 32 } else { bits != 8 && bits != 16 && bits != 24 && bits != 32 } {
        return fail(format!("{} with {bits} bits is not read", if is_float { "float" } else { "PCM" }));
    }
    if channels < 1 {
        return fail("no channels");
    }
    if !(1000..=192000).contains(&rate) {
        return fail(format!("a rate of {rate} Hz (1000 to 192000 are read)"));
    }
    let bytes = (bits / 8) as usize;
    let frames = data_len / (bytes * channels as usize);
    let mut mono = Vec::with_capacity(frames);
    for i in 0..frames {
        let mut sum: i64 = 0;
        for c in 0..channels as usize {
            let at = data_at + (i * channels as usize + c) * bytes;
            sum += i64::from(sample(f, at, bits, is_float));
        }
        mono.push(sum.div_euclid(i64::from(channels)) as i32);
    }
    Ok(Wav { rate, mono, channels, bits, is_float })
}

/// One sample as 24 bits.
fn sample(f: &[u8], at: usize, bits: i32, is_float: bool) -> i32 {
    if is_float {
        let v = f64::from(f32::from_bits(u32(f, at) as u32));
        if v.is_nan() {
            return 0;
        }
        let s = (v * 8388608.0 + 0.5).floor();
        return s.clamp(-8388608.0, 8388607.0) as i32;
    }
    match bits {
        8 => (i32::from(f[at]) - 128) << 16,
        16 => (i32::from(f[at]) | i32::from(f[at + 1] as i8) << 8) << 8,
        24 => i32::from(f[at]) | i32::from(f[at + 1]) << 8 | i32::from(f[at + 2] as i8) << 16,
        _ => u32(f, at) >> 8,
    }
}

fn tag(f: &[u8], at: usize, t: &[u8; 4]) -> bool {
    &f[at..at + 4] == t
}

fn u16(f: &[u8], at: usize) -> i32 {
    i32::from(f[at]) | i32::from(f[at + 1]) << 8
}

/// Four bytes, little end first, as Java's int (negative from 2^31).
fn u32(f: &[u8], at: usize) -> i32 {
    i32::from_le_bytes([f[at], f[at + 1], f[at + 2], f[at + 3]])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wav(format: u16, channels: u16, rate: u32, bits: u16, data: &[u8]) -> Vec<u8> {
        let mut f = b"RIFF".to_vec();
        f.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        f.extend_from_slice(b"WAVEfmt ");
        f.extend_from_slice(&16u32.to_le_bytes());
        f.extend_from_slice(&format.to_le_bytes());
        f.extend_from_slice(&channels.to_le_bytes());
        f.extend_from_slice(&rate.to_le_bytes());
        f.extend_from_slice(&(rate * u32::from(channels) * u32::from(bits / 8)).to_le_bytes());
        f.extend_from_slice(&(channels * bits / 8).to_le_bytes());
        f.extend_from_slice(&bits.to_le_bytes());
        f.extend_from_slice(b"data");
        f.extend_from_slice(&(data.len() as u32).to_le_bytes());
        f.extend_from_slice(data);
        f
    }

    #[test]
    fn samples_become_24_bits() {
        let w = read(&wav(1, 1, 8000, 8, &[0, 128, 255])).unwrap();
        assert_eq!(w.mono, [-128 << 16, 0, 127 << 16]);
        let w = read(&wav(1, 1, 8000, 16, &[0x00, 0x80, 0xFF, 0x7F])).unwrap();
        assert_eq!(w.mono, [-32768 << 8, 32767 << 8]);
        let w = read(&wav(3, 1, 8000, 32, &1.0f32.to_le_bytes())).unwrap();
        assert_eq!(w.mono, [8388607]);
    }

    #[test]
    fn channels_mix_rounding_down() {
        // 16 bits, two channels: -1 and 0 make -0.5 * 256, which rounds down
        let w = read(&wav(1, 2, 8000, 16, &[0xFF, 0xFF, 0x00, 0x00])).unwrap();
        assert_eq!(w.mono, [-128]);
    }

    #[test]
    fn what_is_not_read_says_why() {
        assert_eq!(read(b"nothing").unwrap_err().0, "not a WAV file (no RIFF/WAVE header)");
        assert_eq!(read(&wav(2, 1, 8000, 16, &[])).unwrap_err().0, "format 2 is not PCM or float (compressed WAV is not read)");
        assert_eq!(read(&wav(1, 1, 8000, 12, &[])).unwrap_err().0, "PCM with 12 bits is not read");
        assert_eq!(read(&wav(1, 1, 500, 16, &[])).unwrap_err().0, "a rate of 500 Hz (1000 to 192000 are read)");
    }
}
