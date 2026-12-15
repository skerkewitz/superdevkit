//! An argument file, `@file` or `--config file`: one option with its value per line, or a source
//! file or folder. Port of `dampf.ConfigFile`.

use std::fs;

use crate::driver::paths;

/// Options followed by a value.
const TAKES_VALUE: &[&str] = &["-I", "-D", "-o", "--entry", "--backend", "--assembler", "--block-counts", "--replace", "--sram", "--lib"];
/// Options whose value is a path.
const PATH_VALUE: &[&str] = &["-I", "-o", "--block-counts", "--lib"];

/// The arguments with the argument file, if one is named, read in: the file's arguments, then those
/// of the command line, which so add to them and win for an option with one value.
pub fn expand(args: &[String]) -> Result<Vec<String>, String> {
    let mut rest = Vec::new();
    let mut config: Option<String> = None;
    let mut args = args.iter();
    while let Some(a) = args.next() {
        let named = match a.strip_prefix('@') {
            _ if a == "--config" => args.next().ok_or("--config needs a file")?.as_str(),
            Some(name) if !name.is_empty() => name,
            _ => {
                rest.push(a.clone());
                continue;
            }
        };
        let named = paths::path(named);
        if let Some(first) = config {
            return Err(format!("only one argument file per call ({first} and {named})"));
        }
        config = Some(named);
    }
    let mut out = config.map_or(Ok(Vec::new()), |file| read(&file))?;
    out.extend(rest);
    Ok(out)
}

/// The arguments in the file, its relative paths resolved against its folder.
fn read(file: &str) -> Result<Vec<String>, String> {
    if !fs::metadata(file).is_ok_and(|m| m.is_file()) {
        return Err(format!("no argument file {file}"));
    }
    let text = fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))?;
    let resolve = |value: &str| match paths::parent(file) {
        Some(folder) if !paths::is_absolute(value) => paths::normalized(&paths::in_folder(&folder, value)),
        _ => value.to_string(),
    };
    let mut out = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let fail = |message: &str| Err(format!("{file}:{}: {message}", n + 1));
        let Some(words) = words(line) else { return fail("a quote is not closed") };
        let Some(first) = words.first().map(String::as_str) else { continue };
        if first == "--config" || first.starts_with('@') {
            return fail("an argument file may not name another");
        }
        if TAKES_VALUE.contains(&first) {
            let [_, value] = words.as_slice() else { return fail(&format!("{first} needs one value")) };
            out.push(first.to_string());
            out.push(match value.split_once('=') {
                _ if PATH_VALUE.contains(&first) => resolve(value),
                Some((function, path)) if first == "--replace" => format!("{function}={}", resolve(path)),
                _ => value.clone(),
            });
        } else if words.len() != 1 {
            return fail("one option with its value per line, or one file or folder");
        } else if let Some(folder) = first.strip_prefix("-I").filter(|f| !f.is_empty()) {
            out.push(format!("-I{}", resolve(folder)));
        } else if first.starts_with('-') {
            out.push(first.to_string());
        } else {
            out.push(resolve(first));
        }
    }
    Ok(out)
}

/// The words of a line: split at blanks, a double-quoted value as one word, `#` to the end; `None`
/// if a quote is not closed.
fn words(line: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quoted = false;
    for c in line.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                word.get_or_insert_default();
            }
            _ if quoted => word.get_or_insert_default().push(c),
            '#' if word.is_none() => break,
            c if c.is_whitespace() => words.extend(word.take()),
            _ => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    (!quoted).then_some(words)
}

/// The source files an argument names: a folder stands for the `.c` files directly in it.
pub fn sources(path: &str) -> Result<Vec<String>, String> {
    let path = paths::path(path);
    let meta = fs::metadata(&path).map_err(|_| format!("no such file or folder: {path}"))?;
    if !meta.is_dir() {
        return Ok(vec![path]);
    }
    let entries = fs::read_dir(&path).map_err(|e| format!("{path}: {e}"))?;
    let mut files: Vec<String> = entries.flatten().filter(|e| e.path().is_file())
        .map(|e| paths::in_folder(&path, &e.file_name().to_string_lossy()))
        .filter(|f| f.ends_with(".c")).collect();
    files.sort_by(|a, b| paths::compare(a, b));   // as Java sorts paths: on Windows without regard to case
    Ok(files)
}
