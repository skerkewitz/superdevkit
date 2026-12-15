//! The kit's small PNG reader (`superdevkit.gfx.Png` in Java): 8-bit images of the colour types grey,
//! RGB, palette, grey with alpha and RGBA, without interlacing, with the Java's messages. Where the
//! Java fails with an exception on a broken file (a chunk longer than the file), this reads what is
//! there and goes on; the reason in "the image data cannot be unpacked (...)" is the Rust inflater's
//! words, not zlib's.

use std::path::Path;

/// An image: palette indices (`palette` is some) or RGBA pixels, row by row.
#[derive(Debug, Clone)]
pub struct Image {
    pub width: usize,
    pub height: usize,
    /// a byte a pixel, for an indexed image
    pub indices: Vec<u8>,
    /// red, green, blue, alpha a pixel, for any other
    pub rgba: Vec<u8>,
    /// red, green, blue, alpha of each colour of an indexed image
    pub palette: Option<Vec<[u8; 4]>>,
}

impl Image {
    pub fn indexed(&self) -> bool {
        self.palette.is_some()
    }
}

/// Reads a PNG; `shown` names it in the messages ("PATH: not a PNG file").
pub fn read(data: &[u8], shown: &Path) -> Result<Image, String> {
    let shown = shown.display();
    let signature = [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n'];
    if data.len() < 8 || data[..8] != signature {
        return Err(format!("{shown}: not a PNG file"));
    }
    let byte = |p: usize| data.get(p).copied().unwrap_or(0);
    let u32_at = |p: usize| u32::from_be_bytes([byte(p), byte(p + 1), byte(p + 2), byte(p + 3)]);
    let mut pos = 8usize;
    let (mut width, mut height, mut depth, mut ctype, mut interlace) = (-1i64, -1i64, -1i64, -1i64, -1i64);
    let mut idat = Vec::new();
    let (mut plte, mut trns): (Option<Vec<u8>>, Option<Vec<u8>>) = (None, None);
    while pos + 8 <= data.len() {
        let length = u32_at(pos) as usize;
        let kind = &data[pos + 4..pos + 8];
        let body = pos + 8;
        let end = body.saturating_add(length);
        let piece = || data[body.min(data.len())..end.min(data.len())].to_vec();
        pos = end.saturating_add(4);
        match kind {
            b"IHDR" => {
                width = i64::from(u32_at(body) as i32);
                height = i64::from(u32_at(body + 4) as i32);
                depth = i64::from(byte(body + 8));
                ctype = i64::from(byte(body + 9));
                interlace = i64::from(byte(body + 12));
            }
            b"PLTE" => plte = Some(piece()),
            b"tRNS" => trns = Some(piece()),
            b"IDAT" => idat.extend_from_slice(&piece()),
            b"IEND" => break,
            _ => {}
        }
    }
    if depth != 8 || interlace != 0 || ![0, 2, 3, 4, 6].contains(&ctype) {
        return Err(format!(
            "{shown}: only 8-bit PNG images without interlacing are read (this one has depth {depth}, colour type {ctype}, interlace {interlace})"
        ));
    }
    let channels: usize = match ctype {
        2 => 3,
        4 => 2,
        6 => 4,
        _ => 1,
    };
    let raw = inflate(&idat).map_err(|why| format!("{shown}: the image data cannot be unpacked ({why})"))?;
    let (w, h) = (width.max(0) as usize, height.max(0) as usize);
    let stride = w * channels;
    if width < 0 || height < 0 || (raw.len() as u128) < h as u128 * (stride as u128 + 1) {
        return Err(format!("{shown}: the image data is shorter than {width} x {height}"));
    }
    let mut pixels = vec![0u8; h * stride];
    for y in 0..h {
        let f = raw[y * (stride + 1)];
        let line = &raw[y * (stride + 1) + 1..(y + 1) * (stride + 1)];
        for (x, &byte) in line.iter().enumerate() {
            let at = y * stride + x;
            let a = if x >= channels { i32::from(pixels[at - channels]) } else { 0 };
            let b = if y > 0 { i32::from(pixels[at - stride]) } else { 0 };
            let c = if x >= channels && y > 0 { i32::from(pixels[at - stride - channels]) } else { 0 };
            let add = match f {
                1 => a,
                2 => b,
                3 => (a + b) / 2,
                4 => {
                    let p = a + b - c;
                    let (pa, pb, pc) = ((p - a).abs(), (p - b).abs(), (p - c).abs());
                    if pa <= pb && pa <= pc {
                        a
                    } else if pb <= pc {
                        b
                    } else {
                        c
                    }
                }
                _ => 0,
            };
            pixels[at] = (i32::from(byte) + add) as u8;
        }
    }
    if ctype == 3 {
        let Some(plte) = plte else {
            return Err(format!("{shown}: an indexed PNG without a palette"));
        };
        let palette = (0..plte.len() / 3)
            .map(|i| {
                let alpha = trns.as_ref().and_then(|t| t.get(i)).copied().unwrap_or(255);
                [plte[3 * i], plte[3 * i + 1], plte[3 * i + 2], alpha]
            })
            .collect();
        return Ok(Image { width: w, height: h, indices: pixels, rgba: vec![], palette: Some(palette) });
    }
    let mut rgba = Vec::with_capacity(w * h * 4);
    for p in pixels.chunks_exact(channels) {
        rgba.extend_from_slice(&match ctype {
            0 => [p[0], p[0], p[0], 255],
            2 => [p[0], p[1], p[2], 255],
            4 => [p[0], p[0], p[0], p[1]],
            _ => [p[0], p[1], p[2], p[3]],
        });
    }
    Ok(Image { width: w, height: h, indices: vec![], rgba, palette: None })
}

/// The zlib stream unpacked. As Java's Inflater in the kit's loop: data that ends early gives what
/// was unpacked so far, what follows the end of the stream is not looked at.
fn inflate(z: &[u8]) -> Result<Vec<u8>, String> {
    use miniz_oxide::inflate::TINFLStatus;
    match miniz_oxide::inflate::decompress_to_vec_zlib(z) {
        Ok(out) => Ok(out),
        Err(e) if matches!(e.status, TINFLStatus::FailedCannotMakeProgress | TINFLStatus::NeedsMoreInput) => Ok(e.output),
        Err(e) => Err(match e.status {
            TINFLStatus::Adler32Mismatch => "incorrect data check".to_string(),
            other => format!("{other:?}"),
        }),
    }
}

/// Reads the PNG file at `path`; `shown` names it in the messages.
pub fn read_file(path: &Path, shown: &Path) -> Result<Image, String> {
    let data = std::fs::read(path).map_err(|e| format!("{}: {e}", shown.display()))?;
    read(&data, shown)
}
