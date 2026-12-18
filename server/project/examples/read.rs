//! `read superdevkit.toml VERSION [INSTALLATION]`: the Rust side of the gate `studioProjectDiff`
//! (server/studio.gradle.kts), whose Java side is `tests/read/Read.java`. It reads the project file's folder
//! as the command does and prints all it read, or the message; then the kit the project builds with, with
//! INSTALLATION as the folder of the command, and the programs found there. VERSION is the command's. Not a
//! program of the kit.

use std::fmt::Display;
use std::path::Path;
use std::process::ExitCode;

use superdevkit_project::{Kit, project};

/// A list as Java's `List.toString` writes it.
fn list<T: Display>(items: impl IntoIterator<Item = T>) -> String {
    format!("[{}]", items.into_iter().map(|x| x.to_string()).collect::<Vec<_>>().join(", "))
}

/// A value that may be null, as Java's string concatenation writes it.
fn or_null<T: Display>(v: Option<T>) -> String {
    v.map_or("null".to_string(), |v| v.to_string())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() < 2 || args.len() > 3 {
        println!("usage: read superdevkit.toml VERSION [INSTALLATION]");
        return ExitCode::from(2);
    }
    let version = &args[1];
    let installation = args.get(2).map(Path::new);
    let dir = Path::new(&args[0]).parent().unwrap_or(Path::new(""));
    let p = match project::read(dir, version) {
        Ok(p) => p,
        Err(e) => {
            println!("error: {e}");
            return ExitCode::FAILURE;
        }
    };
    println!("name: {}", p.name);
    println!("superdevkit: {}", or_null(p.version.as_ref()));
    println!("kit: {}", or_null(p.kit.as_ref()));
    println!("compiler: {}", p.compiler);
    println!("sram: {}", p.sram);
    println!("sources: {}", list(&p.sources));
    println!("include: {}", or_null(p.include.as_ref().map(list)));
    for g in &p.graphics {
        let mode = format!("{:?}", g.mode).to_lowercase();
        println!("graphic: {mode} {} {} {} {}", g.png, g.name, g.first, or_null(g.sprite.as_ref()));
    }
    for m in &p.maps {
        println!("map: {} {}", m.file, m.name);
    }
    println!("assets: {}", list(&p.assets));
    println!("sfx: {}", or_null(p.sfx.as_ref()));
    for t in &p.music {
        println!("music: {} {} {}", t.file, t.name, t.krautrecker());
    }
    println!("before: {}", list(&p.before));
    for target in ["snes", "linux", "win64", "web"] {
        println!("defines {target}: {}", list(p.defines_for(target)));
    }
    println!("include dirs: {}", list(p.include_dirs().iter().map(|d| d.display())));
    println!("generates: {}", p.generates());
    let k = match Kit::of(&p, installation, version) {
        Ok(k) => k,
        Err(e) => {
            println!("kit error: {e}");
            return ExitCode::SUCCESS;
        }
    };
    println!("kit home: {}", k.home.display());
    println!("dampf include: {}", k.dampf_include().display());
    let windows = cfg!(windows);
    for (program, found) in [
        ("dampfr", k.dampfr(installation, windows)),
        ("game", k.game(installation, windows)),
        ("studio", k.studio(installation, windows)),
    ] {
        match found {
            Ok(path) => println!("{program}: {}", path.display()),
            Err(e) => println!("{program}: {e}"),
        }
    }
    ExitCode::SUCCESS
}
