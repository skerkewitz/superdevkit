//! dampfr's preprocessor against clang's (`clang -E`, the tests' reference on the PC, ADR-6FD2DGP0) on every C
//! file the kit compiles: the test programs, the examples and the library. Both must give the same tokens, and
//! every token the same file and line. A file clang cannot preprocess (a header the build generates first) must
//! fail in dampfr too, and the other way round. The cases are those of `dampf.frontend.pp.OracleTest`.

mod support;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use dampfr_frontend::pp;

/// The C files of a folder, without those that use `#embed`: there dampf and clang put the tokens of the data
/// (and the line after it) at different lines (ADR-6GHKSC00); the compile and exec tests still run them.
fn c_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut files: Vec<PathBuf> = entries.map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "c"))
        .filter(|p| !std::fs::read_to_string(p).unwrap().contains("#embed"))
        .collect();
    files.sort();
    files
}

/// Every C file of the comparison.
fn files(top: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for dir in ["compiler/dampf/src/test/resources/exec", "compiler/dampf/src/test/resources/spelling",
            "compiler/dampf/src/test/resources/style", "lib/snes"] {
        files.extend(c_files(&top.join(dir)));
    }
    let mut examples: Vec<PathBuf> = std::fs::read_dir(top.join("examples")).unwrap().map(|e| e.unwrap().path()).collect();
    examples.sort();
    for example in examples {
        files.extend(c_files(&example.join("src")));
    }
    files
}

/// What is wrong with the file, if anything.
fn compare(top: &Path, file: &Path) -> Result<(), String> {
    let headers = top.join("compiler/dampf/src/main/resources/dampf/include").display().to_string();
    let mut dirs = vec![top.join("lib/include").display().to_string(), top.join("lib/snes").display().to_string()];
    let generated = file.parent().unwrap().with_file_name("build").join("gen");
    if generated.is_dir() {
        dirs.push(generated.display().to_string());
    }
    let name = file.display().to_string();

    let clang = Command::new("clang")
        .args(["-E", "-std=c99", "-nostdinc", "-undef", "-D__DAMPF__=1", &format!("-I{headers}")])
        .args(dirs.iter().map(|d| format!("-I{d}")))
        .arg(&name)
        .output()
        .map_err(|e| format!("clang does not run ({e}); the test needs it"))?;
    let options = pp::Options { headers_dir: headers, include_dirs: dirs, ..pp::Options::default() };
    let ours = match pp::preprocess(&name, &options) {
        Ok(text) => text,
        Err(e) if clang.status.success() => return Err(format!("dampfr failed where clang did not: {e}")),
        Err(_) => return Ok(()),
    };
    if !clang.status.success() {
        return Err(format!("clang failed where dampfr did not: {}", String::from_utf8_lossy(&clang.stderr)));
    }
    let a = support::placed(&String::from_utf8(clang.stdout).unwrap(), &name).map_err(|e| format!("clang's text: {e}"))?;
    let b = support::placed(&ours, &name).map_err(|e| format!("dampfr's text: {e}"))?;
    if let Some(k) = (0..a.len().min(b.len())).find(|&k| a[k] != b[k]) {
        return Err(format!("token {k}: clang {}, dampfr {}", a[k], b[k]));
    }
    if a.len() != b.len() {
        return Err(format!("clang gives {} tokens, dampfr {}", a.len(), b.len()));
    }
    Ok(())
}

#[test]
fn the_same_tokens_on_the_same_lines_as_clang() {
    let top = support::top();
    let files = files(&top);
    // (all of them, not a folder that moved: there are 178)
    assert!(files.len() > 150, "only {} C files", files.len());
    let next = AtomicUsize::new(0);
    let problems = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism().map_or(4, |n| n.get()) {
            s.spawn(|| {
                while let Some(file) = files.get(next.fetch_add(1, Ordering::Relaxed)) {
                    if let Err(problem) = compare(&top, file) {
                        let problem = problem.replace(&format!("{}/", top.display()), "");
                        problems.lock().unwrap().push(format!("{}: {problem}", file.strip_prefix(&top).unwrap().display()));
                    }
                }
            });
        }
    });
    let mut problems = problems.into_inner().unwrap();
    problems.sort();
    assert!(problems.is_empty(), "{} of {} files differ from clang:\n{}", problems.len(), files.len(), problems.join("\n"));
}
