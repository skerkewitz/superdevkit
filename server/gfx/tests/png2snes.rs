//! The picture converter (`superdevkit png`): tiles and colours survive the round trip for indexed and RGBA
//! images, the files say what they hold, and what does not fit is an error. The Java's `Png2SnesTest`, test
//! for test; studioPngDiff holds the two converters to the same bytes and messages.

// the loops over x and y of the Java's test, index for index, so that the two read alike
#![allow(clippy::needless_range_loop)]

use std::path::Path;

use superdevkit_gfx::{Mode, convert};

/// A pixel: an index (colour type 3) or red, green, blue, alpha (colour type 6).
type Rows = Vec<Vec<Vec<u8>>>;

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

fn chunk(out: &mut Vec<u8>, kind: &[u8], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let mut body = kind.to_vec();
    body.extend_from_slice(data);
    out.extend_from_slice(&body);
    out.extend_from_slice(&crc32(&body).to_be_bytes());
}

/// Writes a PNG of `rows`, with the palette and a tRNS chunk for colour type 3, filtered by "up" or not at all.
fn png(path: &Path, width: usize, rows: &Rows, ctype: u8, palette: Option<&[[u8; 3]]>, filter_up: bool) {
    let channels = if ctype == 3 { 1 } else { 4 };
    let mut raw = Vec::new();
    let mut prev = vec![0u8; width * channels];
    for r in rows {
        let line: Vec<u8> = (0..width).flat_map(|x| (0..channels).map(move |c| r[x][c])).collect();
        if filter_up {
            raw.push(2);
            raw.extend(line.iter().zip(&prev).map(|(a, b)| a.wrapping_sub(*b)));
            prev = line;
        } else {
            raw.push(0);
            raw.extend_from_slice(&line);
        }
    }
    let mut out = vec![0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n'];
    let mut ihdr = (width as u32).to_be_bytes().to_vec();
    ihdr.extend_from_slice(&(rows.len() as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, ctype, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    if let Some(palette) = palette {
        chunk(&mut out, b"PLTE", &palette.concat());
        chunk(&mut out, b"tRNS", &[0]);
    }
    chunk(&mut out, b"IDAT", &miniz_oxide::deflate::compress_to_vec_zlib(&raw, 6));
    chunk(&mut out, b"IEND", &[]);
    std::fs::write(path, out).unwrap();
}

fn index_rows(idx: &[Vec<u8>]) -> Rows {
    idx.iter().map(|row| row.iter().map(|&i| vec![i]).collect()).collect()
}

/// The bytes of `const uint8_t NAME[...] = { ... }` in a generated .c file.
fn array(c: &Path, name: &str) -> Vec<u8> {
    let text = std::fs::read_to_string(c).unwrap();
    let start = text.find(&format!("{name}[")).unwrap_or_else(|| panic!("{name} in {}", c.display()));
    let body = &text[start..];
    let body = &body[body.find('{').unwrap() + 1..body.find('}').unwrap()];
    body.split(',').map(str::trim).filter(|s| !s.is_empty()).map(|s| u8::from_str_radix(&s[2..], 16).unwrap()).collect()
}

/// The colour index of pixel (x, y) of the tile at `at` in the SNES's planar format.
fn decode(t: &[u8], at: usize, x: usize, y: usize, planes: usize) -> u8 {
    (0..planes).map(|p| ((t[at + (p / 2) * 16 + y * 2 + (p & 1)] >> (7 - x)) & 1) << p).sum()
}

/// Numbers that look random, the same on every run.
struct Random(u64);

impl Random {
    fn below(&mut self, n: u64) -> u8 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) % n) as u8
    }
}

fn indices(random: &mut Random, height: usize, width: usize, colours: u64) -> Vec<Vec<u8>> {
    (0..height).map(|_| (0..width).map(|_| random.below(colours)).collect()).collect()
}

fn word(bytes: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([bytes[2 * i], bytes[2 * i + 1]])
}

#[test]
fn indexed_tiles_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let idx = indices(&mut Random(1), 16, 16, 16);
    let pal: Vec<[u8; 3]> = (0..16u32).map(|i| [(i * 16) as u8, (255 - i * 16) as u8, ((i * 37) % 256) as u8]).collect();
    let p = dir.path().join("a.png");
    png(&p, 16, &index_rows(&idx), 3, Some(&pal), true);
    convert(Mode::Tiles, &p, "a", dir.path(), 1).unwrap();
    let t = array(&dir.path().join("a.c"), "a_tiles");
    assert_eq!(4 * 32, t.len());
    for ty in 0..2 {
        for tx in 0..2 {
            for y in 0..8 {
                for x in 0..8 {
                    assert_eq!(idx[ty * 8 + y][tx * 8 + x], decode(&t, (ty * 2 + tx) * 32, x, y, 4));
                }
            }
        }
    }
    let colours = array(&dir.path().join("a.c"), "a_pal");
    for (i, c) in pal.iter().enumerate() {
        let v = u16::from(c[0] >> 3) | (u16::from(c[1] >> 3) << 5) | (u16::from(c[2] >> 3) << 10);
        assert_eq!(v, word(&colours, i));
    }
}

#[test]
fn two_bit_tiles() {
    let dir = tempfile::tempdir().unwrap();
    let mut idx = indices(&mut Random(2), 8, 8, 4);
    let pal: Vec<[u8; 3]> = (0..16u8).map(|i| [if i < 4 { i * 60 } else { 0 }, 0, 0]).collect();
    let p = dir.path().join("t2.png");
    png(&p, 8, &index_rows(&idx), 3, Some(&pal), false);
    convert(Mode::Tiles2, &p, "t2", dir.path(), 1).unwrap();
    let t = array(&dir.path().join("t2.c"), "t2_tiles");
    assert_eq!(16, t.len());
    assert_eq!(8, array(&dir.path().join("t2.c"), "t2_pal").len());
    let mut four = t.clone();
    four.resize(32, 0);
    for y in 0..8 {
        for x in 0..8 {
            assert_eq!(idx[y][x], decode(&four, 0, x, y, 4));
        }
    }
    idx[3][3] = 4;
    png(&p, 8, &index_rows(&idx), 3, Some(&pal), false);
    let e = convert(Mode::Tiles2, &p, "t2", dir.path(), 1).unwrap_err();
    assert!(e.ends_with(": uses colour 4; a 2-bit tile has 4 colours"), "{e}");
}

#[test]
fn eight_bit_tiles() {
    let dir = tempfile::tempdir().unwrap();
    let idx = indices(&mut Random(3), 8, 16, 256);
    let pal: Vec<[u8; 3]> = (0..256u32).map(|i| [i as u8, (255 - i) as u8, ((i * 7) & 0xFF) as u8]).collect();
    let p = dir.path().join("t8.png");
    png(&p, 16, &index_rows(&idx), 3, Some(&pal), false);
    convert(Mode::Tiles8, &p, "t8", dir.path(), 1).unwrap();
    let t = array(&dir.path().join("t8.c"), "t8_tiles");
    assert_eq!(2 * 64, t.len());
    assert_eq!(512, array(&dir.path().join("t8.c"), "t8_pal").len());
    for tx in 0..2 {
        for y in 0..8 {
            for x in 0..8 {
                assert_eq!(idx[y][tx * 8 + x], decode(&t, tx * 64, x, y, 8));
            }
        }
    }
}

#[test]
fn rgba_gets_its_colours_in_order_of_appearance() {
    let dir = tempfile::tempdir().unwrap();
    let (red, blue, clear) = (vec![255, 0, 0, 255], vec![0, 0, 255, 255], vec![9, 9, 9, 0]);
    let row = vec![clear.clone(), red.clone(), blue, red, clear.clone(), clear.clone(), clear.clone(), clear];
    let p = dir.path().join("b.png");
    png(&p, 8, &vec![row; 8], 6, None, false);
    convert(Mode::Tiles, &p, "b", dir.path(), 1).unwrap();
    let t = array(&dir.path().join("b.c"), "b_tiles");
    let first: Vec<u8> = (0..8).map(|x| decode(&t, 0, x, 0, 4)).collect();
    assert_eq!(vec![0, 1, 2, 1, 0, 0, 0, 0], first);
    let pal = array(&dir.path().join("b.c"), "b_pal");
    assert_eq!(0x001F, word(&pal, 1)); // red
    assert_eq!(0x7C00, word(&pal, 2)); // blue
}

#[test]
fn output_files_and_bgr555() {
    let dir = tempfile::tempdir().unwrap();
    let idx = vec![vec![1u8; 8]; 8];
    let mut pal = vec![[0u8; 3]; 16];
    pal[1] = [248, 128, 8];
    let p = dir.path().join("c.png");
    png(&p, 8, &index_rows(&idx), 3, Some(&pal), false);
    convert(Mode::Tiles, &p, "thing", dir.path(), 1).unwrap();
    let h = std::fs::read_to_string(dir.path().join("thing.h")).unwrap();
    let c = std::fs::read_to_string(dir.path().join("thing.c")).unwrap();
    assert!(h.contains("#define THING_TILE_COUNT 1"), "{h}");
    assert!(h.contains("#define THING_TILES_SIZE 32"), "{h}");
    assert!(c.contains("const uint8_t thing_pal[32]"), "{c}");
    assert!(c.contains("0x00, 0x00, 0x1F, 0x06"), "{c}"); // r 31, g 16, b 1: 0x061F, low byte first
}

#[test]
fn more_than_16_colours_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let row: Vec<Vec<u8>> = (0..8u8).map(|i| vec![i * 10, 0, 0, 255]).chain((0..8u8).map(|i| vec![0, i * 10 + 5, 0, 255])).collect();
    let p = dir.path().join("d.png");
    png(&p, 16, &vec![row; 8], 6, None, false);
    let e = convert(Mode::Tiles, &p, "d", dir.path(), 1).unwrap_err();
    assert!(e.ends_with(": more than 15 colours besides the transparent one"), "{e}");
}

#[test]
fn a_size_not_a_multiple_of_8_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("e.png");
    png(&p, 12, &index_rows(&vec![vec![1u8; 12]; 8]), 3, Some(&[[0u8; 3]; 16]), false);
    let e = convert(Mode::Tiles, &p, "e", dir.path(), 1).unwrap_err();
    assert!(e.ends_with(": 12 x 8 is not a multiple of 8 x 8"), "{e}");
}

#[test]
fn mode7_map_tiles_and_first_colour() {
    let dir = tempfile::tempdir().unwrap();
    // 1024 x 16: tile row 0 has a pattern in tiles 0 and 2 (the same) and 1 (another), the rest colour 1;
    // row 1 all colour 2
    let mut idx: Vec<Vec<u8>> = (0..16).map(|y| vec![if y < 8 { 1 } else { 2 }; 1024]).collect();
    for y in 0..8 {
        for x in 0..8 {
            let v = ((x + y) % 3 + 1) as u8;
            idx[y][x] = v;
            idx[y][16 + x] = v;
            idx[y][8 + x] = if x == y { 3 } else { 1 };
        }
    }
    let pal = [[0, 0, 0], [248, 0, 0], [0, 248, 0], [0, 0, 248]];
    let p = dir.path().join("m7.png");
    png(&p, 1024, &index_rows(&idx), 3, Some(&pal), false);
    convert(Mode::Mode7, &p, "m7", dir.path(), 33).unwrap();
    let c = dir.path().join("m7.c");
    let map = array(&c, "m7_map");
    let tiles = array(&c, "m7_tiles");
    assert_eq!(256, map.len());
    assert_eq!(vec![0, 1, 0, 2], map[..4].to_vec());
    assert!(map[128..].iter().all(|&k| k == 3));
    assert_eq!(4 * 64, tiles.len()); // pattern, diagonal, all 1, all 2
    assert_eq!(33, tiles[0]); // index 1 -> CGRAM 33
    assert_eq!(35, tiles[64 + 9]); // the diagonal: index 3 at (1, 1)
    assert_eq!(6, array(&c, "m7_pal").len()); // indices 1..3
    let h = std::fs::read_to_string(dir.path().join("m7.h")).unwrap();
    assert!(h.contains("#define M7_PAL_FIRST 33") && h.contains("#define M7_MAP_SIZE 256") && h.contains("#define M7_TILES_SIZE 256"), "{h}");
}

#[test]
fn mode7_limits() {
    let dir = tempfile::tempdir().unwrap();
    let pal: Vec<[u8; 3]> = (0..=255u8).map(|i| [i, i, i]).collect();
    let p = dir.path().join("m7b.png");
    png(&p, 1024, &index_rows(&vec![vec![200u8; 1024]; 8]), 3, Some(&pal), false);
    let e = convert(Mode::Mode7, &p, "m", dir.path(), 100).unwrap_err(); // past 255
    assert!(e.ends_with(": palette index 200 from CGRAM colour 100 on goes past colour 255"), "{e}");
    let mut idx = vec![vec![1u8; 1024]; 24];
    for k in 0..384usize {
        // 384 tiles, all different
        idx[(k / 128) * 8][(k % 128) * 8] = (k / 32 + 1) as u8;
        idx[(k / 128) * 8][(k % 128) * 8 + 1] = (k % 32 + 1) as u8;
    }
    png(&p, 1024, &index_rows(&idx), 3, Some(&pal), false);
    let e = convert(Mode::Mode7, &p, "m", dir.path(), 1).unwrap_err(); // > 256 tiles
    assert!(e.contains(": more than 256 different tiles of 8 x 8"), "{e}");
    png(&p, 512, &index_rows(&vec![vec![1u8; 512]; 8]), 3, Some(&pal), false);
    let e = convert(Mode::Mode7, &p, "m", dir.path(), 1).unwrap_err(); // not 1024 wide
    assert!(e.ends_with(": 512 x 8; a mode 7 picture is 1024 wide and up to 1024 high, in whole tiles of 8 x 8"), "{e}");
}
