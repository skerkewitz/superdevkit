//! Writes the debug file of a linked image in ld65's format (version 2.0), which Mesen reads: the
//! source files (the assembly and, from `.dbg file`, the C files), the segments with their place in
//! the ROM file, the spans of bytes every line of assembly and every C line made, the scopes of the
//! files and procedures, and the symbols. Port of `dampf.asm.DbgWriter`, byte for byte, without the
//! C functions and their static variables, which only Java's naive code generator names.

use dampfr_frontend::collections::HashMap;
use std::collections::BTreeMap;
use std::fmt::Write;

use crate::asm::linker::{BANK, FIRST_BANK, Image};
use crate::asm::obj::{CLine, DbgFile, ObjectFile};

struct Segment {
    id: usize,
    start: i64,
    load: i64,
    size: usize,
}

/// The records by kind, in the order of the file.
#[derive(Default)]
struct Records {
    lines: Vec<String>,
    spans: Vec<String>,
    scopes: Vec<String>,
    symbols: Vec<String>,
}

impl Records {
    fn span(&mut self, segment: usize, start: i64, size: usize) -> usize {
        let id = self.spans.len();
        self.spans.push(format!("span\tid={id},seg={segment},start={start},size={size}"));
        id
    }

    /// A line of the assembly, or with `c` one of a C file.
    fn line(&mut self, file: usize, line: usize, c: bool, spans: &[usize]) -> usize {
        let id = self.lines.len();
        self.lines.push(format!("line\tid={id},file={file},line={line}{}{}", if c { ",type=1" } else { "" }, span_list(spans)));
        id
    }
}

/// `asm_files`: size and time (seconds) of the assembly file of each of the image's objects;
/// `rom_name`: the name of the ROM file as the debug file names it.
pub fn write(image: &Image, asm_files: &[DbgFile], rom_name: &str) -> String {
    // segments, in the order of their addresses
    let mut parts: Vec<_> = image.parts.iter().collect();
    parts.sort_by_key(|p| p.run);
    let mut names: Vec<&str> = Vec::new();
    let mut segments: HashMap<&str, Segment> = HashMap::default();
    let mut offsets: HashMap<(usize, &str), i64> = HashMap::default(); // of a file's part in its segment
    for p in parts {
        let name = p.section_name.as_str();
        let s = segments.entry(name).or_insert_with(|| {
            names.push(name);
            Segment { id: names.len() - 1, start: p.run, load: p.load, size: 0 }
        });
        offsets.insert((p.obj_index, name), p.run - s.start);
        s.size += image.objects[p.obj_index].section(name).map_or(0, |s| s.size());
    }

    // files: the assembly of each module, then the C files
    let mut files: Vec<(&DbgFile, Vec<usize>)> = asm_files.iter().enumerate().map(|(m, f)| (f, vec![m])).collect();
    let mut file_ids: HashMap<&str, usize> = files.iter().enumerate().map(|(i, (f, _))| (f.name.as_str(), i)).collect();
    for (m, o) in image.objects.iter().enumerate() {
        for f in &o.dbg_files {
            let id = *file_ids.entry(f.name.as_str()).or_insert_with(|| {
                files.push((f, Vec::new()));
                files.len() - 1
            });
            files[id].1.push(m);
        }
    }

    let mut out = Records::default();
    for (m, o) in image.objects.iter().enumerate() {
        module(&mut out, m, o, &image.locals[m], &segments, &offsets, &file_ids);
    }

    let mut text = String::from("version\tmajor=2,minor=0\n");
    writeln!(text, "info\tcsym=0,file={},lib=0,line={},mod={},scope={},seg={},span={},sym={},type=0", files.len(),
        out.lines.len(), image.objects.len(), out.scopes.len(), names.len(), out.spans.len(), out.symbols.len()).unwrap();
    for (id, (f, modules)) in files.iter().enumerate() {
        writeln!(text, "file\tid={id},name=\"{}\",size={},mtime=0x{:08X},mod={}", f.name, f.size, f.mtime, join(modules)).unwrap();
    }
    append(&mut text, &out.lines);
    for (m, o) in image.objects.iter().enumerate() {
        let object = o.name.strip_suffix(".s").map_or(o.name.clone(), |stem| format!("{stem}.o"));
        writeln!(text, "mod\tid={m},name=\"{object}\",file={}", file_ids[o.name.as_str()]).unwrap();
    }
    for name in names {
        let s = &segments[name];
        let writable = matches!(name, "ZEROPAGE" | "BSS" | "DATA");
        write!(text, "seg\tid={},name=\"{name}\",start=0x{:06X},size=0x{:04X},addrsize={},type={}", s.id, s.start, s.size,
            if name == "ZEROPAGE" { "zeropage" } else { "absolute" }, if writable { "rw" } else { "ro" }).unwrap();
        if s.load >= 0 {
            let offset = ((s.load >> 16) - i64::from(FIRST_BANK)) * i64::from(BANK) + (s.load & 0x7FFF);
            write!(text, ",oname=\"{rom_name}\",ooffs={offset}").unwrap();
        }
        text.push('\n');
    }
    append(&mut text, &out.spans);
    append(&mut text, &out.scopes);
    append(&mut text, &out.symbols);
    text
}

/// The records of the module `m`.
fn module(
    out: &mut Records, m: usize, o: &ObjectFile, values: &HashMap<String, i64>, segments: &HashMap<&str, Segment>,
    offsets: &HashMap<(usize, &str), i64>, file_ids: &HashMap<&str, usize>,
) {
    let file = file_ids[o.name.as_str()];
    let span = |out: &mut Records, section: &str, offset: usize, size: usize|
        out.span(segments[section].id, offsets[&(m, section)] + offset as i64, size);

    // the assembly's lines with their bytes
    let mut asm_line: HashMap<usize, usize> = HashMap::default();
    for l in &o.asm_lines {
        let s = span(out, &l.section, l.offset, l.size);
        asm_line.insert(l.line, out.line(file, l.line, false, &[s]));
    }
    // the C lines: a span for every run of code under one .dbg line
    let mut c_spans: Vec<((&str, usize), Vec<usize>)> = Vec::new();
    let mut c_index: HashMap<(&str, usize), usize> = HashMap::default();
    for run in runs(&o.c_lines) {
        let b = &run.bytes;
        let s = span(out, &b.section, b.offset, b.size);
        let key = (run.file, run.line);
        let i = *c_index.entry(key).or_insert_with(|| {
            c_spans.push((key, Vec::new()));
            c_spans.len() - 1
        });
        c_spans[i].1.push(s);
    }
    for ((name, line), spans) in &c_spans {
        // (a file without .dbg file, which dampf never writes, is left out)
        if let Some(&id) = file_ids.get(name) {
            out.line(id, *line, true, spans);
        }
    }

    // scopes: the file, then every .proc
    let file_scope = out.scopes.len();
    let filled: Vec<_> = o.sections.iter().filter(|s| s.size() > 0).collect();
    let spans: Vec<usize> = filled.iter().map(|s| span(out, &s.name, 0, s.size())).collect();
    let size: usize = filled.iter().map(|s| s.size()).sum();
    out.scopes.push(format!("scope\tid={file_scope},name=\"\",mod={m},size={size}{}", span_list(&spans)));
    let named: Vec<_> = o.symbols.iter().filter(|s| !s.name.starts_with(':')).collect(); // (an unnamed label has no name)
    let first = out.symbols.len();
    let symbol_id: HashMap<&str, usize> = named.iter().enumerate().map(|(i, s)| (s.name.as_str(), first + i)).collect();
    let mut proc_scope: HashMap<&str, usize> = HashMap::default();
    let mut proc_size: BTreeMap<&str, usize> = BTreeMap::new();
    for p in &o.procs {
        let id = out.scopes.len();
        proc_scope.insert(&p.name, id);
        proc_size.insert(&p.name, p.size);
        let parent = p.name.rsplit_once("::").map_or(file_scope, |(outer, _)| proc_scope[outer]);
        let bytes = if p.size > 0 { span_list(&[span(out, &p.section, p.offset, p.size)]) } else { String::new() };
        out.scopes.push(format!("scope\tid={id},name=\"{}\",mod={m},type=scope,size={},parent={parent},sym={}{bytes}",
            short_name(&p.name), p.size, symbol_id[p.name.as_str()]));
    }

    for s in named {
        let name = s.name.as_str();
        let place = match (name.rfind("::@"), name.rsplit_once("::")) {
            (Some(cheap), _) => format!("parent={}", symbol_id[&name[..cheap]]),
            (None, Some((outer, _))) => format!("scope={}", proc_scope[outer]),
            (None, None) => format!("scope={file_scope}"),
        };
        let line = o.def_line[name];
        let definition = *asm_line.entry(line).or_insert_with(|| out.line(file, line, false, &[]));
        let size = proc_size.get(name).map_or(String::new(), |size| format!(",size={size}"));
        let kind = s.section.as_ref().map_or("type=equ".to_string(), |g| format!("seg={},type=lab", segments[g.as_str()].id));
        out.symbols.push(format!("sym\tid={},name=\"{}\",addrsize={}{size},{place},def={definition},val=0x{:X},{kind}",
            symbol_id[name], short_name(name), if s.zeropage { "zeropage" } else { "absolute" }, values[name]));
    }
}

struct Run<'a> {
    file: &'a str,
    line: usize,
    bytes: crate::asm::obj::AsmLine,
}

/// The stretches of bytes of one C line.
fn runs(lines: &[CLine]) -> Vec<Run<'_>> {
    let mut out: Vec<Run> = Vec::new();
    for l in lines {
        if let Some(r) = out.last_mut() {
            let b = &mut r.bytes;
            if r.file == l.file && r.line == l.line && b.section == l.bytes.section && b.offset + b.size == l.bytes.offset {
                b.size += l.bytes.size;
                continue;
            }
        }
        out.push(Run { file: &l.file, line: l.line, bytes: l.bytes.clone() });
    }
    out
}

fn short_name(name: &str) -> &str {
    name.rsplit_once("::").map_or(name, |(_, short)| short)
}

fn span_list(ids: &[usize]) -> String {
    if ids.is_empty() { String::new() } else { format!(",span={}", join(ids)) }
}

fn join(ids: &[usize]) -> String {
    ids.iter().map(usize::to_string).collect::<Vec<_>>().join("+")
}

fn append(text: &mut String, records: &[String]) {
    for r in records {
        text.push_str(r);
        text.push('\n');
    }
}
