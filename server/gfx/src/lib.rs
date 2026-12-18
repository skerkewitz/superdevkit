//! The kit's pictures: its PNG reader ([`png`]), and the picture converter of `superdevkit png`
//! (`superdevkit.gfx.Png2Snes` in Java), ported method for method: a PNG to SNES graphics data as C for the
//! compiler, with the same files and the same messages.
//!
//! - `tiles`: the image has at most 16 colours. An indexed PNG uses its palette as it is (index 0 is the
//!   transparent colour of sprites and the backdrop of backgrounds); an RGB or RGBA image gets the colours
//!   in the order they first appear, with transparent pixels (alpha 0) as colour 0, which is then black.
//!   Cut into 8 x 8 tiles in reading order. NAME_tiles (32 bytes a tile, the SNES's planar 4-bit format),
//!   NAME_pal (16 colours, BGR 5:5:5, low byte first), NAME_TILE_COUNT, NAME_TILES_SIZE, NAME_PAL_SIZE.
//! - `tiles2`: the same with 2 bits a pixel (4 colours): 16 bytes a tile, a palette of 4 colours.
//! - `tiles8`: the same with 8 bits a pixel (256 colours): 64 bytes a tile, a palette of 256 colours.
//! - `palette`: the colours of the first row of pixels, left to right: NAME_pal only.
//! - `mode7`: an indexed PNG 1024 wide and up to 1024 high, one byte a pixel: index i > 0 becomes
//!   FIRST - 1 + i (where its colours go in CGRAM), 0 stays 0. Identical 8 x 8 blocks once, at most 256.
//!   NAME_map (128 a row), NAME_tiles (64 bytes a tile), NAME_pal (from index 1 on), NAME_MAP_SIZE,
//!   NAME_TILE_COUNT, NAME_TILES_SIZE, NAME_PAL_SIZE, NAME_PAL_FIRST.

pub mod png;

use std::collections::HashMap;
use std::path::Path;

/// What `superdevkit png` makes of a picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Tiles,
    Tiles2,
    Tiles8,
    Palette,
    Mode7,
}

impl Mode {
    /// The mode of a word of the command line, in any case, as the Java's `Mode.valueOf` of it in capitals.
    pub fn parse(word: &str) -> Option<Mode> {
        match word.to_uppercase().as_str() {
            "TILES" => Some(Mode::Tiles),
            "TILES2" => Some(Mode::Tiles2),
            "TILES8" => Some(Mode::Tiles8),
            "PALETTE" => Some(Mode::Palette),
            "MODE7" => Some(Mode::Mode7),
            _ => None,
        }
    }
}

/// The two files of a converted picture: NAME.h and NAME.c.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Generated {
    pub header: String,
    pub source: String,
}

/// Whether `name` is a C name, which the files' names and symbols are made of.
pub fn is_c_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Converts the picture `png` and writes NAME.h, then NAME.c, into `out_dir`, each beside its place first and
/// renamed over it. `first` is the CGRAM colour of index 1 in mode 7 (1 when not given); the error is the
/// message the command prints after "error: ".
pub fn convert(mode: Mode, png: &Path, name: &str, out_dir: &Path, first: i64) -> Result<(), String> {
    let files = generate(mode, png, name, first)?;
    std::fs::create_dir_all(out_dir).map_err(|e| format!("{}: {e}", out_dir.display()))?;
    write_atomically(&out_dir.join(format!("{name}.h")), &files.header)?;
    write_atomically(&out_dir.join(format!("{name}.c")), &files.source)
}

/// The files [`convert`] writes, without writing them.
pub fn generate(mode: Mode, png: &Path, name: &str, first: i64) -> Result<Generated, String> {
    if !is_c_name(name) {
        return Err(format!("'{name}' is no C name"));
    }
    let source = png.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
    if mode == Mode::Mode7 {
        return mode7(png, name, first, &source);
    }
    let img = indexed(png, if mode == Mode::Tiles8 { 256 } else { 16 })?;
    if mode == Mode::Palette {
        if img.height == 0 {
            // the Java fails with an exception here
            return Err(format!("{}: a palette strip has a first row of pixels", png.display()));
        }
        if (16..img.width).any(|x| img.pixels[x] != 0) {
            return Err(format!("{}: a palette strip has at most 16 colours in its first row", png.display()));
        }
        let mut strip: Vec<[u8; 3]> = (0..img.width.min(16)).map(|x| img.colours[usize::from(img.pixels[x])]).collect();
        strip.resize(16, [0, 0, 0]);
        return Ok(files(name, &source, None, &bgr555(&strip), 0));
    }
    if img.width % 8 != 0 || img.height % 8 != 0 {
        return Err(format!("{}: {} x {} is not a multiple of 8 x 8", png.display(), img.width, img.height));
    }
    let planes = match mode {
        Mode::Tiles2 => 2,
        Mode::Tiles8 => 8,
        _ => 4,
    };
    let mut colours = &img.colours[..];
    if planes == 2 {
        let used = max_index(&img.pixels);
        if used > 3 {
            return Err(format!("{}: uses colour {used}; a 2-bit tile has 4 colours", png.display()));
        }
        colours = &colours[..4];
    }
    let count = (img.width / 8) * (img.height / 8);
    let mut tiles = vec![0u8; count * 8 * planes];
    let mut at = 0;
    for ty in 0..img.height / 8 {
        for tx in 0..img.width / 8 {
            for y in 0..8 {
                for plane in 0..planes {
                    let mut bits = 0u8;
                    for x in 0..8 {
                        bits |= ((img.pixels[(ty * 8 + y) * img.width + tx * 8 + x] >> plane) & 1) << (7 - x);
                    }
                    tiles[at + (plane / 2) * 16 + y * 2 + (plane & 1)] = bits;
                }
            }
            at += 8 * planes;
        }
    }
    Ok(files(name, &source, Some(&tiles), &bgr555(colours), count))
}

/// An image as indices into its colours, row by row, and its colours (red, green, blue), as many as the mode
/// has.
struct Indexed {
    width: usize,
    height: usize,
    pixels: Vec<u8>,
    colours: Vec<[u8; 3]>,
}

fn indexed(png: &Path, max: usize) -> Result<Indexed, String> {
    let img = png::read_file(png, png)?;
    let mut colours: Vec<[u8; 3]> = Vec::new();
    let pixels = if let Some(palette) = &img.palette {
        let used = max_index(&img.indices);
        if used > max - 1 {
            let tile = if max == 256 { "an 8" } else { "a 4" };
            return Err(format!("{}: uses palette index {used}; {tile}-bit tile has {max} colours", png.display()));
        }
        colours.extend(palette.iter().take(max).map(|p| [p[0], p[1], p[2]]));
        img.indices
    } else {
        colours.push([0, 0, 0]);
        let mut index: HashMap<[u8; 3], u8> = HashMap::new();
        let mut pixels = Vec::with_capacity(img.width * img.height);
        for p in img.rgba.as_chunks::<4>().0 {
            if p[3] == 0 {
                pixels.push(0);
                continue;
            }
            let rgb = [p[0], p[1], p[2]];
            let k = match index.get(&rgb) {
                Some(&k) => k,
                None => {
                    colours.push(rgb);
                    if colours.len() > max {
                        return Err(format!("{}: more than {} colours besides the transparent one", png.display(), max - 1));
                    }
                    let k = (colours.len() - 1) as u8;
                    index.insert(rgb, k);
                    k
                }
            };
            pixels.push(k);
        }
        pixels
    };
    colours.resize(max.max(colours.len()), [0, 0, 0]);
    Ok(Indexed { width: img.width, height: img.height, pixels, colours })
}

fn max_index(pixels: &[u8]) -> usize {
    pixels.iter().copied().max().map_or(0, usize::from)
}

/// Colours as BGR 5:5:5, two bytes each, the low one first.
fn bgr555(colours: &[[u8; 3]]) -> Vec<u8> {
    colours
        .iter()
        .flat_map(|c| {
            let v = u16::from(c[0] >> 3) | (u16::from(c[1] >> 3) << 5) | (u16::from(c[2] >> 3) << 10);
            v.to_le_bytes()
        })
        .collect()
}

/// `const uint8_t NAME[N] = { ... };`, 16 bytes a line.
fn c_array(name: &str, data: &[u8]) -> String {
    let mut s = format!("const uint8_t {name}[{}] = {{\n    ", data.len());
    for (i, b) in data.iter().enumerate() {
        if i > 0 {
            s.push_str(if i % 16 == 0 { ",\n    " } else { ", " });
        }
        s.push_str(&format!("0x{b:02X}"));
    }
    s.push_str("\n};\n");
    s
}

fn comment(source: &str) -> String {
    format!("/* Generated by superdevkit png from {source}. Do not edit. */")
}

/// The header and the C of tiles (or none, for a palette alone) and a palette.
fn files(name: &str, source: &str, tiles: Option<&[u8]>, pal: &[u8], count: usize) -> Generated {
    let up = name.to_ascii_uppercase();
    let mut h = vec![comment(source), format!("#ifndef {up}_H"), format!("#define {up}_H"), "#include <stdint.h>".to_string()];
    let mut c = vec![comment(source), format!("#include \"{name}.h\""), String::new()];
    if let Some(tiles) = tiles {
        h.push(format!("#define {up}_TILE_COUNT {count}"));
        h.push(format!("#define {up}_TILES_SIZE {}", tiles.len()));
        h.push(format!("extern const uint8_t {name}_tiles[{}];", tiles.len()));
        c.push(c_array(&format!("{name}_tiles"), tiles));
    }
    h.push(format!("#define {up}_PAL_SIZE {}", pal.len()));
    h.push(format!("extern const uint8_t {name}_pal[{}];", pal.len()));
    h.push("#endif".to_string());
    h.push(String::new());
    c.push(c_array(&format!("{name}_pal"), pal));
    Generated { header: h.join("\n"), source: c.join("\n") }
}

fn mode7(png: &Path, name: &str, first: i64, source: &str) -> Result<Generated, String> {
    let shown = png.display();
    let img = png::read_file(png, png)?;
    let Some(palette) = &img.palette else {
        return Err(format!("{shown}: a mode 7 picture is an indexed PNG (one byte a pixel)"));
    };
    let (width, height) = (img.width, img.height);
    if width != 1024 || height % 8 != 0 || height > 1024 {
        return Err(format!("{shown}: {width} x {height}; a mode 7 picture is 1024 wide and up to 1024 high, in whole tiles of 8 x 8"));
    }
    let used = max_index(&img.indices);
    if first < 1 || first - 1 + used as i64 > 255 {
        return Err(format!("{shown}: palette index {used} from CGRAM colour {first} on goes past colour 255"));
    }
    if used >= palette.len() {
        return Err(format!("{shown}: uses palette index {used}, but the palette has {} colours", palette.len()));
    }
    let mut tiles: Vec<u8> = Vec::new();
    let mut index: HashMap<[u8; 64], usize> = HashMap::new();
    let mut map = Vec::with_capacity((height / 8) * 128);
    for ty in 0..height / 8 {
        for tx in 0..128 {
            let mut block = [0u8; 64];
            for y in 0..8 {
                for x in 0..8 {
                    let v = i64::from(img.indices[(ty * 8 + y) * width + tx * 8 + x]);
                    // first - 1 + v is at most 255: checked above
                    block[y * 8 + x] = if v != 0 { (first - 1 + v) as u8 } else { 0 };
                }
            }
            let k = match index.get(&block) {
                Some(&k) => k,
                None => {
                    if index.len() == 256 {
                        return Err(format!(
                            "{shown}: more than 256 different tiles of 8 x 8 (at tile {tx}, {ty}); mode 7 has 256 and cannot flip them"
                        ));
                    }
                    let k = index.len();
                    index.insert(block, k);
                    tiles.extend_from_slice(&block);
                    k
                }
            };
            map.push(k as u8);
        }
    }
    let colours: Vec<[u8; 3]> = palette[1..=used].iter().map(|p| [p[0], p[1], p[2]]).collect();
    let pal = bgr555(&colours);
    let up = name.to_ascii_uppercase();
    let header = [
        comment(source),
        format!("#ifndef {up}_H"),
        format!("#define {up}_H"),
        "#include <stdint.h>".to_string(),
        format!("#define {up}_MAP_SIZE {}", map.len()),
        format!("#define {up}_TILE_COUNT {}", index.len()),
        format!("#define {up}_TILES_SIZE {}", tiles.len()),
        format!("#define {up}_PAL_SIZE {}", pal.len()),
        format!("#define {up}_PAL_FIRST {first}"),
        format!("extern const uint8_t {name}_map[{}];", map.len()),
        format!("extern const uint8_t {name}_tiles[{}];", tiles.len()),
        format!("extern const uint8_t {name}_pal[{}];", pal.len()),
        "#endif".to_string(),
        String::new(),
    ];
    let c = [
        comment(source),
        format!("#include \"{name}.h\""),
        String::new(),
        c_array(&format!("{name}_map"), &map),
        c_array(&format!("{name}_tiles"), &tiles),
        c_array(&format!("{name}_pal"), &pal),
    ];
    Ok(Generated { header: header.join("\n"), source: c.join("\n") })
}

/// Writes a file beside its place and renames it over, so that a build never reads half of it; the name of
/// the file beside it has the process in it, as the Java's `AtomicWrite` has, so that two at once do not meet.
pub fn write_atomically(path: &Path, text: &str) -> Result<(), String> {
    let file = path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
    let temp = path.with_file_name(format!(".{file}.{}.tmp", std::process::id()));
    let written = std::fs::write(&temp, text).and_then(|()| std::fs::rename(&temp, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    written.map_err(|e| format!("{}: {e}", path.display()))
}
