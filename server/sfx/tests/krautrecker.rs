//! KrautreckerTest (cli/src/test/java/superdevkit/sfx/KrautreckerTest.java), test for test: songs exported by
//! Krautrecker (ADR-6G3HKN6P), what the build reads from a zip, what it refuses, where the effects go in a
//! game with several songs, and the C it writes. The zip is the kit's check's (dev/music_check), Sprite Run
//! with 2 voices for the effects; the others are made from it, written as Java's ZipOutputStream writes them
//! (deflated, each with a data descriptor).

use std::path::{Path, PathBuf};

use superdevkit_sfx::bank::{self, Failure, Room};
use superdevkit_sfx::krautrecker::{self, Song};
use superdevkit_sfx::zip;

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn check_zip() -> PathBuf {
    repo().join("dev/music_check/assets/sprite_run.zip")
}

fn messages(r: Result<impl std::fmt::Debug, Failure>) -> Vec<String> {
    r.expect_err("a failure").0
}

#[test]
fn reads_the_song_as_its_manifest_says() {
    let s = krautrecker::read(&check_zip()).unwrap();
    assert_eq!(s.title, "Sprite Run");
    assert_eq!(s.driver.len(), 1323);
    assert_eq!(s.parts.iter().map(|p| p.address).collect::<Vec<_>>(), vec![0x0800, 0x2E00, 0x2F00]);
    assert_eq!(s.directory, 0x2E00);
    assert_eq!(s.first_free, 13);
    assert_eq!(s.free, 0x66F8);
    assert_eq!(s.effect_voices, 2, "voices 6 and 7");
    assert!(s.warnings.is_empty());
}

#[test]
fn refuses_another_port_interface() {
    let dir = tempfile::tempdir().unwrap();
    let z = variant(dir.path(), "port.zip", |m| m.replace("\"portInterface\": 1", "\"portInterface\": 2"), &[]);
    let m = messages(krautrecker::read(&z));
    assert!(m[0].contains("port interface 2") && m[0].contains("speaks 1"), "{m:?}");
}

#[test]
fn refuses_a_song_with_an_error_and_passes_its_warnings() {
    let dir = tempfile::tempdir().unwrap();
    let bad = variant(
        dir.path(),
        "bad.zip",
        |m| {
            m.replace(
                "\"diagnostics\": []",
                "\"diagnostics\": [{\"severity\": \"error\", \"kind\": \"aramOverBudget\", \"message\": \"too big\"}]",
            )
        },
        &[],
    );
    let m = messages(krautrecker::read(&bad));
    assert!(m[0].ends_with("Krautrecker: too big"), "{m:?}");
    let warned = variant(
        dir.path(),
        "warned.zip",
        |m| {
            m.replace(
                "\"diagnostics\": []",
                "\"diagnostics\": [{\"severity\": \"warning\", \"kind\": \"x\", \"message\": \"loud\"}]",
            )
        },
        &[],
    );
    assert_eq!(krautrecker::read(&warned).unwrap().warnings.len(), 1);
}

#[test]
fn refuses_a_zip_without_the_driver_or_with_other_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let none = variant(dir.path(), "none.zip", |m| m.to_string(), &[("driver.bin", &[])]);
    assert!(messages(krautrecker::read(&none))[0].contains("driver.bin"));
    let shorter = variant(dir.path(), "short.zip", |m| m.to_string(), &[("song.bin", &[0; 100])]);
    assert!(messages(krautrecker::read(&shorter))[0].contains("song.bin is not what manifest.json says"));
}

#[test]
fn the_effects_go_after_every_song_and_the_songs_share_their_driver() {
    let a = krautrecker::read(&check_zip()).unwrap();
    let b = Song {
        file: "b.zip".into(),
        title: "B".into(),
        first_free: 20,
        free: 0x7000,
        free_end: 0xC000,
        effect_voices: 1,
        warnings: vec![],
        ..a.clone()
    };
    let l = krautrecker::layout(&[&a, &b]).unwrap();
    assert_eq!(l.sfx_samples, 0x7000);
    assert_eq!(l.sfx_entry, 20);
    assert_eq!(l.end, 0xC000);
    assert_eq!(l.effect_voices, 1);
    assert_eq!(l.narrowest, "b.zip");
    let mut other = a.driver.clone();
    other[0] ^= 1;
    let c = Song {
        file: "c.zip".into(),
        title: "C".into(),
        driver: other,
        first_free: 13,
        free: 0x7000,
        free_end: 0xC000,
        effect_voices: 2,
        warnings: vec![],
        ..a.clone()
    };
    assert!(messages(krautrecker::layout(&[&a, &c]))[0].contains("driver.bin differs"));
}

#[test]
fn the_effects_must_fit_the_room_and_the_voices_the_songs_leave() {
    let dir = tempfile::tempdir().unwrap();
    let json = dir.path().join("sfx.json");
    let gem = repo().join("examples/steinschlag/assets/sfx/gem.wav").canonicalize().unwrap();
    let text = format!(
        r#"{{ "voices": 3, "sounds": [ {{ "id": "gem", "priority": 1, "samples": [
    {{ "file": "{}", "active": true, "rate": 22000, "treble": 0, "gain": 0, "trim": true, "volume": 90 }} ] }} ] }}
"#,
        gem.display().to_string().replace('\\', "/")
    );
    std::fs::write(&json, &text).unwrap();
    let room = Room { from: 0xF000, to: 0xF100, entries: 2, voices: 2, music: Some("music_bank".into()), why: "after the songs".into() };
    let m = messages(bank::build(&json, "sfx", &room));
    assert!(m.iter().any(|x| x.contains("the effects take 3 voices; after the songs leaves 2")), "{m:?}");
    assert!(m.iter().any(|x| x.contains("the audio RAM has 256 after the songs")), "{m:?}");
    std::fs::write(&json, text.replace("\"voices\": 3", "\"voices\": 2")).unwrap();
    let room = Room { from: 0x6000, to: 0xF000, entries: 51, voices: 2, music: Some("music_bank".into()), why: "after the songs".into() };
    let c = bank::build(&json, "sfx", &room).unwrap().source;
    assert!(c.contains("extern const sdevkit_music_bank music_bank;") && c.contains("sfx_brr_size, &music_bank\n};"), "{c}");
}

#[test]
fn writes_the_bank_with_a_song_per_zip_and_nothing_for_a_file() {
    let s = krautrecker::read(&check_zip()).unwrap();
    let l = krautrecker::layout(&[&s]).unwrap();
    let files = ["assets/sprite_run.zip".to_string(), "assets/title.ogg".to_string()];
    let c = krautrecker::source(&files, &[Some(s), None], Some(&l));
    assert!(c.contains("static const uint8_t music_driver[1323]"), "{}", &c[..200]);
    assert!(c.contains("{ 0x0800, 9549, music_0_0 }"), "the song at $0800");
    assert!(c.contains("{ 3, music_0_parts, 0x2E00 },"), "three parts, the directory at $2E00");
    assert!(c.contains("{ 0, 0, 0 },     /* assets/title.ogg: played on the desktop */"));
    assert!(c.contains("2, music_songs, music_driver, 1323, 0x66F8, 13\n};"), "the effects after the song");
    let none = krautrecker::source(&["assets/title.ogg".to_string()], &[None], None);
    assert!(none.contains("1, music_songs, 0, 0, 0, 0\n};") && !none.contains("music_driver"), "{none}");
}

/// The check's zip with its manifest changed and files replaced (an empty one leaves a file out).
fn variant(dir: &Path, name: &str, manifest: impl Fn(&str) -> String, replace: &[(&str, &[u8])]) -> PathBuf {
    let mut files = zip::entries(&std::fs::read(check_zip()).unwrap()).unwrap();
    for e in &mut files {
        if e.name == "manifest.json" {
            e.data = manifest(std::str::from_utf8(&e.data).unwrap()).into_bytes();
        }
        if let Some((_, data)) = replace.iter().find(|(n, _)| *n == e.name) {
            e.data = data.to_vec();
        }
    }
    let out = dir.join(name);
    std::fs::write(&out, zip_output_stream(files.iter().filter(|e| !e.data.is_empty()))).unwrap();
    out
}

/// A zip as `ZipOutputStream` writes it: every entry deflated, its sizes and CRC in a data descriptor after it.
fn zip_output_stream<'a>(entries: impl Iterator<Item = &'a zip::Entry>) -> Vec<u8> {
    let mut z = Vec::new();
    for e in entries {
        let packed = miniz_oxide::deflate::compress_to_vec(&e.data, 6);
        z.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        for v in [20u16, 8, 8, 0, 0] {
            z.extend_from_slice(&v.to_le_bytes()); // version, flag (descriptor), method, time, date
        }
        z.extend_from_slice(&[0; 12]); // CRC and sizes come after the data
        z.extend_from_slice(&(e.name.len() as u16).to_le_bytes());
        z.extend_from_slice(&0u16.to_le_bytes());
        z.extend_from_slice(e.name.as_bytes());
        z.extend_from_slice(&packed);
        for v in [0x0807_4b50, zip::crc32(&e.data), packed.len() as u32, e.data.len() as u32] {
            z.extend_from_slice(&v.to_le_bytes());
        }
    }
    z.extend_from_slice(&0x0605_4b50u32.to_le_bytes()); // the end of the central directory, which nobody reads
    z.extend_from_slice(&[0; 18]);
    z
}
