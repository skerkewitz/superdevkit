//! What the front end's tests share: C files in a folder of the test's own, and the front end on them.

#![allow(dead_code)] // each test file uses part of it

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use dampfr_frontend::front_end::{self, Checked, Error, Source};
use dampfr_frontend::pp;

/// A folder of its own for each call, emptied first: the tests of a file run at once.
pub fn folder(test: &str) -> PathBuf {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    let call = CALLS.fetch_add(1, Ordering::Relaxed);
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("frontend").join(format!("{test}-{call}"));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

/// Writes `text` to `name` in `folder`; returns its path.
pub fn write(folder: &std::path::Path, name: &str, text: &str) -> String {
    let path = folder.join(name);
    std::fs::write(&path, text).unwrap();
    path.to_string_lossy().into_owned()
}

/// The program of these files, with dampf's options and `-I` for the folder.
pub fn program(folder: &std::path::Path, paths: &[String]) -> Result<Checked, Vec<Error>> {
    let options = pp::Options { include_dirs: vec![folder.to_string_lossy().into_owned()], ..pp::Options::default() };
    let sources: Vec<Source> = paths.iter().map(|path| Source { path: path.clone(), options: options.clone() }).collect();
    front_end::program(&sources)
}

/// The program of one file with this text.
pub fn one(test: &str, text: &str) -> Result<Checked, Vec<Error>> {
    let folder = folder(test);
    let path = write(&folder, "t.c", text);
    program(&folder, &[path])
}

/// The errors of one file with this text; it must have some.
pub fn errors(test: &str, text: &str) -> Vec<Error> {
    match one(test, text) {
        Ok(_) => panic!("no error in {text}"),
        Err(errors) => errors,
    }
}
