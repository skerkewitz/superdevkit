//! dampfr's ROM and timing report of each program in `mutants-programs.txt` must be dampf's. dampf's are in the
//! folder that `DAMPFR_REFERENCE` names: `./gradlew dampfrMutants` makes them, and then runs this test for each
//! mutant of dampfr, so that a change of the code dampfr writes counts as caught.
//!
//! Both compile from the top of the tree with the same relative paths: the timing report names a function's file
//! of assembly by the C file's folder.
//!
//! It is ignored otherwise: the gates (dampfrRomDiff and the others) compare far more programs with dampf.

use std::path::{Path, PathBuf};
use std::process::Command;

#[test]
#[ignore = "needs dampf's files in DAMPFR_REFERENCE; ./gradlew dampfrMutants makes them and runs it"]
fn the_files_of_dampf() {
    let reference = PathBuf::from(std::env::var("DAMPFR_REFERENCE").expect("DAMPFR_REFERENCE names the folder with dampf's files"));
    let top = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let list = std::fs::read_to_string(top.join("compiler/dampfr/codegen/mutants-programs.txt")).expect("the list of programs");
    let programs: Vec<&str> = list.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).collect();
    let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join("against_dampf");
    let wrong: Vec<String> = std::thread::scope(|scope| {
        let runs: Vec<_> = programs.iter().map(|program| {
            let (top, out, reference) = (&top, &out, &reference);
            scope.spawn(move || compare(top, program, out, reference))
        }).collect();
        runs.into_iter().filter_map(|run| run.join().expect("a comparison does not panic")).collect()
    });
    assert!(wrong.is_empty(), "not dampf's files:\n{}", wrong.join("\n"));
}

/// What is not dampf's in what dampfr makes of `program`, if anything.
fn compare(top: &Path, program: &str, out: &Path, reference: &Path) -> Option<String> {
    let name = Path::new(program).file_stem().expect("a file").to_string_lossy().into_owned();
    let folder = out.join(&name);
    std::fs::create_dir_all(&folder).expect("a folder for the files");
    let run = Command::new(env!("CARGO_BIN_EXE_dampfr"))
        .current_dir(top)
        .args(["compile", "-I", "lib/include", "--entry", "test_main"])
        .arg("-o").arg(folder.join(format!("{name}.sfc"))).arg(program)
        .output().expect("dampfr runs");
    if !run.status.success() {
        return Some(format!("{program}: {}, {}", run.status, String::from_utf8_lossy(&run.stderr).lines().next().unwrap_or("")));
    }
    for file in [format!("{name}.sfc"), format!("{name}.timing.txt")] {
        let ours = std::fs::read(folder.join(&file)).ok();
        if ours.is_none() || ours != std::fs::read(reference.join(&file)).ok() {
            return Some(format!("{program}: {file}"));
        }
    }
    None
}
