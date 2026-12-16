//! An argument file, `@file` or `--config file`: one option with its value per line, or a source file or folder,
//! its relative paths resolved against its folder. The cases are those of `dampf.ConfigFileTest`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use dampfr_codegen::driver::argument_file::{expand, sources};

/// A folder of its own for each call, emptied first: the tests run at once.
fn folder() -> PathBuf {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("argument_file").join(CALLS.fetch_add(1, Ordering::Relaxed).to_string());
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

fn at(dir: &Path, name: &str) -> String { dir.join(name).to_string_lossy().into_owned() }

fn write(dir: &Path, name: &str, text: &str) -> String {
    let path = dir.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, text).unwrap();
    path.to_string_lossy().into_owned()
}

/// The arguments of the file alone.
fn read(file: &str) -> Result<Vec<String>, String> { expand(&[format!("@{file}")]) }

fn strings(args: &[&str]) -> Vec<String> { args.iter().map(|a| a.to_string()).collect() }

#[test]
fn options_values_comments_and_quotes_are_read() {
    let dir = folder();
    let f = write(&dir, "game.args", r#"# a game
-I src
-I"lib include"
-D BB_DEBUG
-DLEVEL=3       # attached
--entry main
-o "build/game x.sfc"
--slowrom

src/main.c
"#);
    assert_eq!(read(&f).unwrap(), [
        "-I".into(), at(&dir, "src"), format!("-I{}", at(&dir, "lib include")), "-D".into(), "BB_DEBUG".into(),
        "-DLEVEL=3".into(), "--entry".into(), "main".into(), "-o".into(), at(&dir, "build/game x.sfc"), "--slowrom".into(),
        at(&dir, "src/main.c"),
    ]);
}

#[test]
fn relative_paths_are_resolved_against_the_files_folder() {
    let dir = folder();
    let f = write(&dir, "sub/game.args", "-I ../src\n--replace f=../asm/f.s\n--block-counts counts.txt\nmain.c\n/abs/x.c\n--lib ../lib/\n");
    assert_eq!(read(&f).unwrap(), [
        "-I".into(), at(&dir, "src"), "--replace".into(), format!("f={}", at(&dir, "asm/f.s")),
        "--block-counts".into(), at(&dir, "sub/counts.txt"), at(&dir, "sub/main.c"), "/abs/x.c".into(), "--lib".into(), at(&dir, "lib"),
    ]);
}

#[test]
fn the_file_goes_in_front_of_the_command_line() {
    let dir = folder();
    let f = write(&dir, "a.args", "-o x.sfc\n-I inc\n");
    // (dampfr's driver gives it the arguments after `build`; Java's kept the command in front)
    let args = expand(&strings(&["-I", "more", &format!("@{f}"), "-o", "y.sfc"])).unwrap();
    assert_eq!(args, ["-o".into(), at(&dir, "x.sfc"), "-I".into(), at(&dir, "inc"), "-I".into(), "more".into(), "-o".into(), "y.sfc".into()]);
    assert_eq!(expand(&strings(&["-I", "more", "--config", &f, "-o", "y.sfc"])).unwrap(), args);
}

#[test]
fn a_folder_stands_for_the_c_files_directly_in_it() {
    let dir = folder();
    for name in ["b.c", "a.c", "x.h", "debug/d.c"] {
        write(&dir, &format!("src/{name}"), "");
    }
    assert_eq!(sources(&at(&dir, "src")).unwrap(), [at(&dir, "src/a.c"), at(&dir, "src/b.c")]);
    assert_eq!(sources(&at(&dir, "src/x.h")).unwrap(), [at(&dir, "src/x.h")]);
}

#[test]
fn a_missing_file_or_folder_is_named() {
    let dir = folder();
    assert_eq!(sources(&at(&dir, "lib/snes")).unwrap_err(), format!("no such file or folder: {}", at(&dir, "lib/snes")));
}

#[test]
fn mistakes_are_reported_with_file_and_line() {
    for (text, expected) in [
        ("-I\n", "game.args:1: -I needs one value"),
        ("\n--entry main extra\n", "game.args:2: --entry needs one value"),
        ("a.c b.c\n", "game.args:1: one option with its value per line, or one file or folder"),
        ("@other.args\n", "game.args:1: an argument file may not name another"),
        ("--config other.args\n", "game.args:1: an argument file may not name another"),
        ("-o \"x.sfc\n", "game.args:1: a quote is not closed"),
    ] {
        let f = write(&folder(), "game.args", text);
        let e = read(&f).unwrap_err();
        assert!(e.ends_with(expected), "{text:?}: {e}");
    }
}

#[test]
fn one_file_per_call() {
    let dir = folder();
    let a = write(&dir, "a.args", "");
    let b = write(&dir, "b.args", "");
    let e = expand(&strings(&["build", &format!("@{a}"), &format!("@{b}")])).unwrap_err();
    assert!(e.starts_with("only one argument file per call"), "{e}");
    assert!(expand(&strings(&["build", &format!("@{}", at(&dir, "none.args"))])).is_err());
    assert!(expand(&strings(&["build", "--config"])).is_err());
}
