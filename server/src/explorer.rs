//! The compiler explorer's view of the project's code (docs/archive/brainstorm/studio-compiler-explorer_2026-12-17.md,
//! ADR-6HGBK23G): what the last build wrote, read again for one function. The listing (`build/snes/NAME.s`) has
//! one section a function with its code, each C line as a header with its cycles and the instructions below it;
//! the timing report (`NAME.timing.txt`) has every function's best and worst case and, for a function inlined at
//! every call, the lines it stands on, under which its copies are in its callers. The page compiles nothing:
//! it asks for a build when a file is saved, and reads this.
//!
//! Paths reach the page as the project's (`src/game.c`, `build/gen/assets.c`) or, for the kit's files, from its
//! `lib/` or `include/` on, marked `(kit) `: never a path of this machine.

use std::path::{Component, Path, PathBuf};

use axum::Json;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};

use crate::AppState;
use crate::sound::refuse;

/// Where the build writes the listing and the timing report.
const BUILT: &str = "build/snes";

// --- the listing --------------------------------------------------------------------------------------------

/// A function's section of the listing.
#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    pub label: String,
    /// where its definition is, as the header names it, and the line
    pub at: Option<(String, u32)>,
    pub blocks: Vec<Block>,
}

/// The code of one C line: its header and what follows until the next.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Block {
    /// the file of its first `.dbg line`, as written (relative to the listing's folder)
    pub file: Option<String>,
    pub header: Option<Header>,
    pub code: Vec<Code>,
}

/// `; actors.c:307   scatter = ...   [ 262 mc + calls ]`
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Header {
    /// the file's name as the header has it
    pub name: String,
    pub line: u32,
    pub text: String,
    /// the line's sum, `262 mc + calls`; none on a line with a label inside it
    pub cost: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// an instruction
    Op,
    Label,
    /// an assembler directive
    Directive,
    /// the MIR an instruction comes from, or another comment
    Note,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Code {
    pub kind: Kind,
    pub text: String,
    /// an instruction's master cycles: `34`, `12/18` (a branch not taken, taken), `48-52`
    pub cycles: Option<String>,
}

/// The sections of the listing, in its order.
pub fn sections(listing: &str) -> Vec<Section> {
    let mut out: Vec<Section> = vec![];
    let mut open = false;
    for line in listing.lines() {
        if let Some(rest) = line.strip_prefix("; ---- ") {
            let (label, at) = match rest.split_once(char::is_whitespace) {
                Some((label, place)) => (label, definition(place.trim())),
                None => (rest, None),
            };
            out.push(Section { label: label.to_string(), at, blocks: vec![Block::default()] });
            open = true;
            continue;
        }
        if !open {
            continue;
        }
        let section = out.last_mut().expect("open");
        let trimmed = line.trim();
        if trimmed.starts_with(".endproc") {
            open = false;
            continue;
        }
        if let Some(header) = header(line) {
            section.blocks.push(Block { header: Some(header), ..Block::default() });
            continue;
        }
        let block = section.blocks.last_mut().expect("a block");
        if trimmed.is_empty() || trimmed.starts_with(".segment") || trimmed.starts_with(".proc") {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix(".dbg") {
            if let Some(file) = rest.trim().strip_prefix("line,").and_then(|r| r.trim().strip_prefix('"')).and_then(|r| r.split('"').next()) {
                block.file.get_or_insert_with(|| file.to_string());
            }
            continue;
        }
        block.code.push(code(line));
    }
    for s in &mut out {
        // the block before the first C line: the entry's label, if nothing else
        if s.blocks.first().is_some_and(|b| b.header.is_none() && b.code.is_empty()) {
            s.blocks.remove(0);
        }
    }
    out
}

/// `(path/actors.c:301:6)`: the path and the line.
fn definition(place: &str) -> Option<(String, u32)> {
    let inner = place.strip_prefix('(')?.strip_suffix(')')?;
    let (rest, _column) = inner.rsplit_once(':')?;
    let (path, line) = rest.rsplit_once(':')?;
    Some((path.to_string(), line.parse().ok()?))
}

fn header(line: &str) -> Option<Header> {
    let rest = line.strip_prefix("; ")?;
    let (place, text) = rest.split_once(char::is_whitespace)?;
    let (name, number) = place.rsplit_once(':')?;
    let line_number: u32 = number.parse().ok()?;
    let text = text.trim_end();
    let (text, cost) = match text.strip_suffix(']').and_then(|t| t.rsplit_once(" [ ")) {
        Some((t, cost)) => (t.trim(), Some(cost.trim().to_string())),
        None => (text.trim(), None),
    };
    Some(Header { name: name.to_string(), line: line_number, text: text.to_string(), cost })
}

fn code(line: &str) -> Code {
    let trimmed = line.trim();
    if !line.starts_with(char::is_whitespace) && trimmed.ends_with(':') {
        return Code { kind: Kind::Label, text: trimmed.to_string(), cycles: None };
    }
    if let Some(note) = trimmed.strip_prefix(';') {
        return Code { kind: Kind::Note, text: note.trim().to_string(), cycles: None };
    }
    if trimmed.starts_with('.') {
        return Code { kind: Kind::Directive, text: trimmed.to_string(), cycles: None };
    }
    let (op, comment) = match trimmed.find(';') {
        Some(i) => (&trimmed[..i], &trimmed[i + 1..]),
        None => (trimmed, ""),
    };
    let cycles = comment.split_whitespace().last().filter(|c| c.chars().all(|ch| ch.is_ascii_digit() || ch == '/' || ch == '-'));
    Code { kind: Kind::Op, text: op.trim_end().to_string(), cycles: cycles.map(str::to_string) }
}

// --- the timing report --------------------------------------------------------------------------------------

/// A function's row of the timing report.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub label: String,
    pub best: String,
    pub worst: String,
    /// what stands in brackets behind the label
    pub note: Option<String>,
    /// for a function inlined at every call: its file's name and its lines (`assets.c`, 261, 285)
    pub inlined: Option<(String, u32, u32)>,
    /// its most expensive lines
    pub hot: Vec<Hot>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Hot {
    pub name: String,
    pub line: u32,
    pub cost: String,
    pub text: String,
}

const INLINED: &str = "inlined at every call, no code of its own";

/// The functions' rows, in the report's order (the most expensive first).
pub fn rows(report: &str) -> Vec<Row> {
    let mut out: Vec<Row> = vec![];
    for line in report.lines() {
        if line.starts_with('#') || line.len() < 28 || !line.is_char_boundary(27) {
            continue;
        }
        let (first, second, rest) = (line[..12].trim(), line[13..25].trim(), line[27..].trim());
        if first.is_empty() {
            // under a function, one of its lines: `   1808    game.c:81   sum = ...`
            let (Some(row), Some((place, text))) = (out.last_mut(), rest.split_once(char::is_whitespace)) else { continue };
            let Some((name, number)) = place.rsplit_once(':') else { continue };
            if let Ok(n) = number.parse() {
                row.hot.push(Hot { name: name.to_string(), line: n, cost: second.to_string(), text: text.trim().to_string() });
            }
            continue;
        }
        let (label, note) = match rest.split_once(char::is_whitespace) {
            Some((label, note)) => (label, note.trim().strip_prefix('(').and_then(|n| n.strip_suffix(')')).map(str::to_string)),
            None => (rest, None),
        };
        if !label.starts_with('_') {
            continue;
        }
        let inlined = note.as_deref().filter(|n| n.contains(INLINED)).and_then(inlined_lines);
        out.push(Row { label: label.to_string(), best: first.to_string(), worst: second.to_string(), note, inlined, hot: vec![] });
    }
    out
}

/// `...; inlined at every call, no code of its own; assets.c:261-285`
fn inlined_lines(note: &str) -> Option<(String, u32, u32)> {
    let last = note.rsplit("; ").next()?;
    let (name, lines) = last.rsplit_once(':')?;
    let (first, end) = lines.split_once('-')?;
    Some((name.to_string(), first.parse().ok()?, end.parse().ok()?))
}

// --- the project's view of them -----------------------------------------------------------------------------

/// A function, as the page's list has it.
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Function {
    pub label: String,
    /// its C name
    pub name: String,
    /// its file, as the page names it (`src/game.c`, `(kit) lib/snes/snes.c`)
    pub file: Option<String>,
    /// the lines it stands on: from its definition to its last line of code, or to its closing brace if it is
    /// inlined at every call
    pub first: Option<u32>,
    pub last: Option<u32>,
    pub best: Option<String>,
    pub worst: Option<String>,
    pub note: Option<String>,
    pub inlined: bool,
    pub hot: Vec<Hot>,
}

/// What the explorer's list shows.
#[derive(Serialize, Debug)]
pub struct Overview {
    /// the listing read, from the project's folder; none before the first build
    pub listing: Option<String>,
    /// when it was written, in milliseconds since 1970
    pub built: Option<u64>,
    pub functions: Vec<Function>,
}

/// A block of code as the page shows it.
#[derive(Serialize, Debug, PartialEq)]
pub struct Shown {
    pub file: Option<String>,
    pub line: Option<u32>,
    pub text: Option<String>,
    pub cost: Option<String>,
    pub code: Vec<Code>,
}

/// The code of a function: its own section, or for a function inlined at every call each of its copies.
#[derive(Serialize, Debug, PartialEq)]
pub struct Copy {
    /// the function the copy is in; none for the function's own code
    pub caller: Option<String>,
    pub blocks: Vec<Shown>,
}

#[derive(Serialize, Debug)]
pub struct Detail {
    pub function: Function,
    /// its C lines, first to last
    pub source: Vec<SourceLine>,
    pub copies: Vec<Copy>,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct SourceLine {
    pub line: u32,
    pub text: String,
}

/// The listing and the report, read with the project's paths.
pub struct Explorer {
    root: PathBuf,
    /// the listing's folder, which its `.dbg` paths start from
    folder: PathBuf,
    pub listing: String,
    pub built: Option<u64>,
    pub sections: Vec<Section>,
    pub rows: Vec<Row>,
}

impl Explorer {
    /// What the last build wrote, or None before the first: the newest timing report, and its listing, `NAME.s`, or
    /// in parts `NAME_1.s`, `NAME_2.s`, ... when the ROM has more than one module.
    pub fn read(root: &Path) -> Option<Explorer> {
        let folder = root.join(BUILT);
        let entries: Vec<PathBuf> = std::fs::read_dir(&folder).ok()?.flatten().map(|e| e.path()).collect();
        let modified = |p: &Path| p.metadata().and_then(|m| m.modified()).ok();
        let report = entries
            .iter()
            .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().ends_with(".timing.txt")))
            .max_by_key(|p| modified(p))?;
        let name = report.file_name()?.to_string_lossy().trim_end_matches(".timing.txt").to_string();
        let parts = listing_parts(&name, entries.iter().filter_map(|p| p.file_name().map(|n| n.to_string_lossy().to_string())));
        if parts.is_empty() {
            return None;
        }
        let mut text = String::new();
        for part in &parts {
            text.push_str(&std::fs::read_to_string(folder.join(part)).ok()?);
            text.push('\n');
        }
        let built = parts.iter().chain([&format!("{name}.timing.txt")]).filter_map(|p| modified(&folder.join(p))).max();
        let built = built.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64);
        let listing = parts.iter().map(|p| format!("{BUILT}/{p}")).collect::<Vec<_>>().join(", ");
        Some(Explorer::new(root, &folder, listing, built, &text, &std::fs::read_to_string(report).ok()?))
    }

    pub fn new(root: &Path, folder: &Path, listing: String, built: Option<u64>, text: &str, report: &str) -> Explorer {
        Explorer {
            root: normal(root),
            folder: normal(folder),
            listing,
            built,
            sections: sections(text),
            rows: rows(report),
        }
    }

    /// A path of the listing on this machine: an absolute one as it is, a `.dbg` path from the listing's folder.
    fn real(&self, written: &str) -> PathBuf {
        let p = Path::new(written);
        normal(&if p.is_absolute() { p.to_path_buf() } else { self.folder.join(p) })
    }

    /// The name the page sees.
    pub fn shown(&self, written: &str) -> String {
        let real = self.real(written);
        if let Ok(rel) = real.strip_prefix(&self.root) {
            return rel.to_string_lossy().replace('\\', "/");
        }
        let text = real.to_string_lossy().replace('\\', "/");
        for mark in ["/lib/", "/include/"] {
            if let Some(i) = text.rfind(mark) {
                return format!("(kit) {}", &text[i + 1..]);
            }
        }
        real.file_name().map_or(text.clone(), |n| n.to_string_lossy().to_string())
    }

    fn base(written: &str) -> &str {
        written.rsplit(['/', '\\']).next().unwrap_or(written)
    }

    pub fn overview(&self) -> Overview {
        let mut functions: Vec<Function> = self.sections.iter().map(|s| self.of_section(s)).collect();
        for row in self.rows.iter().filter(|r| r.inlined.is_some()) {
            if !functions.iter().any(|f| f.label == row.label) {
                functions.push(self.of_inlined(row));
            }
        }
        Overview { listing: Some(self.listing.clone()), built: self.built, functions }
    }

    fn row(&self, label: &str) -> Option<&Row> {
        self.rows.iter().find(|r| r.label == label)
    }

    fn of_section(&self, s: &Section) -> Function {
        let row = self.row(&s.label);
        let file = s.at.as_ref().map(|(path, _)| self.real(path));
        let last = file.as_ref().and_then(|f| {
            s.blocks
                .iter()
                .filter(|b| b.file.as_deref().is_some_and(|w| &self.real(w) == f))
                .filter_map(|b| b.header.as_ref().map(|h| h.line))
                .max()
        });
        Function {
            label: s.label.clone(),
            name: s.label.trim_start_matches('_').to_string(),
            file: s.at.as_ref().map(|(path, _)| self.shown(path)),
            first: s.at.as_ref().map(|(_, line)| *line),
            last: last.or(s.at.as_ref().map(|(_, line)| *line)),
            best: row.map(|r| r.best.clone()),
            worst: row.map(|r| r.worst.clone()),
            note: row.and_then(|r| r.note.clone()),
            inlined: false,
            hot: row.map(|r| r.hot.clone()).unwrap_or_default(),
        }
    }

    fn of_inlined(&self, row: &Row) -> Function {
        let (name, first, last) = row.inlined.clone().expect("inlined");
        // the file: the first copy's, which has its whole path
        let file = self
            .sections
            .iter()
            .flat_map(|s| &s.blocks)
            .filter(|b| b.header.as_ref().is_some_and(|h| h.name == name && (first..=last).contains(&h.line)))
            .find_map(|b| b.file.clone());
        Function {
            label: row.label.clone(),
            name: row.label.trim_start_matches('_').to_string(),
            file: Some(file.map_or(name, |w| self.shown(&w))),
            first: Some(first),
            last: Some(last),
            best: Some(row.best.clone()),
            worst: Some(row.worst.clone()),
            note: row.note.clone(),
            inlined: true,
            hot: row.hot.clone(),
        }
    }

    fn shown_block(&self, b: &Block) -> Shown {
        Shown {
            file: b.file.as_deref().map(|w| self.shown(w)),
            line: b.header.as_ref().map(|h| h.line),
            text: b.header.as_ref().map(|h| h.text.clone()),
            cost: b.header.as_ref().and_then(|h| h.cost.clone()),
            code: b.code.clone(),
        }
    }

    /// One function: its C lines, and its code or the copies of it.
    pub fn detail(&self, label: &str) -> Option<Detail> {
        let (function, copies) = if let Some(s) = self.sections.iter().find(|s| s.label == label) {
            let own = Copy { caller: None, blocks: s.blocks.iter().map(|b| self.shown_block(b)).collect() };
            (self.of_section(s), vec![own])
        } else {
            let row = self.row(label).filter(|r| r.inlined.is_some())?;
            let function = self.of_inlined(row);
            let (name, first, last) = row.inlined.clone().expect("inlined");
            let within = |b: &Block| {
                b.header.as_ref().is_some_and(|h| h.name == name && (first..=last).contains(&h.line))
                    && b.file.as_deref().is_none_or(|w| Self::base(w) == name)
            };
            let mut copies = vec![];
            // the lines of the other functions inlined at every call: a copy goes on through theirs, the copies
            // of what it calls, and ends at a line of the caller's own
            let nested = |b: &Block| {
                b.header.as_ref().is_some_and(|h| {
                    self.rows.iter().filter_map(|r| r.inlined.as_ref()).any(|(n, a, z)| *n == h.name && (*a..=*z).contains(&h.line))
                })
            };
            for s in &self.sections {
                // the runs of its lines in the caller, each a copy, to its last line of its own
                let mut run: Vec<&Block> = vec![];
                let mut own = 0;
                for b in &s.blocks {
                    if within(b) {
                        run.push(b);
                        own = run.len();
                    } else if !run.is_empty() && nested(b) {
                        run.push(b);
                    } else if !run.is_empty() {
                        copies.push(Copy { caller: Some(s.label.clone()), blocks: run[..own].iter().map(|b| self.shown_block(b)).collect() });
                        run.clear();
                    }
                }
                if !run.is_empty() {
                    copies.push(Copy { caller: Some(s.label.clone()), blocks: run[..own].iter().map(|b| self.shown_block(b)).collect() });
                }
            }
            (function, copies)
        };
        let source = self.source(&function);
        Some(Detail { function, source, copies })
    }

    /// The function's lines of C, read from its file.
    fn source(&self, f: &Function) -> Vec<SourceLine> {
        let (Some(first), Some(last)) = (f.first, f.last) else { return vec![] };
        let written = if f.inlined {
            self.sections.iter().flat_map(|s| &s.blocks).find_map(|b| {
                b.file.clone().filter(|w| f.file.as_deref() == Some(&self.shown(w)))
            })
        } else {
            self.sections.iter().find(|s| s.label == f.label).and_then(|s| s.at.as_ref().map(|(p, _)| p.clone()))
        };
        let Some(text) = written.and_then(|w| std::fs::read_to_string(self.real(&w)).ok()) else { return vec![] };
        text.lines()
            .enumerate()
            .map(|(i, t)| (i as u32 + 1, t))
            .filter(|(n, _)| (first..=last).contains(n))
            .map(|(line, t)| SourceLine { line, text: t.to_string() })
            .collect()
    }
}

/// The files of a listing among those of the folder, in order: `NAME.s`, or its parts `NAME_1.s`, `NAME_2.s`, ...
pub fn listing_parts(name: &str, files: impl Iterator<Item = String>) -> Vec<String> {
    let mut parts: Vec<(u32, String)> = vec![];
    for f in files {
        let Some(stem) = f.strip_suffix(".s") else { continue };
        if stem == name {
            return vec![f];
        }
        if let Some(n) = stem.strip_prefix(name).and_then(|r| r.strip_prefix('_')).and_then(|n| n.parse().ok()) {
            parts.push((n, f));
        }
    }
    parts.sort();
    parts.into_iter().map(|(_, f)| f).collect()
}

/// A path without `.` and `..`, as far as they go.
fn normal(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            c => out.push(c),
        }
    }
    out
}

// --- the API --------------------------------------------------------------------------------------------------

/// `GET /api/explorer`: the functions of the last build.
pub async fn overview(State(state): State<AppState>) -> Response {
    let root = state.project.root().to_path_buf();
    match tokio::task::spawn_blocking(move || Explorer::read(&root).map(|e| e.overview())).await {
        Ok(Some(o)) => Json(o).into_response(),
        Ok(None) => Json(Overview { listing: None, built: None, functions: vec![] }).into_response(),
        Err(e) => refuse(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Deserialize)]
pub struct FunctionRequest {
    label: String,
}

/// `GET /api/explorer/function?label=_f`: one function's lines and code.
pub async fn function(State(state): State<AppState>, Query(q): Query<FunctionRequest>) -> Response {
    let root = state.project.root().to_path_buf();
    let label = q.label.clone();
    match tokio::task::spawn_blocking(move || Explorer::read(&root).and_then(|e| e.detail(&label))).await {
        Ok(Some(d)) => Json(d).into_response(),
        Ok(None) => refuse(StatusCode::NOT_FOUND, format!("no function {} in the last build", q.label)),
        Err(e) => refuse(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A listing as the build writes it: `_main` calls nothing, `_step` is inlined into it twice.
    const LISTING: &str = r#"        .dbg    file, "../../src/a.c", 100, 1797524640

; ---- _main    (ROOT/src/a.c:10:5)
        .segment "C_main"
.proc _main
b0_entry:

; a.c:12   x = 1;                                                       [ 34 mc ]
        .dbg    line, "../../src/a.c", 12
                                    ; store i16 @_x, 1
        lda     #$0001              ;                                                          18
        sta     _x                  ;                                                          34

; a.c:3   return v + 1;                                                 [ 30 mc ]
        .dbg    line, "../../src/a.c", 3
        inc     a                   ;                                                          12

; a.c:14   if (x) {
        .dbg    line, "../../src/a.c", 14
        beq     b1_end              ;                                                       12/18
b1_end:

; a.c:3   return v + 1;                                                 [ 30 mc ]
        .dbg    line, "../../src/a.c", 3
        inc     a                   ;                                                          12

; snes.c:20   REG = 1;                                                  [ 28 mc ]
        .dbg    line, "../../../kit/lib/snes/snes.c", 20
        sta     f:$002100           ;                                                          28
        rtl                         ;                                                          48
.endproc
"#;

    const REPORT: &str = "\
# dampf timing: best and worst case per function
        best        worst  function
         200          400  _main
                       34    a.c:12   x = 1;
          30           30  _step   (inlined at every call, no code of its own; a.c:2-4)
                       30    a.c:3   return v + 1;
      357368               one NTSC frame (262 scanlines of 1,364)
";

    fn project() -> (tempfile::TempDir, Explorer) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("game");
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::create_dir_all(root.join(BUILT)).unwrap();
        let source: String = (1..=20).map(|n| format!("line {n}\n")).collect();
        std::fs::write(root.join("src/a.c"), source).unwrap();
        let listing = LISTING.replace("ROOT", &root.to_string_lossy());
        let e = Explorer::new(&root, &root.join(BUILT), "build/snes/x.s".into(), None, &listing, REPORT);
        (dir, e)
    }

    #[test]
    fn the_listing_is_cut_into_functions_and_c_lines() {
        let s = sections(LISTING);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].label, "_main");
        assert_eq!(s[0].at, Some(("ROOT/src/a.c".to_string(), 10)));
        let lines: Vec<Option<u32>> = s[0].blocks.iter().map(|b| b.header.as_ref().map(|h| h.line)).collect();
        assert_eq!(lines, [None, Some(12), Some(3), Some(14), Some(3), Some(20)]);
        let first = &s[0].blocks[1];
        assert_eq!(first.file.as_deref(), Some("../../src/a.c"));
        let h = first.header.as_ref().unwrap();
        assert_eq!((h.name.as_str(), h.text.as_str(), h.cost.as_deref()), ("a.c", "x = 1;", Some("34 mc")));
        assert_eq!(first.code[0], Code { kind: Kind::Note, text: "store i16 @_x, 1".into(), cycles: None });
        assert_eq!(first.code[1], Code { kind: Kind::Op, text: "lda     #$0001".into(), cycles: Some("18".into()) });
        // a line with a label inside it has no sum; a branch has both its cycles
        let branch = &s[0].blocks[3];
        assert_eq!(branch.header.as_ref().unwrap().cost, None);
        assert_eq!(branch.code[0].cycles.as_deref(), Some("12/18"));
        assert_eq!(branch.code[1], Code { kind: Kind::Label, text: "b1_end:".into(), cycles: None });
        assert_eq!(s[0].blocks[0].code, [Code { kind: Kind::Label, text: "b0_entry:".into(), cycles: None }]);
    }

    #[test]
    fn a_listing_in_parts_is_read_in_their_order() {
        let files = ["x_2.s", "dampf_runtime.s", "x_10.s", "x_1.s", "x.timing.txt", "xy_1.s"].map(String::from);
        assert_eq!(listing_parts("x", files.clone().into_iter()), ["x_1.s", "x_2.s", "x_10.s"]);
        assert_eq!(listing_parts("x", ["x.s", "x_1.s"].map(String::from).into_iter()), ["x.s"]);
        assert!(listing_parts("y", files.into_iter()).is_empty());
    }

    #[test]
    fn the_report_gives_the_bounds_and_where_an_inlined_function_is() {
        let r = rows(REPORT);
        assert_eq!(r.iter().map(|r| r.label.as_str()).collect::<Vec<_>>(), ["_main", "_step"]);
        assert_eq!((r[0].best.as_str(), r[0].worst.as_str(), r[0].inlined.clone()), ("200", "400", None));
        assert_eq!(r[0].hot, [Hot { name: "a.c".into(), line: 12, cost: "34".into(), text: "x = 1;".into() }]);
        assert_eq!(r[1].inlined, Some(("a.c".to_string(), 2, 4)));
    }

    #[test]
    fn an_inlined_function_is_its_copies_in_its_callers() {
        let (_dir, e) = project();
        let o = e.overview();
        let names: Vec<(&str, bool)> = o.functions.iter().map(|f| (f.name.as_str(), f.inlined)).collect();
        assert_eq!(names, [("main", false), ("step", true)]);
        let step = &o.functions[1];
        assert_eq!((step.file.as_deref(), step.first, step.last), (Some("src/a.c"), Some(2), Some(4)));
        let d = e.detail("_step").unwrap();
        assert_eq!(d.copies.len(), 2, "two runs of its lines in _main, apart");
        assert!(d.copies.iter().all(|c| c.caller.as_deref() == Some("_main") && c.blocks.len() == 1));
        assert_eq!(d.source.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), ["line 2", "line 3", "line 4"]);
    }

    #[test]
    fn a_copy_goes_on_through_the_copies_it_has_inlined_itself() {
        // _step (a.c:2-4) calls _inner (b.h:7-9), inlined too; then a line of _main's own ends the copy
        let listing = "; ---- _main    (ROOT/src/a.c:10:5)\n\
; a.c:3   v = inner(v);   [ 10 mc ]\n        inc a ; 12\n\
; b.h:8   return v * 2;   [ 12 mc ]\n        asl a ; 12\n\
; a.c:4   }   [ 4 mc ]\n        nop ; 12\n\
; b.h:8   return v * 2;   [ 12 mc ]\n        asl a ; 12\n\
; a.c:12   x = 1;   [ 34 mc ]\n        sta _x ; 34\n.endproc\n";
        let report = [
            "         200          400  _main",
            "          30           30  _step   (inlined at every call, no code of its own; a.c:2-4)",
            "          12           12  _inner   (inlined at every call, no code of its own; b.h:7-9)",
        ]
        .join("\n");
        let dir = tempfile::tempdir().unwrap();
        let e = Explorer::new(dir.path(), &dir.path().join(BUILT), "x.s".into(), None, listing, &report);
        let d = e.detail("_step").unwrap();
        let lines: Vec<Vec<Option<u32>>> = d.copies.iter().map(|c| c.blocks.iter().map(|b| b.line).collect()).collect();
        assert_eq!(lines, [vec![Some(3), Some(8), Some(4)]], "inner's copy within, the one after step's last line not");
        // the listing has no calls between inlined functions: _inner's two copies, with a line of _step between
        // them, read as one, which shows the line of _step too
        let inner = e.detail("_inner").unwrap();
        let lines: Vec<Vec<Option<u32>>> = inner.copies.iter().map(|c| c.blocks.iter().map(|b| b.line).collect()).collect();
        assert_eq!(lines, [vec![Some(8), Some(4), Some(8)]]);
    }

    #[test]
    fn a_function_with_code_has_its_section_and_its_lines() {
        let (_dir, e) = project();
        let d = e.detail("_main").unwrap();
        assert_eq!((d.function.file.as_deref(), d.function.first, d.function.last), (Some("src/a.c"), Some(10), Some(14)));
        assert_eq!(d.copies.len(), 1);
        assert_eq!(d.copies[0].caller, None);
        assert_eq!(d.copies[0].blocks.len(), 6);
        assert_eq!(d.source.len(), 5);
        assert!(e.detail("_none").is_none());
    }

    #[test]
    fn the_page_sees_no_path_of_this_machine() {
        let (_dir, e) = project();
        let d = e.detail("_main").unwrap();
        let files: Vec<Option<String>> = d.copies[0].blocks.iter().map(|b| b.file.clone()).collect();
        assert_eq!(files.last().unwrap().as_deref(), Some("(kit) lib/snes/snes.c"));
        assert_eq!(e.shown("/somewhere/else/x.c"), "x.c");
        assert_eq!(e.shown("../../build/gen/assets.c"), "build/gen/assets.c");
    }
}
