//! BRR, the S-DSP's sample format: blocks of 9 bytes, a header (shift, filter, end and loop flags) and 16
//! samples of 4 bits. The Java of `superdevkit.sfx.Brr`, line for line: the decoder is the S-DSP's (the
//! four filters, the clamp to 16 bits and the clip to 15); the encoder tries every filter and shift for
//! each block, chooses each nibble against the real decoder and keeps the pair with the smallest squared
//! error.

/// What [`encode`] gives: the bytes, and how many blocks used each filter.
#[derive(Debug, Clone, PartialEq)]
pub struct Encoded {
    pub bytes: Vec<u8>,
    pub filters: [i32; 4],
}

fn clamp16(v: i32) -> i32 {
    v.clamp(-32768, 32767)
}

fn wrap16(v: i32) -> i32 {
    i32::from(v as i16)
}

/// One sample from nibble `n` (-8..7), as the DSP stores it (clamped, then doubled with wrap).
pub fn decode_one(n: i32, shift: i32, filter: i32, out1: i32, out2: i32) -> i32 {
    let mut s = (n << shift) >> 1;
    if shift >= 13 {
        s = if n < 0 { -0x800 } else { 0 };
    }
    wrap16(clamp16(s + predict(filter, out1, out2)) * 2)
}

/// What a filter adds, from the two previous outputs as stored.
pub fn predict(filter: i32, out1: i32, out2: i32) -> i32 {
    let p1 = out1 >> 1;
    let p2 = out2 >> 1;
    match filter {
        1 => p1 + ((-p1) >> 4),
        2 => (p1 << 1) + ((-((p1 << 1) + p1)) >> 5) - p2 + (p2 >> 4),
        3 => (p1 << 1) + ((-(p1 + (p1 << 2) + (p1 << 3))) >> 6) - p2 + (((p2 << 1) + p2) >> 4),
        _ => 0,
    }
}

/// Encodes 16-bit samples; the last block carries the end flag. Filter 0 for the first block.
pub fn encode(x: &[i32]) -> Encoded {
    let blocks = x.len().div_ceil(16).max(1);
    let mut out = vec![0u8; blocks * 9];
    let mut used = [0i32; 4];
    let (mut o1, mut o2) = (0i32, 0i32);
    let mut nib = [0i32; 16];
    let mut best = [0i32; 16];
    for b in 0..blocks {
        let mut best_err = i64::MAX;
        let (mut best_shift, mut best_filter) = (0i32, 0i32);
        let (mut bo1, mut bo2) = (0i32, 0i32);
        for filter in 0..4 {
            if b == 0 && filter != 0 {
                continue;
            }
            for shift in 0..=12 {
                let mut e: i64 = 0;
                let (mut a1, mut a2) = (o1, o2);
                for (i, slot) in nib.iter_mut().enumerate() {
                    let t = x.get(b * 16 + i).copied().unwrap_or(0);
                    let pred = predict(filter, a1, a2);
                    let lo = (((t >> 1) - pred) * 2) >> shift;
                    let (mut best_n, mut best_v, mut best_e) = (0i32, 0i32, i64::MAX);
                    for n0 in lo - 1..=lo + 2 {
                        let n = n0.clamp(-8, 7);
                        let v = decode_one(n, shift, filter, a1, a2);
                        let d = i64::from(v - t) * i64::from(v - t);
                        if d < best_e {
                            best_e = d;
                            best_n = n;
                            best_v = v;
                        }
                    }
                    *slot = best_n;
                    e += best_e;
                    a2 = a1;
                    a1 = best_v;
                    if e >= best_err {
                        break;
                    }
                }
                if e < best_err {
                    best_err = e;
                    best_shift = shift;
                    best_filter = filter;
                    best = nib;
                    bo1 = a1;
                    bo2 = a2;
                }
            }
        }
        used[best_filter as usize] += 1;
        let end = i32::from(b == blocks - 1);
        out[b * 9] = (best_shift << 4 | best_filter << 2 | end) as u8;
        for i in 0..8 {
            out[b * 9 + 1 + i] = ((best[2 * i] & 15) << 4 | (best[2 * i + 1] & 15)) as u8;
        }
        o1 = bo1;
        o2 = bo2;
    }
    Encoded { bytes: out, filters: used }
}

/// Decodes BRR to the DSP's stored samples, up to the block with the end flag.
pub fn decode(brr: &[u8]) -> Vec<i32> {
    let blocks = brr.len() / 9;
    let mut y = Vec::with_capacity(blocks * 16);
    let (mut o1, mut o2) = (0i32, 0i32);
    for b in 0..blocks {
        let h = i32::from(brr[b * 9]);
        let shift = h >> 4;
        let filter = (h >> 2) & 3;
        for i in 0..16 {
            let by = i32::from(brr[b * 9 + 1 + (i >> 1)]);
            let n = ((if i & 1 != 0 { by & 15 } else { by >> 4 }) ^ 8) - 8;
            let v = decode_one(n, shift, filter, o1, o2);
            y.push(v);
            o2 = o1;
            o1 = v;
        }
        if h & 1 != 0 {
            break;
        }
    }
    y
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silence_is_one_block_with_the_end_flag() {
        let e = encode(&[]);
        assert_eq!(e.bytes, [1, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(decode(&e.bytes), vec![0; 16]);
    }

    #[test]
    fn decoding_what_was_encoded_comes_close() {
        let x: Vec<i32> = (0..200).map(|i| ((i * 37) % 200 - 100) * 100).collect();
        let e = encode(&x);
        assert_eq!(e.bytes.len(), 13 * 9);
        let y = decode(&e.bytes);
        let err: i64 = x.iter().zip(&y).map(|(a, b)| i64::from(a - b).abs()).max().unwrap();
        assert!(err < 2000, "largest error {err}");
    }
}
