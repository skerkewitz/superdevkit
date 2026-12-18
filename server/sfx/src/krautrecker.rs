//! Songs exported by Krautrecker (ADR-6FYT4Z4T, ADR-6G3HKN6P): the zips of `[sound] music` read and checked
//! against the port interface the kit speaks and against each other, the sound effects placed after every
//! song, and the C of `music_bank`. The Java of `superdevkit.sfx.Krautrecker`, message for message and
//! byte for byte.
//!
//! A zip holds `manifest.json` (the versions, the audio RAM's layout, the voices) and the driver, the song,
//! its sample directory and its samples as the bytes for the audio RAM. The kit takes the driver through
//! the SPC700's boot code and the rest through the driver's loader, so it compiles no song itself. The
//! preview's WAVs and the `.spc` are not read.
//!
//! The numbers are Java's `int`s: sums wrap as they do there.

use std::collections::HashMap;
use std::path::Path;

use crate::bank::Failure;
use crate::json::{self, V, Value, get};
use crate::zip;

/// The port interface of Krautrecker's driver the kit's library speaks (lib/sound/sfx_voices.h).
pub const PORT_INTERFACE: i32 = 1;
const DRIVER: i32 = 0x0200;
const SONG: i32 = 0x0800;
/// No object of dampf is larger than a ROM bank's 32 KB.
const PART: usize = 32 * 1024;

/// Bytes for the audio RAM at an address.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub address: i32,
    pub bytes: Vec<u8>,
}

/// A song as its zip gives it: the driver, the parts in the order of their addresses (the song, its
/// directory, its samples), the directory's address and first free entry, the free range up to the echo
/// buffer, how many of the top voices it leaves to the effects, and its warnings.
#[derive(Debug, Clone, PartialEq)]
pub struct Song {
    pub file: String,
    pub title: String,
    pub driver: Vec<u8>,
    pub parts: Vec<Part>,
    pub directory: i32,
    pub first_free: i32,
    pub free: i32,
    pub free_end: i32,
    pub effect_voices: i32,
    pub warnings: Vec<String>,
}

/// Where the effects go in a game with these songs: after every song's samples and entries.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    pub sfx_samples: i32,
    pub sfx_entry: i32,
    pub end: i32,
    pub effect_voices: i32,
    pub narrowest: String,
}

/// Reads and checks a zip; its path names it in the messages.
pub fn read(zip: &Path) -> Result<Song, Failure> {
    let where_ = zip.display().to_string();
    let data = std::fs::read(zip).map_err(|e| fail(format!("{where_}: {e}")))?;
    read_bytes(&data, &where_)
}

/// Reads and checks the bytes of a zip; `where_` names it in the messages.
pub fn read_bytes(data: &[u8], where_: &str) -> Result<Song, Failure> {
    let mut files: HashMap<String, Vec<u8>> = HashMap::new();
    for e in zip::entries(data).map_err(|e| fail(format!("{where_}: not a zip ({e})")))? {
        if e.name.ends_with(".json") || e.name.ends_with(".bin") {
            files.insert(e.name, e.data);
        }
    }
    let Some(m) = files.get("manifest.json") else {
        return Err(fail(format!("{where_}: no manifest.json; is it a song exported by Krautrecker (Export for SNES)?")));
    };
    let manifest =
        json::parse(&String::from_utf8_lossy(m)).map_err(|e| fail(format!("{where_}: manifest.json: {e}")))?;
    let r = Manifest { where_, files: &files };
    let title = r.text(&manifest, "title")?;
    let port = r.number(&manifest, "portInterface")?;
    if port != PORT_INTERFACE {
        return Err(fail(format!(
            "{where_}: exported for port interface {port} of Krautrecker's driver; this kit speaks {PORT_INTERFACE} (Krautrecker 0.4.0)"
        )));
    }
    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    for d in r.list(&manifest, "diagnostics")? {
        let line = format!("{where_}: Krautrecker: {}", r.text(d, "message")?);
        if r.text(d, "severity")? == "error" {
            errors.push(line);
        } else {
            warnings.push(line);
        }
    }
    if !errors.is_empty() {
        return Err(Failure(errors));
    }
    let aram = r.member(&manifest, "aram")?;
    let driver = r.part(r.member(aram, "driver")?, DRIVER)?;
    let dir = r.member(aram, "directory")?;
    let directory = r.number(dir, "address")?;
    let first_free = r.number(dir, "firstFree")?;
    if directory & 0xFF != 0 || first_free > 64 {
        return Err(fail(format!(
            "{where_}: the sample directory at ${} with {first_free} entries is not a page of at most 64",
            hex(directory)
        )));
    }
    let mut parts = vec![
        Part { address: SONG, bytes: r.part(r.member(aram, "song")?, SONG)? },
        Part { address: directory, bytes: r.part(dir, directory)? },
    ];
    let samples = r.member(aram, "samples")?;
    let at = r.number(samples, "address")?;
    let all = r.part(samples, at)?;
    for (k, chunk) in all.chunks(PART).enumerate() {
        parts.push(Part { address: at.wrapping_add((k * PART) as i32), bytes: chunk.to_vec() });
    }
    let mut end = SONG;
    for p in &parts {
        if p.address < end {
            return Err(fail(format!("{where_}: its parts overlap at ${}", hex(p.address))));
        }
        end = p.address.wrapping_add(p.bytes.len() as i32);
    }
    let free = r.member(aram, "free")?;
    let free_from = r.number(free, "address")?;
    let free_end = free_from.wrapping_add(r.number(free, "bytes")?);
    if free_from < end || free_end > 0x10000 {
        return Err(fail(format!(
            "{where_}: its free range ${}-${} is not after its samples",
            hex(free_from),
            hex(free_end)
        )));
    }
    let effects = r.list(r.member(&manifest, "voices")?, "effects")?;
    let mut top = 0;
    while top < 8 && effects.iter().any(|x| matches!(&x.v, V::Number(n) if int_value(n) == 7 - top)) {
        top += 1;
    }
    Ok(Song {
        file: where_.to_string(),
        title,
        driver,
        parts,
        directory,
        first_free,
        free: free_from,
        free_end,
        effect_voices: top,
        warnings,
    })
}

/// The effects' place in a game with these songs: their samples after the samples of every song, their
/// entries after the entries of every song, up to the narrowest free range; a game's songs must all bring
/// the same driver.
pub fn layout(songs: &[&Song]) -> Result<Layout, Failure> {
    let Some(first) = songs.first() else {
        return Err(fail("no songs to lay out".into()));
    };
    let (mut samples, mut entry, mut end, mut voices) = (0, 0, 0x10000, 8);
    let mut narrowest = first.file.clone();
    for s in songs {
        if s.driver != first.driver {
            return Err(fail(format!(
                "{}: its driver.bin differs from {}'s; export the game's songs with the same Krautrecker",
                s.file, first.file
            )));
        }
        samples = samples.max(s.free);
        entry = entry.max(s.first_free);
        if s.free_end < end {
            end = s.free_end;
            narrowest = s.file.clone();
        }
        voices = voices.min(s.effect_voices);
    }
    Ok(Layout { sfx_samples: samples, sfx_entry: entry, end, effect_voices: voices, narrowest })
}

/// build/gen/music.c: `music_bank` for sdevkit_music_init, with a song per zip and nothing for the other
/// tracks (None), which the desktop plays from their files. `files` are the tracks as the project names
/// them; `layout` is the songs' and must be there when one of them is.
pub fn source(files: &[String], songs: &[Option<Song>], layout: Option<&Layout>) -> String {
    let mut b = String::from(
        "/* Generated by superdevkit build from superdevkit.toml's [sound] music. Do not edit. */\n#include \"music.h\"\n\n",
    );
    let any = songs.iter().flatten().next();
    if let Some(s) = any {
        bytes(&mut b, "music_driver", &s.driver);
    }
    let mut entries = Vec::new();
    for (t, song) in songs.iter().enumerate() {
        let Some(s) = song else {
            entries.push(format!("    {{ 0, 0, 0 }},     /* {}: played on the desktop */", comment(&files[t])));
            continue;
        };
        b.push_str(&format!("/* {}: {} */\n", comment(&files[t]), comment(&s.title)));
        let mut parts = Vec::new();
        for (k, p) in s.parts.iter().enumerate() {
            let name = format!("music_{t}_{k}");
            bytes(&mut b, &name, &p.bytes);
            parts.push(format!("    {{ 0x{:04X}, {}, {name} }}", p.address, p.bytes.len()));
        }
        b.push_str(&format!(
            "static const sdevkit_music_part music_{t}_parts[{}] = {{\n{}\n}};\n\n",
            parts.len(),
            parts.join(",\n")
        ));
        entries.push(format!("    {{ {}, music_{t}_parts, 0x{:04X} }},", s.parts.len(), s.directory));
    }
    b.push_str(&format!(
        "static const sdevkit_music_song music_songs[{}] = {{\n{}\n}};\n\n",
        songs.len(),
        entries.join("\n")
    ));
    b.push_str(&format!("const sdevkit_music_bank music_bank = {{\n    {}, music_songs, ", songs.len()));
    match any {
        None => b.push_str("0, 0, 0, 0\n};\n"),
        Some(s) => {
            let l = layout.expect("the layout of the songs");
            b.push_str(&format!("music_driver, {}, 0x{:04X}, {}\n}};\n", s.driver.len(), l.sfx_samples, l.sfx_entry));
        }
    }
    b
}

fn bytes(b: &mut String, name: &str, data: &[u8]) {
    b.push_str(&format!("static const uint8_t {name}[{}] = {{", data.len()));
    for (k, v) in data.iter().enumerate() {
        b.push_str(if k % 18 == 0 { "\n    " } else { " " });
        b.push_str(&format!("0x{v:02X},"));
    }
    b.push_str("\n};\n\n");
}

fn comment(s: &str) -> String {
    s.replace("*/", "* /")
}

/// A number as Java's `BigDecimal.intValue` gives it: the whole part, cut to its lowest 32 bits.
fn int_value(n: &json::Number) -> i32 {
    let plain = n.plain();
    let (negative, digits) = match plain.strip_prefix('-') {
        Some(d) => (true, d),
        None => (false, plain.as_str()),
    };
    // past a million digits of exponent `plain` writes "dE+n": a whole part of zero or with 2^32 in it
    let whole = match digits.split_once('E') {
        Some((d, e)) if e.starts_with('-') => {
            let keep = (d.len() as i64).saturating_add(e.parse::<i64>().unwrap_or(i64::MIN));
            if keep <= 0 { "" } else { &d[..keep as usize] }
        }
        Some(_) => "",
        None => digits.split('.').next().unwrap_or(""),
    };
    let mut v = 0u32;
    for c in whole.bytes() {
        v = v.wrapping_mul(10).wrapping_add(u32::from(c - b'0'));
    }
    let v = if negative { v.wrapping_neg() } else { v };
    v as i32
}

/// The manifest of one zip and the files beside it, with the Java's messages for what is missing.
struct Manifest<'a> {
    where_: &'a str,
    files: &'a HashMap<String, Vec<u8>>,
}

impl Manifest<'_> {
    /// A file of the zip that the manifest names, with its address and size as the manifest says.
    fn part(&self, entry: &Value, address: i32) -> Result<Vec<u8>, Failure> {
        let w = self.where_;
        let name = self.text(entry, "file")?;
        let Some(data) = self.files.get(&name) else {
            return Err(fail(format!("{w}: no {name}; Krautrecker exports a song its driver cannot play without it")));
        };
        if self.number(entry, "address")? != address || self.number(entry, "bytes")? != data.len() as i32 {
            return Err(fail(format!(
                "{w}: {name} is not what manifest.json says (at ${}, {} bytes)",
                hex(address),
                data.len()
            )));
        }
        if address.wrapping_add(data.len() as i32) > 0x10000 {
            return Err(fail(format!("{w}: {name} runs past the audio RAM")));
        }
        Ok(data.clone())
    }

    fn member<'v>(&self, o: &'v Value, key: &str) -> Result<&'v Value, Failure> {
        o.object()
            .and_then(|m| get(m, key))
            .ok_or_else(|| fail(format!("{}: manifest.json, line {}: no \"{key}\"", self.where_, o.line)))
    }

    /// Java's `intValueExact`: a fraction or a number past 32 bits ends the Java with an exception, which
    /// is a message here.
    fn number(&self, o: &Value, key: &str) -> Result<i32, Failure> {
        let v = self.member(o, key)?;
        let V::Number(n) = &v.v else {
            return Err(fail(format!("{}: manifest.json, line {}: \"{key}\" is not a number", self.where_, v.line)));
        };
        n.whole_times(1).ok_or_else(|| {
            fail(format!("{}: manifest.json, line {}: \"{key}\" is not a whole number of 32 bits", self.where_, v.line))
        })
    }

    fn text(&self, o: &Value, key: &str) -> Result<String, Failure> {
        let v = self.member(o, key)?;
        let V::Str(s) = &v.v else {
            return Err(fail(format!("{}: manifest.json, line {}: \"{key}\" is not a string", self.where_, v.line)));
        };
        Ok(s.clone())
    }

    /// A list; where the Java casts something else and ends with an exception, a message.
    fn list<'v>(&self, o: &'v Value, key: &str) -> Result<&'v [Value], Failure> {
        let v = self.member(o, key)?;
        v.array()
            .ok_or_else(|| fail(format!("{}: manifest.json, line {}: \"{key}\" is not a list", self.where_, v.line)))
    }
}

/// `%04X` of a Java int: a negative one in 32 bits.
fn hex(v: i32) -> String {
    format!("{v:04X}")
}

fn fail(message: String) -> Failure {
    Failure(vec![message])
}
