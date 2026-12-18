//! `music TRACK... out_dir`: the Rust side of the gate `studioMusicDiff` (server/studio.gradle.kts), whose
//! Java side is `tests/music/Music.java`. It reads the tracks that are zips as songs of Krautrecker's, as
//! the build's music step does, prints their warnings and sizes and where the effects go, and writes
//! `out_dir/music.c`; on an error it prints each message after "error: " and ends with 1. Not a program of
//! the kit: the command will do this in its music step.

use std::path::Path;
use std::process::ExitCode;

use superdevkit_sfx::bank::Failure;
use superdevkit_sfx::krautrecker::{self, Layout, Song};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 2 {
        println!("usage: music TRACK... out_dir");
        return ExitCode::from(2);
    }
    let (files, out) = args.split_at(args.len() - 1);
    match run(files) {
        Ok((songs, layout)) => {
            let out = Path::new(&out[0]);
            let source = krautrecker::source(files, &songs, layout.as_ref());
            if let Err(e) = std::fs::create_dir_all(out).and_then(|()| std::fs::write(out.join("music.c"), source)) {
                println!("error: {e}");
                return ExitCode::FAILURE;
            }
            ExitCode::SUCCESS
        }
        Err(Failure(messages)) => {
            for m in messages {
                println!("error: {m}");
            }
            ExitCode::FAILURE
        }
    }
}

fn run(files: &[String]) -> Result<(Vec<Option<Song>>, Option<Layout>), Failure> {
    let mut songs = Vec::new();
    for f in files {
        songs.push(if f.to_lowercase().ends_with(".zip") { Some(krautrecker::read(Path::new(f))?) } else { None });
    }
    let zips: Vec<&Song> = songs.iter().flatten().collect();
    if zips.is_empty() {
        return Ok((songs, None));
    }
    let layout = krautrecker::layout(&zips)?;
    for s in &zips {
        for w in &s.warnings {
            println!("    {w}");
        }
        let bytes: usize = s.parts.iter().map(|p| p.bytes.len()).sum();
        println!("    {}: \"{}\", {bytes} bytes from $0800 on", s.file, s.title);
    }
    println!(
        "effects: samples from ${:04X}, entries from {}, up to ${:04X}, {} voices; {} leaves the least",
        layout.sfx_samples, layout.sfx_entry, layout.end, layout.effect_voices, layout.narrowest
    );
    Ok((songs, Some(layout)))
}
