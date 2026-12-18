//! What the front end's tests share: C files in a folder of the test's own, and the front end on them.

#![allow(dead_code)] // each test file uses part of it

use std::path::PathBuf;
use std::sync::Mutex;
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

/// The repository's top folder.
pub fn top() -> PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().unwrap()
}

/// Every token of preprocessed text as `file:line token`, the place its line markers give it; the markers and
/// other lines that start with `#` (`#pragma`) are left out, and `main` names the text before the first marker.
/// Java: `OracleTest.placed`, with `SourceMap`.
pub fn placed(text: &str, main: &str) -> Result<Vec<String>, pp::Error> {
    let (mut file, mut line) = (main.to_string(), 1u32);
    let mut out = Vec::new();
    for l in text.split('\n') {
        if let Some((at, name)) = marker(l) {
            (file, line) = (name, at);
            continue;
        }
        if !l.trim_start().starts_with('#') {
            out.extend(pp::spellings(l)?.into_iter().map(|t| format!("{file}:{line} {t}")));
        }
        line += 1;
    }
    Ok(out)
}

/// The line and file of a line marker (`# 12 "file.c" 1`, `#line 12 "file.c"`), as Java's `SourceMap` reads it.
fn marker(l: &str) -> Option<(u32, String)> {
    let rest = l.strip_prefix('#')?.trim_start();
    let rest = rest.strip_prefix("line").filter(|r| r.starts_with(char::is_whitespace)).map_or(rest, str::trim_start);
    let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let at = rest[..digits].parse().ok()?;
    let name = rest[digits..].strip_prefix(char::is_whitespace)?.trim_start().strip_prefix('"')?;
    let (mut out, mut chars) = (String::new(), name.chars());
    loop {
        match chars.next()? {
            '"' => return Some((at, out.replace("\\\\", "\\").replace("\\\"", "\""))),
            '\\' => {
                out.push('\\');
                out.push(chars.next()?);
            }
            c => out.push(c),
        }
    }
}

/// `check` on every item, on as many threads as the machine has: the problems, in the order of the items, each
/// with its item's index.
pub fn in_parallel<T: Sync>(items: &[T], check: impl Fn(&T) -> Result<(), String> + Sync) -> Vec<(usize, String)> {
    let next = AtomicUsize::new(0);
    let problems = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism().map_or(4, |n| n.get()) {
            s.spawn(|| {
                loop {
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    let Some(item) = items.get(k) else { break };
                    if let Err(problem) = check(item) {
                        problems.lock().unwrap().push((k, problem));
                    }
                }
            });
        }
    });
    let mut problems = problems.into_inner().unwrap();
    problems.sort_by_key(|(k, _)| *k);
    problems
}
