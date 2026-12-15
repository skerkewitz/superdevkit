//! A game's `sfx.json` to its samples as C and a header with one name per effect (docs/sound.md): the
//! Java of `superdevkit.sfx.Sfx`, message for message and byte for byte. The format of the file:
//!
//! ```text
//! { "voices": 2,
//!   "sounds": [
//!     { "id": "jump", "priority": 1, "samples": [
//!         { "file": "jump.wav", "active": true,
//!           "rate": 16000, "treble": 6, "gain": 0, "trim": true, "volume": 100 } ] } ] }
//! ```
//!
//! An effect's number is its place in the list, its name the id in capitals with SFX_ in front. Of its
//! samples at most one is active; only that one is read and converted. An effect without an active sample
//! keeps its name and plays nothing. The build stops, with the line in the file, on an effect with two
//! active samples, an active sample whose file cannot be read, two effects with the same id, and active
//! samples that do not fit into the audio RAM next to the driver.

use std::collections::HashMap;
use std::path::Path;

use crate::conversion::{self, Settings};
use crate::json::{self, V, Value, get};
use crate::wav;

/// Where the samples go in the audio RAM (lib/sound/sfx_driver.h): from $0400 to the IPL ROM at $FFC0.
pub const SAMPLES_FROM: i32 = 0x0400;
pub const SAMPLES_TO: i32 = 0xFFC0;
/// The sample directory has one page: 64 entries of 4 bytes.
pub const MAX_SAMPLES: usize = 64;
/// No object of dampf is larger than a ROM bank's 32 KB.
pub const MAX_SAMPLE_BYTES: usize = 32 * 1024;

const FILE_KEYS: &[&str] = &["voices", "sounds"];
const SOUND_KEYS: &[&str] = &["id", "priority", "samples"];
const SAMPLE_KEYS: &[&str] = &["file", "active", "rate", "treble", "gain", "trim", "volume"];

/// The build cannot go on: every message names the file and the line.
#[derive(Debug, PartialEq)]
pub struct Failure(pub Vec<String>);

/// One sample of an effect, as the file has it.
#[derive(Debug, Clone, PartialEq)]
pub struct Sample {
    /// None when the file has no string there (an error was reported)
    pub file: Option<String>,
    pub active: bool,
    pub settings: Settings,
    pub volume: i32,
    pub line: usize,
}

/// One effect.
#[derive(Debug, Clone, PartialEq)]
pub struct Sound {
    pub id: Option<String>,
    pub priority: i32,
    pub samples: Vec<Sample>,
    pub line: usize,
}

impl Sound {
    pub fn active(&self) -> Option<&Sample> {
        self.samples.iter().find(|s| s.active)
    }

    /// The id as Java prints it ("null" when there is none).
    pub fn id_text(&self) -> &str {
        self.id.as_deref().unwrap_or("null")
    }
}

/// The whole file.
#[derive(Debug, Clone, PartialEq)]
pub struct Bank {
    pub voices: i32,
    pub sounds: Vec<Sound>,
}

/// Where the samples go: from `from` to `to` in the audio RAM, with at most `entries` in the sample
/// directory and `voices` voices; `music` the bank of the game's songs, or None with the kit's forwarding
/// driver; `why` what leaves that room, for the messages.
#[derive(Debug, Clone, PartialEq)]
pub struct Room {
    pub from: i32,
    pub to: i32,
    pub entries: usize,
    pub voices: i32,
    pub music: Option<String>,
    pub why: String,
}

impl Room {
    /// Without songs of Krautrecker's: the forwarding driver's layout.
    pub fn alone() -> Room {
        Room { from: SAMPLES_FROM, to: SAMPLES_TO, entries: MAX_SAMPLES, voices: 8, music: None, why: "next to the driver".into() }
    }
}

// ------------------------------------------------------------------ reading the file

/// Reads the text of an `sfx.json`; `where_` names it in the messages.
pub fn read(text: &str, where_: &str) -> Result<Bank, Failure> {
    let root = json::parse(text).map_err(|e| Failure(vec![format!("{where_}: {e}")]))?;
    let mut r = Reader { where_, errors: Vec::new() };
    let Some(top) = root.object() else {
        return Err(Failure(vec![format!(
            "{where_}:{}: the file is one object: {{ \"voices\": ..., \"sounds\": [...] }}",
            root.line
        )]));
    };
    r.unknown(top, FILE_KEYS, "the file");
    let voices = r.integer(top, "voices", 1, 8, 1);
    let mut sounds = Vec::new();
    match get(top, "sounds").and_then(|l| l.array().map(|a| (l, a))) {
        None => r.errors.push(format!("{where_}:{}: \"sounds\" is a list of the effects", root.line)),
        Some((list, items)) => {
            let mut seen: HashMap<String, usize> = HashMap::new();
            for v in items {
                let Some(o) = v.object() else {
                    r.errors.push(format!("{where_}:{}: an effect is an object {{ \"id\": ..., \"samples\": [...] }}", v.line));
                    continue;
                };
                r.unknown(o, SOUND_KEYS, "an effect");
                let id = r.string(o, "id", v.line);
                if let Some(id) = &id {
                    let id_line = get(o, "id").map_or(v.line, |x| x.line);
                    if !is_name(id) {
                        r.errors.push(format!(
                            "{where_}:{id_line}: the id \"{id}\" is not a name: small letters, digits and _, starting with a letter"
                        ));
                    }
                    if let Some(other) = seen.get(id) {
                        r.errors.push(format!("{where_}:{id_line}: two effects have the id \"{id}\" (the other on line {other})"));
                    } else {
                        seen.insert(id.clone(), id_line);
                    }
                }
                let priority = r.integer(o, "priority", 0, 255, 0);
                let id_text = id.clone().unwrap_or_else(|| "null".into());
                let mut samples = Vec::new();
                match get(o, "samples").and_then(Value::array) {
                    None => r.errors.push(format!(
                        "{where_}:{}: effect \"{id_text}\": \"samples\" is a list (it may be empty)",
                        v.line
                    )),
                    Some(list) => {
                        for sv in list {
                            if let Some(s) = r.sample(sv, &id_text) {
                                samples.push(s);
                            }
                        }
                    }
                }
                let active = samples.iter().filter(|s| s.active).count();
                if active > 1 {
                    r.errors.push(format!(
                        "{where_}:{}: effect \"{id_text}\" has {active} active samples; at most one is active",
                        v.line
                    ));
                }
                sounds.push(Sound { id, priority, samples, line: v.line });
            }
            if sounds.len() > 255 {
                r.errors.push(format!("{where_}:{}: {} effects; at most 255", list.line, sounds.len()));
            }
        }
    }
    if !r.errors.is_empty() {
        return Err(Failure(r.errors));
    }
    Ok(Bank { voices, sounds })
}

/// `[a-z][a-z0-9_]*`
pub fn is_name(s: &str) -> bool {
    let mut chars = s.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// Reads the members, collecting errors with the line.
struct Reader<'a> {
    where_: &'a str,
    errors: Vec<String>,
}

impl Reader<'_> {
    fn unknown(&mut self, o: &[(String, Value)], keys: &[&str], what: &str) {
        let mut known: Vec<&str> = keys.to_vec();
        known.sort_unstable();
        for (key, value) in o {
            if !keys.contains(&key.as_str()) {
                self.errors.push(format!(
                    "{}:{}: {what} has no \"{key}\" (known: {})",
                    self.where_,
                    value.line,
                    known.join(", ")
                ));
            }
        }
    }

    fn string(&mut self, o: &[(String, Value)], key: &str, line: usize) -> Option<String> {
        match get(o, key) {
            Some(Value { v: V::Str(s), .. }) => Some(s.clone()),
            other => {
                self.errors.push(format!("{}:{}: \"{key}\" is a string", self.where_, other.map_or(line, |v| v.line)));
                None
            }
        }
    }

    fn integer(&mut self, o: &[(String, Value)], key: &str, min: i32, max: i32, dflt: i32) -> i32 {
        let Some(v) = get(o, key) else { return dflt };
        if let V::Number(n) = &v.v
            && let Some(n) = n.whole_times(1)
            && (min..=max).contains(&n)
        {
            return n;
        }
        self.errors.push(format!("{}:{}: \"{key}\" is a whole number from {min} to {max}", self.where_, v.line));
        dflt
    }

    /// A number in steps of 0.5 between min and max, as half steps.
    fn halves(&mut self, o: &[(String, Value)], key: &str, min: i32, max: i32, dflt: i32) -> i32 {
        let Some(v) = get(o, key) else { return dflt * 2 };
        if let V::Number(n) = &v.v
            && let Some(n) = n.whole_times(2)
            && (min * 2..=max * 2).contains(&n)
        {
            return n;
        }
        self.errors.push(format!(
            "{}:{}: \"{key}\" is a number of dB in steps of 0.5 from {min} to {max}",
            self.where_, v.line
        ));
        dflt * 2
    }

    fn bool(&mut self, o: &[(String, Value)], key: &str, dflt: bool) -> bool {
        match get(o, key) {
            None => dflt,
            Some(Value { v: V::Bool(b), .. }) => *b,
            Some(v) => {
                self.errors.push(format!("{}:{}: \"{key}\" is true or false", self.where_, v.line));
                dflt
            }
        }
    }

    fn sample(&mut self, v: &Value, id: &str) -> Option<Sample> {
        let Some(o) = v.object() else {
            self.errors.push(format!(
                "{}:{}: effect \"{id}\": a sample is an object {{ \"file\": ..., ... }}",
                self.where_, v.line
            ));
            return None;
        };
        self.unknown(o, SAMPLE_KEYS, "a sample");
        let file = self.string(o, "file", v.line);
        let active = self.bool(o, "active", false);
        let rate = self.integer(o, "rate", 2000, 32000, 16000);
        let treble = self.halves(o, "treble", 0, 18, 0);
        let gain = self.halves(o, "gain", -18, 12, 0);
        let trim = self.bool(o, "trim", true);
        let volume = self.integer(o, "volume", 0, 127, 100);
        Some(Sample {
            file,
            active,
            settings: Settings { rate, treble_half_db: treble, gain_half_db: gain, trim },
            volume,
            line: v.line,
        })
    }
}

// ------------------------------------------------------------------ the build

/// An active sample, converted.
#[derive(Debug, Clone)]
pub struct Converted {
    /// the effect's place in the file
    pub sound: usize,
    pub sample: Sample,
    pub result: conversion::Result,
}

/// What [`build`] makes: the two files, the lines it reports, and how much of the audio RAM it uses.
#[derive(Debug, Clone)]
pub struct Built {
    pub header: String,
    pub source: String,
    pub lines: Vec<String>,
    pub bytes: usize,
}

/// Reads the file `json`, converts its active samples (their files relative to its folder) and makes
/// `NAME.c` and `NAME.h`.
pub fn build(json: &Path, name: &str, room: &Room) -> Result<Built, Failure> {
    if !is_name(name) {
        return Err(Failure(vec![format!("the name \"{name}\" is not a C name in small letters")]));
    }
    let where_ = json.display().to_string();
    let text = std::fs::read_to_string(json).map_err(|e| Failure(vec![format!("{where_}: {e}")]))?;
    let bank = read(&text, &where_)?;
    let dir = std::path::absolute(json).ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_default();
    let (done, errors) = convert_all(&bank, &dir, &where_, room, &mut |file, settings| {
        let bytes = std::fs::read(file)?;
        Ok(wav::read(&bytes).map(|w| conversion::convert(&w, settings)))
    });
    if !errors.is_empty() {
        return Err(Failure(errors));
    }
    let file_name = json.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let lines = report(&bank, &done, room);
    let total: usize = done.iter().map(|c| c.result.brr.len()).sum();
    Ok(Built {
        header: header(&bank, name, &file_name),
        source: source(&bank, &done, name, &file_name, room.music.as_deref()),
        lines,
        bytes: total,
    })
}

/// The lines the build prints after it made the C: each active sample with its size, rate and length, each
/// effect without one, and how much of the audio RAM they take.
pub fn report(bank: &Bank, done: &[Converted], room: &Room) -> Vec<String> {
    let total: usize = done.iter().map(|c| c.result.brr.len()).sum();
    let space = (room.to - room.from) as usize;
    let mut lines = Vec::new();
    for c in done {
        let r = &c.result;
        let clipped = if r.clipped > 0 { format!("  {} samples clipped by the gain", r.clipped) } else { String::new() };
        lines.push(format!(
            "{:<12} {:<16} {:>6} bytes  {:>5} kHz  {:>3} frames{clipped}",
            bank.sounds[c.sound].id_text(),
            c.sample.file.as_deref().unwrap_or("null"),
            r.brr.len(),
            java_fixed(f64::from(r.pitch) * 32000.0 / 4096.0 / 1000.0, 2),
            conversion::frames((r.brr.len() / 9) as i32, r.pitch),
        ));
    }
    for s in &bank.sounds {
        if s.active().is_none() {
            lines.push(format!("{:<12} disabled: no active sample", s.id_text()));
        }
    }
    lines.push(format!(
        "{total} bytes of {space} in the audio RAM ({} %)",
        java_fixed(100.0 * total as f64 / space as f64, 1)
    ));
    lines
}

/// How [`convert_all`] gets a sample converted: the WAV file and the settings, to the result, an error of
/// the WAV, or an error reading the file. (The studio's server keeps the results of files it has seen.)
pub type Converter<'a> = dyn FnMut(&Path, &Settings) -> std::io::Result<Result<conversion::Result, wav::FormatError>> + 'a;

/// Converts the active samples of a bank, their files relative to `dir`, and checks them as the build does:
/// the samples converted, and the errors, in the build's order and words (`where_` names the file).
pub fn convert_all(bank: &Bank, dir: &Path, where_: &str, room: &Room, convert: &mut Converter<'_>) -> (Vec<Converted>, Vec<String>) {
    let mut errors = Vec::new();
    let mut done: Vec<Converted> = Vec::new();
    for (index, s) in bank.sounds.iter().enumerate() {
        let Some(a) = s.active() else { continue };
        let file = a.file.clone().unwrap_or_default();
        let f = dir.join(&file);
        let r = match convert(&f, &a.settings) {
            Ok(Ok(r)) => r,
            Ok(Err(e)) => {
                errors.push(format!("{where_}:{}: effect \"{}\": {file}: {e}", a.line, s.id_text()));
                continue;
            }
            Err(e) => {
                let why = if f.exists() { e.to_string() } else { "no such file".into() };
                errors.push(format!("{where_}:{}: effect \"{}\": cannot read {file} ({why})", a.line, s.id_text()));
                continue;
            }
        };
        if r.brr.len() > MAX_SAMPLE_BYTES {
            errors.push(format!(
                "{where_}:{}: effect \"{}\": {file} makes {} bytes of BRR; a sample has at most {MAX_SAMPLE_BYTES} (a lower rate or a shorter sound)",
                a.line,
                s.id_text(),
                r.brr.len()
            ));
        }
        done.push(Converted { sound: index, sample: a.clone(), result: r });
    }
    errors.extend(room_errors(bank, &done, where_, room));
    (done, errors)
}

/// The errors of the room: too many samples, voices or bytes (the build's last checks).
pub fn room_errors(bank: &Bank, done: &[Converted], where_: &str, room: &Room) -> Vec<String> {
    let mut errors = Vec::new();
    if done.len() > room.entries {
        errors.push(format!(
            "{where_}: {} active samples; the sample directory has room for {} {}",
            done.len(),
            room.entries,
            room.why
        ));
    }
    if bank.voices > room.voices {
        errors.push(format!(
            "{where_}: the effects take {} voices; {} leaves {} (Krautrecker's reservedSfxVoices)",
            bank.voices, room.why, room.voices
        ));
    }
    let total: usize = done.iter().map(|c| c.result.brr.len()).sum();
    let space = (room.to - room.from) as usize;
    if total > space {
        let mut b = format!(
            "{where_}: the active samples are {total} bytes; the audio RAM has {space} {}. The largest:",
            room.why
        );
        let mut largest: Vec<&Converted> = done.iter().collect();
        largest.sort_by_key(|c| std::cmp::Reverse(c.result.brr.len())); // stable, as Java's sort
        for c in largest.into_iter().take(5) {
            b.push_str(&format!(
                "\n  {} ({}, line {}): {} bytes",
                bank.sounds[c.sound].id_text(),
                c.sample.file.as_deref().unwrap_or("null"),
                c.sample.line,
                c.result.brr.len()
            ));
        }
        errors.push(b);
    }
    errors
}

pub fn macro_name(id: &str) -> String {
    format!("SFX_{}", id.to_uppercase())
}

fn header(bank: &Bank, name: &str, file_name: &str) -> String {
    let guard = format!("{}_H", name.to_uppercase());
    let mut b = format!("/* generated from {file_name} by superdevkit sfx: do not edit */\n");
    b.push_str(&format!("#ifndef {guard}\n#define {guard}\n\n"));
    b.push_str("#include \"sdevkit/snes.h\"\n\n");
    let width = bank.sounds.iter().map(|s| macro_name(s.id_text()).len()).max().unwrap_or(0).max("SFX_COUNT".len());
    for (n, s) in bank.sounds.iter().enumerate() {
        b.push_str(&format!("#define {:<width$} {n}", macro_name(s.id_text())));
        if s.active().is_none() {
            b.push_str("   /* disabled: no active sample */");
        }
        b.push('\n');
    }
    b.push_str(&format!("#define {:<width$} {}\n\n", "SFX_COUNT", bank.sounds.len()));
    b.push_str(&format!("/* The effects for sdevkit_sfx_init(&{name}_bank), in game_init. */\n"));
    b.push_str(&format!("extern const sdevkit_sfx_bank {name}_bank;\n\n"));
    b.push_str("#endif\n");
    b
}

fn source(bank: &Bank, done: &[Converted], name: &str, file_name: &str, music: Option<&str>) -> String {
    let mut b = format!("/* generated from {file_name} by superdevkit sfx: do not edit */\n");
    b.push_str(&format!("#include \"{name}.h\"\n\n"));
    if let Some(music) = music {
        b.push_str("/* the game's songs, whose driver plays the effects (ADR-6G3HKN6P) */\n");
        b.push_str(&format!("extern const sdevkit_music_bank {music};\n\n"));
    }
    let mut number: HashMap<usize, usize> = HashMap::new();
    for (i, c) in done.iter().enumerate() {
        number.insert(c.sound, i);
        let brr = &c.result.brr;
        b.push_str(&format!(
            "/* {}: {}, {} blocks */\n",
            bank.sounds[c.sound].id_text(),
            c.sample.file.as_deref().unwrap_or("null"),
            brr.len() / 9
        ));
        b.push_str(&format!("static const uint8_t {name}_brr_{i}[{}] = {{", brr.len()));
        for (k, byte) in brr.iter().enumerate() {
            b.push_str(if k % 18 == 0 { "\n    " } else { " " });
            b.push_str(&format!("0x{byte:02X},"));
        }
        b.push_str("\n};\n\n");
    }
    let count = bank.sounds.len();
    let (mut sample, mut priority, mut volume, mut pitch, mut frames) = (vec![], vec![], vec![], vec![], vec![]);
    for (index, s) in bank.sounds.iter().enumerate() {
        priority.push(s.priority.to_string());
        match number.get(&index) {
            None => {
                sample.push("0xFF".to_string());
                volume.push("0".to_string());
                pitch.push("0".to_string());
                frames.push("0".to_string());
            }
            Some(&k) => {
                let r = &done[k].result;
                sample.push(k.to_string());
                volume.push(done[k].sample.volume.to_string());
                pitch.push(format!("0x{:04X}", r.pitch));
                frames.push(conversion::frames((r.brr.len() / 9) as i32, r.pitch).to_string());
            }
        }
    }
    let arrays = count.max(1); // C has no arrays of size 0
    let samples = done.len().max(1);
    table(&mut b, "uint8_t", &format!("{name}_sample"), arrays, &sample);
    table(&mut b, "uint8_t", &format!("{name}_priority"), arrays, &priority);
    table(&mut b, "uint8_t", &format!("{name}_volume"), arrays, &volume);
    table(&mut b, "uint16_t", &format!("{name}_pitch"), arrays, &pitch);
    table(&mut b, "uint16_t", &format!("{name}_frames"), arrays, &frames);
    let mut ptr: Vec<String> = (0..done.len()).map(|i| format!("{name}_brr_{i}")).collect();
    let mut size: Vec<String> = done.iter().map(|c| c.result.brr.len().to_string()).collect();
    if done.is_empty() {
        b.push_str(&format!("static const uint8_t {name}_brr_none[1] = {{ 0 }};\n"));
        ptr.push(format!("{name}_brr_none"));
        size.push("0".into());
    }
    table(&mut b, "uint8_t *const", &format!("{name}_brr"), samples, &ptr);
    table(&mut b, "uint16_t", &format!("{name}_brr_size"), samples, &size);
    b.push_str(&format!("\nconst sdevkit_sfx_bank {name}_bank = {{\n"));
    b.push_str(&format!("    {count}, {}, {},\n", bank.voices, done.len()));
    b.push_str(&format!("    {name}_sample, {name}_priority, {name}_volume, {name}_pitch, {name}_frames,\n"));
    b.push_str(&format!(
        "    {name}_brr, {name}_brr_size, {}\n}};\n",
        music.map_or("0".to_string(), |m| format!("&{m}"))
    ));
    b
}

fn table(b: &mut String, kind: &str, name: &str, size: usize, values: &[String]) {
    let values = if values.is_empty() { "0".to_string() } else { values.join(", ") };
    b.push_str(&format!("static const {kind} {name}[{size}] = {{ {values} }};\n"));
}

/// A number with `decimals` places as Java's `%.Nf` writes it: rounded half up on the number's exact
/// value. (Rust rounds a tie to even, which differs for values such as 0.125.)
pub fn java_fixed(v: f64, decimals: usize) -> String {
    // the exact decimal expansion of the double: 60 places are more than a double below 2^10 has
    let exact = format!("{:.60}", v.abs());
    let (int_part, frac) = exact.split_once('.').expect("a point");
    let mut digits: Vec<u8> = int_part.bytes().chain(frac.bytes().take(decimals)).map(|d| d - b'0').collect();
    if frac.as_bytes()[decimals] >= b'5' {
        let mut k = digits.len();
        loop {
            if k == 0 {
                digits.insert(0, 1);
                break;
            }
            k -= 1;
            if digits[k] == 9 {
                digits[k] = 0;
            } else {
                digits[k] += 1;
                break;
            }
        }
    }
    let split = digits.len() - decimals;
    let text: String = digits.iter().map(|d| char::from(b'0' + d)).collect();
    let sign = if v < 0.0 && digits.iter().any(|&d| d != 0) { "-" } else { "" };
    if decimals == 0 { format!("{sign}{text}") } else { format!("{sign}{}.{}", &text[..split], &text[split..]) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn javas_rounding_of_ties() {
        assert_eq!(java_fixed(0.125, 2), "0.13");
        assert_eq!(java_fixed(12.25, 1), "12.3");
        assert_eq!(java_fixed(15.625, 2), "15.63");
        assert_eq!(java_fixed(0.0, 1), "0.0");
        assert_eq!(java_fixed(99.96, 1), "100.0");
        assert_eq!(java_fixed(8.0, 2), "8.00");
    }

    #[test]
    fn errors_name_the_line() {
        let text = "{ \"voices\": 9,\n \"sounds\": [\n  { \"id\": \"Jump\", \"samples\": [] },\n  { \"id\": \"x\", \"samples\": [ { \"file\": \"a.wav\", \"active\": true }, { \"file\": \"b.wav\", \"active\": true, \"gain\": 0.25 } ], \"loud\": 1 }\n ] }";
        let e = read(text, "sfx.json").unwrap_err().0;
        assert_eq!(
            e,
            [
                "sfx.json:1: \"voices\" is a whole number from 1 to 8",
                "sfx.json:3: the id \"Jump\" is not a name: small letters, digits and _, starting with a letter",
                "sfx.json:4: an effect has no \"loud\" (known: id, priority, samples)",
                "sfx.json:4: \"gain\" is a number of dB in steps of 0.5 from -18 to 12",
                "sfx.json:4: effect \"x\" has 2 active samples; at most one is active",
            ]
        );
    }

    #[test]
    fn a_file_without_effects_still_builds() {
        let dir = std::env::temp_dir().join(format!("sfx-empty-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let json = dir.join("sfx.json");
        std::fs::write(&json, "{ \"voices\": 1, \"sounds\": [ { \"id\": \"quiet\", \"samples\": [] } ] }").unwrap();
        let b = build(&json, "sfx", &Room::alone()).unwrap();
        assert!(b.header.contains("#define SFX_QUIET 0   /* disabled: no active sample */"));
        assert!(b.source.contains("static const uint8_t sfx_brr_none[1] = { 0 };"));
        assert_eq!(b.lines.last().unwrap(), "0 bytes of 64448 in the audio RAM (0.0 %)");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
