//! Sprite files (`*.sprite.json`, ADR-6HE1YR61): a sheet of sprites drawn in layers, its palette and the
//! animations made of its frames. Each layer is an indexed PNG of the whole sheet, a pixel the number of one
//! of the file's colours, 0 the transparent one; the build flattens the shown layers, the upper over the
//! lower where its pixel is not 0, into the [`Sheet`] the picture converter makes the sprites' tiles of.

use std::path::Path;

use superdevkit_json::{self as json, V, Value};

use crate::{Failure, File};

/// The sheet of a sprite file: its shown layers flattened, with the file's palette.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sheet {
    /// the sprite file's name: the picture's C name
    pub name: String,
    pub width: usize,
    pub height: usize,
    /// red, green, blue of each colour, colour 0 the transparent one
    pub palette: Vec<[u8; 3]>,
    /// a colour's number a pixel, row by row
    pub pixels: Vec<u8>,
}

impl Sheet {
    /// The sheet as an indexed PNG of 8 bits a pixel, colour 0 transparent.
    pub fn png(&self) -> Vec<u8> {
        let mut out = vec![0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n'];
        let mut header = Vec::new();
        header.extend((self.width as u32).to_be_bytes());
        header.extend((self.height as u32).to_be_bytes());
        header.extend([8, 3, 0, 0, 0]);
        chunk(&mut out, b"IHDR", &header);
        chunk(&mut out, b"PLTE", &self.palette.concat());
        chunk(&mut out, b"tRNS", &[0]);
        let mut rows = Vec::with_capacity((self.width + 1) * self.height);
        for row in self.pixels.chunks(self.width.max(1)) {
            rows.push(0);
            rows.extend(row);
        }
        chunk(&mut out, b"IDAT", &miniz_oxide::deflate::compress_to_vec_zlib(&rows, 9));
        chunk(&mut out, b"IEND", &[]);
        out
    }
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend((data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend(kind);
    out.extend(data);
    let crc = crc32(&out[start..]);
    out.extend(crc.to_be_bytes());
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

/// A colour as a file writes it, "#rrggbb".
fn colour(file: &File, v: &Value) -> Result<[u8; 3], Failure> {
    let bad = || file.fail(v.line, "a colour is \"#rrggbb\", as \"#f8f8f8\"");
    let s = file.string(v, "a colour").map_err(|_| bad())?;
    let hex = s.strip_prefix('#').filter(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit())).ok_or_else(bad)?;
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).map_err(|_| bad());
    Ok([byte(0)?, byte(2)?, byte(4)?])
}

/// Reads a sprite file's palette and layers and flattens them: its sheet, and the line of "layers" for the
/// messages about the sheet's size.
pub(crate) fn read_sheet(root: &Path, name: &str, file: &File, m: &[(String, Value)]) -> Result<(Sheet, usize), Failure> {
    let palette_v =
        json::get(m, "palette").ok_or_else(|| file.fail(file.json.line, "\"palette\" is missing: the sprites' colours, [\"#000000\", ...], colour 0 the transparent one"))?;
    let list = palette_v.array().ok_or_else(|| file.fail(palette_v.line, "\"palette\" is the sprites' colours, [\"#000000\", ...]"))?;
    if list.is_empty() || list.len() > 16 {
        return Err(file.fail(palette_v.line, format!("the sprites have 1 to 16 colours, colour 0 the transparent one; this palette has {}", list.len())));
    }
    let palette = list.iter().map(|c| colour(file, c)).collect::<Result<Vec<_>, _>>()?;

    let layers_v =
        json::get(m, "layers").ok_or_else(|| file.fail(file.json.line, "\"layers\" is missing: the sheet's layers, the bottom one first"))?;
    let layers = layers_v
        .array()
        .filter(|l| !l.is_empty())
        .ok_or_else(|| file.fail(layers_v.line, "\"layers\" are the sheet's layers, the bottom one first: [{ \"name\": \"art\", \"png\": \"assets/sprites.png\" }]"))?;
    let mut names: Vec<&str> = Vec::new();
    let mut size: Option<(usize, usize, String)> = None;
    let mut pixels: Vec<u8> = Vec::new();
    for l in layers {
        let lm = file.object(l, "a layer", &["name", "png", "shown"])?;
        let lname_v = json::get(lm, "name").ok_or_else(|| file.fail(l.line, "a layer has a \"name\""))?;
        let lname = file.string(lname_v, "a layer's name")?;
        if lname.trim().is_empty() {
            return Err(file.fail(lname_v.line, "a layer's name is not empty"));
        }
        if names.contains(&lname) {
            return Err(file.fail(lname_v.line, format!("there are two layers called {lname}")));
        }
        names.push(lname);
        let png_v = json::get(lm, "png").ok_or_else(|| file.fail(l.line, format!("the layer {lname} has no \"png\", the picture of its pixels")))?;
        let png = file.string(png_v, "a layer's \"png\"")?;
        let shown = match json::get(lm, "shown") {
            Some(v) => match v.v {
                V::Bool(b) => b,
                _ => return Err(file.fail(v.line, format!("\"shown\" of the layer {lname} is true or false"))),
            },
            None => true,
        };
        let image = superdevkit_map::png::read_file(&root.join(png), Path::new(png)).map_err(|e| file.fail(png_v.line, e))?;
        if !image.indexed() {
            return Err(file.fail(png_v.line, format!("{png} has no palette: a layer is an indexed PNG, its pixels the numbers of the file's colours")));
        }
        match &size {
            None => {
                size = Some((image.width, image.height, png.to_string()));
                pixels = vec![0; image.width * image.height];
            }
            Some((w, h, first)) if (*w, *h) != (image.width, image.height) => {
                return Err(file.fail(
                    png_v.line,
                    format!("{png} is {} x {} pixels, and {first} {w} x {h}: the layers of a sheet are of one size", image.width, image.height),
                ));
            }
            Some(_) => {}
        }
        if let Some(i) = image.indices.iter().position(|&c| usize::from(c) >= palette.len()) {
            return Err(file.fail(
                png_v.line,
                format!(
                    "{png}: the pixel at {}, {} is colour {}, and the palette has {} colour{}",
                    i % image.width,
                    i / image.width,
                    image.indices[i],
                    palette.len(),
                    if palette.len() == 1 { "" } else { "s" }
                ),
            ));
        }
        if shown {
            for (p, &c) in pixels.iter_mut().zip(&image.indices) {
                if c != 0 {
                    *p = c;
                }
            }
        }
    }
    let (width, height, _) = size.unwrap_or((0, 0, String::new()));
    Ok((Sheet { name: name.to_string(), width, height, palette, pixels }, layers_v.line))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sheet_is_a_png_the_reader_reads_back() {
        let sheet = Sheet { name: "s".into(), width: 3, height: 2, palette: vec![[0, 0, 0], [248, 8, 16]], pixels: vec![0, 1, 1, 1, 0, 0] };
        let image = superdevkit_map::png::read(&sheet.png(), Path::new("s.png")).unwrap();
        assert_eq!((image.width, image.height), (3, 2));
        assert_eq!(image.indices, sheet.pixels);
        assert_eq!(image.palette.unwrap(), vec![[0, 0, 0, 0], [248, 8, 16, 255]]);
    }
}
