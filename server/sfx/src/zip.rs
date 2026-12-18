//! Zip files as Java's `ZipInputStream` reads them, for Krautrecker's songs: the local headers one after
//! another from the start, each entry's data right behind its header, the central directory never looked
//! at. The entries end where no local header follows: a file that is no zip has none, and what comes after
//! the last entry is not read. Every entry is read to its end, as `ZipInputStream` drains the entries a
//! caller skips, so a damaged entry fails the whole file even when its name is not wanted.
//!
//! The errors are `ZipException`'s words where Java throws one. Where Java throws another exception (the
//! file ending inside a header or a deflated entry, zlib's message for damaged deflate data, an entry name
//! that is not UTF-8, the sizes of ZIP64) the words are this reader's own (README.md lists them).

use miniz_oxide::inflate::TINFLStatus;
use miniz_oxide::inflate::core::{DecompressorOxide, decompress, inflate_flags};

const LOCAL: u32 = 0x0403_4b50;
const DESCRIPTOR: u32 = 0x0807_4b50;
const STORED: u16 = 0;
const DEFLATED: u16 = 8;
const ENCRYPTED: u16 = 1;
const HAS_DESCRIPTOR: u16 = 8;
const ZIP64_MAGIC: u64 = 0xFFFF_FFFF;

/// A file of the zip.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub name: String,
    pub data: Vec<u8>,
}

/// The entries of a zip in the order of their local headers.
pub fn entries(zip: &[u8]) -> Result<Vec<Entry>, String> {
    let mut entries = Vec::new();
    let mut at = 0;
    loop {
        // readLOC: fewer than 30 bytes or another signature end the entries
        let Some(header) = zip.get(at..at + 30) else {
            return Ok(entries);
        };
        if u32_at(header, 0) != LOCAL {
            return Ok(entries);
        }
        let flag = u16_at(header, 6);
        let method = u16_at(header, 8);
        let name_len = usize::from(u16_at(header, 26));
        let extra_len = usize::from(u16_at(header, 28));
        at += 30;
        let name = zip.get(at..at + name_len).ok_or("the zip ends inside a header")?;
        let name = String::from_utf8(name.to_vec()).map_err(|_| "an entry's name is not UTF-8".to_string())?;
        at += name_len;
        if flag & ENCRYPTED != 0 {
            return Err("encrypted ZIP entry not supported".into());
        }
        let descriptor = flag & HAS_DESCRIPTOR != 0;
        if descriptor && method != DEFLATED {
            return Err("only DEFLATED entries can have EXT descriptor".into());
        }
        let (crc, csize, size) =
            (u64::from(u32_at(header, 14)), u64::from(u32_at(header, 18)), u64::from(u32_at(header, 22)));
        if zip.len() - at < extra_len {
            return Err("the zip ends inside a header".into());
        }
        at += extra_len;
        if !descriptor && (csize == ZIP64_MAGIC || size == ZIP64_MAGIC) {
            return Err("ZIP64 entries are not read".into());
        }
        let data = match method {
            STORED => {
                if size == 0 {
                    Vec::new() // read gives the end at once, and no CRC is checked
                } else {
                    let rest = &zip[at..];
                    if (rest.len() as u64) < size {
                        return Err("unexpected EOF".into());
                    }
                    let data = rest[..size as usize].to_vec();
                    check_crc(crc, &data)?;
                    at += data.len();
                    data
                }
            }
            DEFLATED => {
                let (data, used) = inflate(&zip[at..])?;
                at += used;
                let (crc, csize, size) = if descriptor {
                    if data.len() as u64 > ZIP64_MAGIC || used as u64 > ZIP64_MAGIC {
                        return Err("ZIP64 entries are not read".into());
                    }
                    // Java reads 16 bytes, with or without the signature, and gives back 4 without it
                    let d = zip.get(at..at + 16).ok_or("the zip ends inside a data descriptor")?;
                    if u32_at(d, 0) == DESCRIPTOR {
                        at += 16;
                        (u64::from(u32_at(d, 4)), u64::from(u32_at(d, 8)), u64::from(u32_at(d, 12)))
                    } else {
                        at += 12;
                        (u64::from(u32_at(d, 0)), u64::from(u32_at(d, 4)), u64::from(u32_at(d, 8)))
                    }
                } else {
                    (crc, csize, size)
                };
                if size != data.len() as u64 {
                    return Err(format!("invalid entry size (expected {size} but got {} bytes)", data.len()));
                }
                if csize != used as u64 {
                    return Err(format!("invalid entry compressed size (expected {csize} but got {used} bytes)"));
                }
                check_crc(crc, &data)?;
                data
            }
            _ => return Err("invalid compression method".into()),
        };
        entries.push(Entry { name, data });
    }
}

fn check_crc(expected: u64, data: &[u8]) -> Result<(), String> {
    let got = crc32(data);
    if expected != u64::from(got) {
        return Err(format!("invalid entry CRC (expected 0x{expected:x} but got 0x{got:x})"));
    }
    Ok(())
}

/// Raw deflate data from the start of `input` to the end of its last block: the bytes and how many of the
/// input it took, as zlib counts them (the last block's last byte included, nothing after it).
fn inflate(input: &[u8]) -> Result<(Vec<u8>, usize), String> {
    let mut state = DecompressorOxide::new();
    let mut out = vec![0u8; (input.len() * 2).clamp(1024, 1 << 20)];
    let (mut read, mut written) = (0, 0);
    loop {
        let (status, used, made) = decompress(
            &mut state,
            &input[read..],
            &mut out,
            written,
            inflate_flags::TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF,
        );
        read += used;
        written += made;
        match status {
            TINFLStatus::Done => {
                out.truncate(written);
                return Ok((out, read));
            }
            TINFLStatus::HasMoreOutput => out.resize(out.len() * 2, 0),
            TINFLStatus::FailedCannotMakeProgress | TINFLStatus::NeedsMoreInput => {
                return Err("the zip ends inside a deflated entry".into());
            }
            _ => return Err("the deflated data of an entry is damaged".into()),
        }
    }
}

/// CRC-32 as zip files and `java.util.zip.CRC32` have it.
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A zip of one entry, by hand: a local header with these fields, the data, and a descriptor if given.
    fn zip(name: &str, flag: u16, method: u16, sizes: (u32, u32, u32), data: &[u8], descriptor: &[u8]) -> Vec<u8> {
        let mut z = Vec::new();
        z.extend_from_slice(&LOCAL.to_le_bytes());
        z.extend_from_slice(&20u16.to_le_bytes());
        z.extend_from_slice(&flag.to_le_bytes());
        z.extend_from_slice(&method.to_le_bytes());
        z.extend_from_slice(&[0; 4]);
        z.extend_from_slice(&sizes.0.to_le_bytes());
        z.extend_from_slice(&sizes.1.to_le_bytes());
        z.extend_from_slice(&sizes.2.to_le_bytes());
        z.extend_from_slice(&(name.len() as u16).to_le_bytes());
        z.extend_from_slice(&0u16.to_le_bytes());
        z.extend_from_slice(name.as_bytes());
        z.extend_from_slice(data);
        z.extend_from_slice(descriptor);
        z
    }

    #[test]
    fn crc32_is_the_zip_one() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn reads_stored_and_deflated_entries_and_stops_at_anything_else() {
        let text = b"the same words, the same words, the same words".repeat(20);
        let packed = miniz_oxide::deflate::compress_to_vec(&text, 6);
        let mut z = zip("a.bin", 0, STORED, (crc32(b"abc"), 3, 3), b"abc", &[]);
        z.extend(zip("b.json", 0, DEFLATED, (crc32(&text), packed.len() as u32, text.len() as u32), &packed, &[]));
        z.extend_from_slice(b"PK\x01\x02 the central directory");
        let e = entries(&z).unwrap();
        assert_eq!(e.len(), 2);
        assert_eq!((e[0].name.as_str(), e[0].data.as_slice()), ("a.bin", b"abc".as_slice()));
        assert_eq!(e[1].data, text);
        assert_eq!(entries(b"not a zip at all, but long enough for a header").unwrap(), vec![]);
        assert_eq!(entries(b"").unwrap(), vec![]);
    }

    #[test]
    fn reads_the_data_descriptor_with_and_without_its_signature() {
        let text = b"music".repeat(100);
        let packed = miniz_oxide::deflate::compress_to_vec(&text, 6);
        let fields = [crc32(&text), packed.len() as u32, text.len() as u32];
        let bare: Vec<u8> = fields.iter().flat_map(|f| f.to_le_bytes()).collect();
        let signed: Vec<u8> = DESCRIPTOR.to_le_bytes().into_iter().chain(bare.iter().copied()).collect();
        for d in [&signed, &bare] {
            let mut z = zip("s.bin", HAS_DESCRIPTOR, DEFLATED, (0, 0, 0), &packed, d);
            z.extend_from_slice(&[0; 4]); // Java reads 16 bytes for a descriptor without its signature
            assert_eq!(entries(&z).unwrap()[0].data, text);
        }
    }

    #[test]
    fn says_what_zip_exception_says() {
        let packed = miniz_oxide::deflate::compress_to_vec(b"abcd", 6);
        let n = packed.len() as u32;
        let cases: [(Vec<u8>, String); 7] = [
            (zip("a", 0, STORED, (1, 3, 3), b"abc", &[]), format!("invalid entry CRC (expected 0x1 but got 0x{:x})", crc32(b"abc"))),
            (zip("a", 0, STORED, (0, 9, 9), b"abc", &[]), "unexpected EOF".into()),
            (zip("a", 0, DEFLATED, (crc32(b"abcd"), n, 5), &packed, &[]), "invalid entry size (expected 5 but got 4 bytes)".into()),
            (zip("a", 0, DEFLATED, (crc32(b"abcd"), n + 1, 4), &packed, &[]),
                format!("invalid entry compressed size (expected {} but got {n} bytes)", n + 1)),
            (zip("a", ENCRYPTED, STORED, (0, 0, 0), b"", &[]), "encrypted ZIP entry not supported".into()),
            (zip("a", HAS_DESCRIPTOR, STORED, (0, 0, 0), b"", &[]), "only DEFLATED entries can have EXT descriptor".into()),
            (zip("a", 0, 12, (0, 0, 0), b"", &[]), "invalid compression method".into()),
        ];
        for (z, message) in cases {
            assert_eq!(entries(&z), Err(message));
        }
        // an empty stored entry is not checked
        assert_eq!(entries(&zip("a", 0, STORED, (7, 0, 0), b"", &[])).unwrap()[0].data, b"");
    }
}
