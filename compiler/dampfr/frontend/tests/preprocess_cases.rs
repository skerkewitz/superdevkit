//! Every case of `fixtures/preprocess/cases.txt` (PreprocessTest's, and every error the preprocessor has) gives the
//! text or the error that dampf's preprocessor gave, byte for byte, with LF and with CR LF line ends: the record in
//! `fixtures/preprocess/expected.txt`, written once from dampf (ADR-6HK7SJB9). Where dampf's preprocessor crashed,
//! dampfr's error is held here instead.

mod support;

use std::path::Path;

use dampfr_frontend::pp;

/// The cases where dampf's preprocessor itself crashes (a NumberFormatException) and dampfr reports an error at the
/// `#if`, with the error dampfr gives. clang reads `'\18'` as a constant of two characters, `'\1'` and `'8'`, with a
/// warning; dampfr refuses it.
const DAMPF_CRASHES: [(&str, &str); 2] = [
    ("if_bad_hex_character", "<dir>/if_bad_hex_character.c:1:2: error: invalid character constant '\\xg' in #if\n"),
    ("if_bad_octal_character", "<dir>/if_bad_octal_character.c:1:2: error: invalid character constant '\\18' in #if\n"),
];

fn fixtures() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/preprocess"))
}

/// The parts of a file of cases: after each line that starts with `//// `, the rest of that line and the text up to
/// the next such line.
fn parts(text: &str) -> Vec<(&str, &str)> {
    let starts: Vec<usize> = text.match_indices("//// ").map(|(i, _)| i).filter(|&i| i == 0 || text.as_bytes()[i - 1] == b'\n').collect();
    starts.iter().enumerate().map(|(k, &start)| {
        let part = &text[start + 5..starts.get(k + 1).copied().unwrap_or(text.len())];
        part.split_once('\n').unwrap_or((part, ""))
    }).collect()
}

/// A copy of the folder `from` in `to`.
fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let path = entry.unwrap().path();
        let target = to.join(path.file_name().unwrap());
        if path.is_dir() {
            copy(&path, &target);
        } else {
            std::fs::copy(&path, &target).unwrap();
        }
    }
}

/// What dampfr gives for every case, with these line ends: the text, or the error and a line end, the folder
/// written `<dir>`.
fn run_all(ends: &str) -> Vec<(String, String)> {
    let dir = support::folder(if ends == "\n" { "cases-lf" } else { "cases-crlf" });
    copy(&fixtures().join("files"), &dir);
    let cases = std::fs::read_to_string(fixtures().join("cases.txt")).unwrap();
    let place = dir.to_string_lossy().into_owned();
    parts(&cases).into_iter().map(|(head, text)| {
        let mut head = head.split(" | ");
        let name = head.next().unwrap().trim();
        let source = support::write(&dir, &format!("{name}.c"), &text.replace('\n', ends));
        let options = pp::Options {
            headers_dir: "<headers>".into(),
            include_dirs: vec![dir.join("inc").to_string_lossy().into_owned()],
            defines: head.map(str::to_string).collect(),
        };
        let out = pp::preprocess(&source, &options).unwrap_or_else(|e| format!("{e}\n"));
        (name.to_string(), out.replace(&place, "<dir>"))
    }).collect()
}

fn check(ends: &str) {
    let record = std::fs::read_to_string(fixtures().join("expected.txt")).unwrap();
    let expected: Vec<(&str, &str)> = parts(&record).into_iter().chain(DAMPF_CRASHES).collect();
    let mut differ = Vec::new();
    let cases = run_all(ends);
    for (name, out) in &cases {
        let mut wanted = expected.iter().filter(|(n, _)| n == name);
        let Some((_, wanted_text)) = wanted.next() else {
            differ.push(format!("{name}: not in expected.txt, nor among dampf's crashes"));
            continue;
        };
        assert!(wanted.next().is_none(), "{name} is expected twice");
        if out != wanted_text {
            let line = out.lines().zip(wanted_text.lines()).position(|(a, b)| a != b)
                .unwrap_or_else(|| out.lines().count().min(wanted_text.lines().count()));
            differ.push(format!("{name}, line {}:\n    dampf:  {:?}\n    dampfr: {:?}", line + 1,
                wanted_text.lines().nth(line), out.lines().nth(line)));
        }
    }
    // (every expected case is one of cases.txt: none was renamed or left behind)
    for (name, _) in &expected {
        assert!(cases.iter().any(|(n, _)| n == name), "{name} is expected but no case of cases.txt");
    }
    assert_eq!(cases.len(), 132, "the cases of cases.txt");
    assert!(differ.is_empty(), "{} of {} cases differ from dampf's record:\n{}", differ.len(), cases.len(), differ.join("\n"));
}

#[test]
fn every_case_gives_dampfs_text_or_error_with_lf() {
    check("\n");
}

#[test]
fn every_case_gives_dampfs_text_or_error_with_cr_lf() {
    check("\r\n");
}
