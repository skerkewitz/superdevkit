//! `superdevkit-game PROJECT OUT [--assets FOLDER]... [--level FILE NAME]...`: the asset files of the
//! project's folder PROJECT, in the FOLDERs of `[assets]`, to `OUT/assets.h` and `OUT/assets.c`; the level
//! files of `[levels]` with their C names. It prints what the C holds; on an error it prints the message
//! after "error: " and ends with 1.

use std::path::Path;
use std::process::ExitCode;

use superdevkit_game::{Input, LevelFile, build};

const USAGE: &str = "usage: superdevkit-game PROJECT OUT [--assets FOLDER]... [--level FILE NAME]...";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 2 {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    }
    let (root, out) = (Path::new(&args[0]), Path::new(&args[1]));
    let mut folders = Vec::new();
    let mut maps = Vec::new();
    let mut rest = args[2..].iter();
    while let Some(a) = rest.next() {
        match (a.as_str(), rest.next()) {
            ("--assets", Some(f)) => folders.push(f.clone()),
            ("--level", Some(file)) => match rest.next() {
                Some(name) => maps.push(LevelFile { file: file.clone(), name: name.clone() }),
                None => {
                    eprintln!("{USAGE}");
                    return ExitCode::from(2);
                }
            },
            _ => {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            }
        }
    }
    let written = build(&Input { root, folders: &folders, maps: &maps }).map_err(|f| f.0).and_then(|o| {
        std::fs::create_dir_all(out)
            .and_then(|()| write_if_changed(&out.join("assets.h"), &o.header))
            .and_then(|()| write_if_changed(&out.join("assets.c"), &o.source))
            .map(|()| o.summary)
            .map_err(|e| e.to_string())
    });
    match written {
        Ok(summary) => {
            println!("{summary}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Writes the file only when its text changes, so a build that follows sees it as new only then; through a
/// file beside it, so a reader never sees half of it.
fn write_if_changed(path: &Path, text: &str) -> std::io::Result<()> {
    if std::fs::read_to_string(path).is_ok_and(|old| old == text) {
        return Ok(());
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}
