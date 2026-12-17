//! A test program on the PC: compiled by clang with the host's own headers, once with the undefined behaviour
//! sanitizer at -O0, so that a program with undefined behaviour fails instead of passing by luck, and once at -O1
//! without it for the values (ADR-6FD2DGP0). The values of the given
//! globals after the entry function returned. The kit's public headers are on the include path, dampf's own
//! headers after the host's. Port of `dampf.exec.PcReference`.
//!
//! [`run_all`] does the same for many programs in one executable: most of the time of a run is the start of clang
//! and the link. [`Batch`] runs programs in one batch, and alone each where the batch fails, so that a failure
//! names its program.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use super::observed::Observed;

/// For each run of clang or of a program: they take seconds at most, but the machine may be busy.
const LIMIT: Duration = Duration::from_secs(60);

/// The values of the globals, in their order: the C expression and its value.
pub type Values = Vec<(String, i64)>;

/// The value at `path`.
pub fn value(values: &Values, path: &str) -> Option<i64> {
    values.iter().find(|(p, _)| p == path).map(|(_, v)| *v)
}

/// The values of `globals` after `entry` returned, `source` built and run on the PC in `work`.
pub fn run(source: &Path, entry: &str, globals: &[Observed], work: &Path) -> Result<Values, String> {
    let mut harness = format!("#include <stdio.h>\n#include \"{}\"\n", absolute(source).display());
    let printed = print(&mut harness, "pc_print", globals, &|name| name.to_string());
    harness.push_str(&format!("int main(void)\n{{\n    {entry}();\n    pc_print();\n    return 0;\n}}\n"));
    let c = work.join("pc_harness.c");
    std::fs::write(&c, harness).map_err(|e| format!("{}: {e}", c.display()))?;
    // the sanitized build finds undefined behaviour (it must run without a report), the values come from a plain
    // optimized build
    build(&c, "pc_harness_ub", &["-O0", "-Wall", "-fsanitize=undefined", "-fno-sanitize-recover=all"])?;
    exec(work, &work.join("pc_harness_ub"), &[])?;
    build(&c, "pc_harness", &["-O1", "-Wall"])?;
    let values = numbers(&exec(work, &work.join("pc_harness"), &[])?)?;
    by_path(&printed, &values, 0)
}

/// One program of [`run_all`]: its text, its entry function and the globals to read.
pub struct Generated {
    pub text: String,
    pub entry: String,
    pub globals: Vec<Observed>,
}

/// The values of many programs, each as [`run`] gives them, from two builds (sanitized and optimized) of one file
/// with all of them. Every name of a program gets its number, so that the programs do not clash; that is why they
/// must be plain generated C ([`numbered`]). The sanitized build only traps and names nothing, so this fails if
/// anything at all goes wrong in any program: [`run`] each alone then, which says what and where.
pub fn run_all(programs: &[Generated], work: &Path) -> Result<Vec<Values>, String> {
    let mut harness = String::from("#include <stdio.h>\n");
    let mut main = String::from("int main(void)\n{\n");
    let mut printed = Vec::new();
    for (n, p) in programs.iter().enumerate() {
        let number = format!("_p{n}");
        harness.push_str(&numbered(&p.text, &number)?);
        harness.push('\n');
        printed.push(print(&mut harness, &format!("pc_print{number}"), &p.globals, &|name| numbered(name, &number).unwrap()));
        main.push_str(&format!("    {}();\n    pc_print{number}();\n", numbered(&p.entry, &number)?));
    }
    harness.push_str(&main);
    harness.push_str("    return 0;\n}\n");
    let c = work.join("pc_batch.c");
    std::fs::write(&c, harness).map_err(|e| format!("{}: {e}", c.display()))?;
    build(&c, "pc_batch_ub", &["-O0", "-fsanitize=undefined", "-fsanitize-trap=undefined"])?;
    exec(work, &work.join("pc_batch_ub"), &[])?;
    build(&c, "pc_batch", &["-O1"])?;
    let values = numbers(&exec(work, &work.join("pc_batch"), &[])?)?;
    let mut all = Vec::new();
    let mut from = 0;
    for paths in &printed {
        all.push(by_path(paths, &values, from)?);
        from += paths.len();
    }
    if from != values.len() {
        return Err(format!("{} values for {from} globals", values.len()));
    }
    Ok(all)
}

/// The values as the globals' types hold them: the PC prints them as `long long`.
pub fn wrap(raw: &Values, globals: &[Observed]) -> Values {
    globals.iter().map(|g| (g.path.clone(), g.ty.wrap(value(raw, &g.path).expect("a value for every global")))).collect()
}

/// Programs that run on the PC in one batch, and alone where the batch fails: each program is first read by
/// dampfr's front end, which gives the globals; a program it refuses is left out of the batch and gets the
/// front end's error. The values fit the globals' types. The PC half of `dampf.exec.RandomReference`.
pub struct Batch {
    pub results: Vec<Result<(Vec<Observed>, Values), String>>,
    /// Whether each program's values came from the batch.
    pub in_batch: Vec<bool>,
}

impl Batch {
    /// `programs`: a file name (`random12.c`) and the text, with the entry function `test_main`. Each gets a
    /// folder of its own in `work` for a run alone.
    pub fn run(programs: &[(String, String)], work: &Path) -> Batch {
        let mut results: Vec<Result<(Vec<Observed>, Values), String>> = Vec::new();
        let mut generated = Vec::new();
        let mut accepted = Vec::new();
        for (n, (name, text)) in programs.iter().enumerate() {
            let folder = work.join(format!("program{n}"));
            std::fs::create_dir_all(&folder).unwrap();
            let source = folder.join(name);
            std::fs::write(&source, text).unwrap();
            match super::front_end(&source) {
                Ok(program) => {
                    let globals = super::observed::of(&program);
                    generated.push(Generated { text: text.clone(), entry: "test_main".into(), globals: globals.clone() });
                    accepted.push(n);
                    results.push(Ok((globals, Values::new())));
                }
                Err(e) => results.push(Err(e)),
            }
        }
        let mut in_batch = vec![false; programs.len()];
        let together = if generated.len() >= 2 { run_all(&generated, work).ok() } else { None };
        for (k, &n) in accepted.iter().enumerate() {
            let Ok((globals, _)) = &results[n] else { unreachable!() };
            let globals = globals.clone();
            let values = match &together {
                Some(all) => {
                    in_batch[n] = true;
                    Ok(all[k].clone())
                }
                None => {
                    let folder = work.join(format!("program{n}"));
                    run(&folder.join(&programs[n].0), "test_main", &globals, &folder)
                }
            };
            results[n] = values.map(|v| (globals.clone(), wrap(&v, &globals)));
        }
        Batch { results, in_batch }
    }
}

/// Adds a function that prints the globals, a value a line; their paths in the order of the lines. The elements
/// of an array are one loop: a printf for each cost clang more time than the program itself (the counting
/// programs have up to 1,000 values). For the same reason clang leaves this function alone (optnone).
fn print(c: &mut String, function: &str, globals: &[Observed], name: &dyn Fn(&str) -> String) -> Vec<String> {
    // "a[].x" with the length of each index, in the order of the first element
    let mut shapes: Vec<(String, Vec<usize>)> = Vec::new();
    for g in globals {
        let (shape, index) = indices(&g.path);
        let at = match shapes.iter().position(|(s, _)| *s == shape) {
            Some(at) => at,
            None => {
                shapes.push((shape, vec![0; index.len()]));
                shapes.len() - 1
            }
        };
        for (length, i) in shapes[at].1.iter_mut().zip(&index) {
            *length = (*length).max(i + 1);
        }
    }
    c.push_str(&format!("__attribute__((noinline, optnone)) static void {function}(void)\n{{\n"));
    let mut paths = Vec::new();
    for (shape, lengths) in &shapes {
        let mut element = name(shape);
        let mut elements = vec![shape.clone()];
        c.push_str("    ");
        for (i, length) in lengths.iter().enumerate() {
            c.push_str(&format!("for (int pc_i{i} = 0; pc_i{i} < {length}; pc_i{i}++) "));
            element = element.replacen("[]", &format!("[pc_i{i}]"), 1);
            elements = elements.iter().flat_map(|e| (0..*length).map(move |k| e.replacen("[]", &format!("[{k}]"), 1))).collect();
        }
        c.push_str(&format!("printf(\"%lld\\n\", (long long){element});\n"));
        paths.extend(elements);
    }
    c.push_str("}\n\n");
    assert_eq!(paths.len(), globals.len(), "the loops print other globals than there are");
    paths
}

/// The path with `[]` for each index, and the indices.
fn indices(path: &str) -> (String, Vec<usize>) {
    let mut shape = String::new();
    let mut index = Vec::new();
    let mut rest = path;
    while let Some(open) = rest.find('[') {
        let close = open + rest[open..].find(']').unwrap();
        shape.push_str(&rest[..=open]);
        shape.push(']');
        index.push(rest[open + 1..close].parse().unwrap());
        rest = &rest[close + 1..];
    }
    shape.push_str(rest);
    (shape, index)
}

/// The names in a generated program that are not its own.
const NOT_ITS_OWN: &[&str] = &[
    "auto", "bool", "break", "case", "char", "const", "continue", "default", "do", "else", "enum", "extern", "false", "for",
    "goto", "if", "inline", "int", "long", "register", "return", "short", "signed", "sizeof", "static", "struct", "switch",
    "true", "typedef", "union", "unsigned", "void", "volatile", "while", "maybe_unused",
    "int8_t", "int16_t", "int32_t", "uint8_t", "uint16_t", "uint32_t",
];

/// The C text with the number after every name that is the program's own. Names are found without parsing C, so
/// a text with a directive other than `#include <stdint.h>`, or with a character or string literal, is refused.
pub fn numbered(text: &str, number: &str) -> Result<String, String> {
    const INCLUDE: &str = "#include <stdint.h>\n";
    let rest = text.replace(INCLUDE, "");
    if rest.contains(['#', '"', '\'']) {
        return Err("a directive or a literal in a program to be numbered".into());
    }
    let mut own = String::with_capacity(rest.len() + rest.len() / 4);
    let mut word = String::new();
    let flush = |word: &mut String, own: &mut String| {
        let is_name = word.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_');
        own.push_str(word);
        if is_name && !NOT_ITS_OWN.contains(&word.as_str()) {
            own.push_str(number);
        }
        word.clear();
    };
    for ch in rest.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            word.push(ch);
        } else {
            flush(&mut word, &mut own);
            own.push(ch);
        }
    }
    flush(&mut word, &mut own);
    Ok(if rest == text { own } else { format!("{INCLUDE}{own}") })
}

fn by_path(paths: &[String], values: &[i64], from: usize) -> Result<Values, String> {
    if from + paths.len() > values.len() {
        return Err(format!("only {} values", values.len()));
    }
    Ok(paths.iter().cloned().zip(values[from..].iter().copied()).collect())
}

fn numbers(out: &str) -> Result<Vec<i64>, String> {
    out.lines().map(|l| l.parse().map_err(|e| format!("not a number: {l:?} ({e})"))).collect()
}

/// Compiles the harness into an executable of this name beside it.
fn build(c: &Path, name: &str, flags: &[&str]) -> Result<(), String> {
    let out = c.with_file_name(name);
    let mut arguments: Vec<String> = vec!["-std=c23".into()];
    arguments.extend(flags.iter().map(ToString::to_string));
    arguments.extend(["-I".into(), super::kit_include().display().to_string(), "-idirafter".into(),
        super::dampf_headers().display().to_string(), "-o".into(), out.display().to_string(), c.display().to_string()]);
    exec(c.parent().unwrap(), Path::new("clang"), &arguments).map(|_| ())
}

/// What the program prints; its error output too if it fails, or runs longer than [`LIMIT`].
fn exec(dir: &Path, program: &Path, arguments: &[String]) -> Result<String, String> {
    let command = std::iter::once(program.display().to_string()).chain(arguments.iter().cloned()).collect::<Vec<_>>().join(" ");
    let mut child = Command::new(program).args(arguments).current_dir(dir)
        .stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("{command}: {e}"))?;
    // (the output is read on threads, so that a program that prints much does not stop on a full pipe)
    let mut stdout = child.stdout.take().unwrap();
    let mut stderr = child.stderr.take().unwrap();
    let out = std::thread::spawn(move || { let mut s = String::new(); std::io::Read::read_to_string(&mut stdout, &mut s).map(|_| s) });
    let err = std::thread::spawn(move || { let mut s = String::new(); std::io::Read::read_to_string(&mut stderr, &mut s).map(|_| s) });
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| format!("{command}: {e}"))? {
            break Some(status);
        }
        if start.elapsed() > LIMIT {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let (out, err) = (out.join().unwrap().unwrap_or_default(), err.join().unwrap().unwrap_or_default());
    match status {
        Some(s) if s.success() => Ok(out),
        Some(s) => Err(format!("{command} failed ({s}):\n{out}{err}")),
        None => Err(format!("{command} ran longer than {} s:\n{out}{err}", LIMIT.as_secs())),
    }
}

fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}
