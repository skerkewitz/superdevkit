//! The command line of `build`. Port of the option loop in `dampf.Main`, with its messages.

use dampfr_mir::pass_limit;

use crate::driver::{Failure, argument_file, paths};

const MAX_SRAM: i32 = 32768;
/// Options of `dampf build` that dampfr has no code for.
const NOT_PORTED: &[&str] = &["--block-counts", "--assembler", "--backend"];

#[derive(Debug, PartialEq)]
pub struct Arguments {
    /// The C files, a library's included, in the order of the command line.
    pub sources: Vec<String>,
    /// Those of them that are a library's (`--lib`).
    pub library: Vec<String>,
    /// Where the files say that dampf's own headers are (`pp::Options::headers_dir`).
    pub headers_dir: Option<String>,
    pub include_dirs: Vec<String>,
    pub defines: Vec<String>,
    pub entry: String,
    pub output: String,
    pub fast_rom: bool,
    /// The bytes of battery-backed save RAM; 0: none.
    pub sram: u32,
    /// Functions by their names in C, each with its assembly file (`--replace`); the last one counts.
    pub replacements: Vec<(String, String)>,
    /// How many applications of the passes may run (`--opt-limit`, or the environment variable).
    pub pass_limit: Option<u64>,
}

fn wrong(message: impl Into<String>) -> Failure {
    Failure::Arguments { message: Some(message.into()), usage: false }
}

fn usage(message: Option<String>) -> Failure {
    Failure::Arguments { message, usage: true }
}

fn not_ported(option: &str) -> Failure {
    wrong(format!("dampf: {option} is not ported to dampfr yet"))
}

/// The arguments after `build`.
pub fn read(args: &[String]) -> Result<Arguments, Failure> {
    let out = options(args, false)?;
    if out.output.is_empty() || out.sources.is_empty() {
        return Err(usage(None));
    }
    Ok(out)
}

/// The arguments after `check`: those of `build`, none of them required. The options of
/// [`NOT_PORTED`] change nothing there, so dampfr takes them as dampf does.
pub fn read_for_check(args: &[String]) -> Result<Arguments, Failure> {
    options(args, true)
}

fn options(args: &[String], check: bool) -> Result<Arguments, Failure> {
    let args = argument_file::expand(args).map_err(|e| wrong(format!("dampf: {e}")))?;
    let mut out = Arguments {
        sources: vec![], library: vec![], headers_dir: None, include_dirs: vec![], defines: vec![],
        entry: "main".to_string(), output: String::new(), fast_rom: true, sram: 0, replacements: vec![], pass_limit: None,
    };
    let mut args = args.iter().map(String::as_str).peekable();
    while let Some(a) = args.next() {
        // (an option that takes a value and is the last argument is a file name to dampf)
        let last = args.peek().is_none();
        let mut value = || args.next().unwrap_or_default();
        match a {
            "--assembler" | "--backend" if check && !last => {
                let (name, known, choices) = if a == "--assembler" {
                    ("assembler", &["dampf", "ca65"][..], "dampf or ca65")
                } else {
                    ("backend", &["mir", "naive"][..], "mir or naive")
                };
                let value = value();
                if !known.contains(&value.to_lowercase().as_str()) || a == "--assembler" && !known.contains(&value) {
                    return Err(usage(Some(format!("unknown {name} '{value}' ({choices})"))));
                }
            }
            "--block-counts" if check && !last => {
                value();
            }
            _ if NOT_PORTED.contains(&a) => return Err(not_ported(a)),
            "--slowrom" => out.fast_rom = false,
            "--sram" if !last => {
                let value = value();
                out.sram = value.parse().ok().filter(|n| (0..=MAX_SRAM).contains(n)).ok_or_else(||
                    wrong(format!("dampf: --sram takes the bytes of save RAM, 0 to {MAX_SRAM}: {value}")))? as u32;
            }
            "--opt-limit" if !last => {
                let value = value();
                let limit = value.parse::<i64>().ok().and_then(|n| u64::try_from(n).ok());
                out.pass_limit = Some(limit.ok_or_else(||
                    usage(Some(format!("--opt-limit {value}: a number of pass applications, 0 or more"))))?);
            }
            "--replace" if !last => {
                let value = value();
                let (function, file) = value.split_once('=')
                    .ok_or_else(|| usage(Some(format!("--replace {value}: a function and its assembly file, as name=file.s"))))?;
                out.replacements.push((function.to_string(), paths::path(file)));
            }
            "--lib" if !last => {
                let files = argument_file::sources(value()).map_err(|e| wrong(format!("dampf: --lib: {e}")))?;
                out.sources.extend(files.iter().cloned());
                out.library.extend(files);
            }
            "--entry" | "-o" | "-I" | "-D" | "--headers-dir" if last => return Err(usage(None)),
            "--entry" => out.entry = value().to_string(),
            "-o" => out.output = paths::path(value()),
            "-I" => out.include_dirs.push(paths::path(value())),
            // (not an option of dampf's, which gets the folder from its start script)
            "--headers-dir" => out.headers_dir = Some(paths::path(value())),
            "-D" => out.defines.push(value().to_string()),
            _ if a.starts_with("-I") => out.include_dirs.push(paths::path(&a[2..])),
            _ if a.starts_with("-D") => out.defines.push(a[2..].to_string()),
            _ => out.sources.extend(argument_file::sources(a).map_err(|e| wrong(format!("dampf: {e}")))?),
        }
    }
    if let (None, Some(v)) = (out.pass_limit, std::env::var(pass_limit::ENV).ok().filter(|v| !v.trim().is_empty())) {
        // (a negative number is no limit)
        out.pass_limit = u64::try_from(v.trim().parse::<i64>().map_err(|_| wrong(format!("the pass limit '{v}' is no number")))?).ok();
    }
    Ok(out)
}

impl Arguments {
    /// The definitions the preprocessor gets for a source: those of the command line not for a
    /// library's, SDEVKIT_SRAM_SIZE for all.
    pub fn defines_for(&self, source: &str) -> Vec<String> {
        let mut out = if self.library.iter().any(|l| l == source) { vec![] } else { self.defines.clone() };
        if self.sram > 0 {
            out.push(format!("SDEVKIT_SRAM_SIZE={}", self.sram));
        }
        out
    }

    /// The folder of the ROM, absolute.
    pub fn output_folder(&self) -> String {
        paths::parent(&paths::absolute(&self.output)).unwrap_or_else(|| "/".to_string())
    }

    /// The name of the ROM without `.sfc`, which the files beside it have too.
    pub fn base_name(&self) -> &str {
        let name = paths::file_name(&self.output);
        name.strip_suffix(".sfc").unwrap_or(name)
    }
}
