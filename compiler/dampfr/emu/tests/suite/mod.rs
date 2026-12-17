//! Where the downloaded files of a SingleStepTests suite are: the folder of the suite's commit in
//! `emu/single-step-suites.txt`, under `$DAMPFR_SINGLE_STEP` or else `~/.cache/dampf/single-step`.
//! The build (`dampfrSingleStepSuites`) downloads them and sets `DAMPFR_SINGLE_STEP`; then they must be
//! there. A `cargo test` of its own runs them where they were downloaded before, and skips them otherwise.

use std::path::PathBuf;

/// The files of one opcode in the suite `name` ("65816" or "spc700"): the first 200,000 bytes of each,
/// the last test cut off. `None` if they were never downloaded and the build did not ask for them.
pub fn files(name: &str) -> Option<Vec<String>> {
    let pins = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/single-step-suites.txt")).unwrap();
    let line = pins.lines().map(str::split_whitespace).map(Iterator::collect::<Vec<_>>)
        .find(|fields| fields.first() == Some(&name)).unwrap_or_else(|| panic!("no suite {name} in single-step-suites.txt"));
    let (commit, file) = (line[2], line[3]);
    let required = std::env::var_os("DAMPFR_SINGLE_STEP");
    let root = required.clone().map_or_else(
        || PathBuf::from(std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).unwrap_or_default())
            .join(".cache/dampf/single-step"),
        PathBuf::from);
    let folder = root.join(format!("{name}-{commit}"));
    // (the download writes `complete` after its last file)
    if !folder.join("complete").is_file() {
        assert!(required.is_none(), "{} has not been downloaded: ./gradlew dampfrSingleStepSuites", folder.display());
        eprintln!("skipped: no {} (./gradlew dampfrSingleStepSuites downloads it)", folder.display());
        return None;
    }
    let name = |op: u8| file.rsplit('/').next().unwrap().replace("XX", &format!("{op:02x}"));
    Some((0..=255).map(|op| {
        let path = folder.join(name(op));
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    }).collect())
}
