use std::fs;
use std::path::PathBuf;

use super::*;
use crate::driver::arguments::Arguments;

/// A folder of the test's own with these files, removed at the end of the test.
struct Folder(PathBuf);

impl Folder {
    fn with(test: &str, files: &[(&str, &str)]) -> Folder {
        let folder = std::env::temp_dir().join(format!("dampfr-driver-{}-{test}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        for (name, text) in files {
            let path = folder.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        Folder(folder)
    }

    fn path(&self, name: &str) -> String {
        format!("{}/{name}", self.0.display())
    }

    /// The arguments, `~/` in them standing for the folder.
    fn args(&self, line: &str) -> Vec<String> {
        line.split_whitespace().map(|a| a.replace("~/", &self.path(""))).collect()
    }

    fn read(&self, line: &str) -> Arguments {
        arguments::read(&self.args(line)).unwrap_or_else(|f| panic!("{line}: {}", f.text()))
    }

    /// The exit code and the first line of the message, with `~/` for the folder.
    fn refused(&self, line: &str) -> (u8, String) {
        let f = compile(&self.args(line)).expect_err(line);
        (f.exit_code(), f.text().lines().next().unwrap_or_default().replace(&self.path(""), "~/"))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const MAIN: &str = "int main(void) { return 0; }";

#[test]
fn the_defaults_are_dampfs() {
    let f = Folder::with("defaults", &[("a.c", MAIN)]);
    let a = f.read("~/a.c -o out/game.sfc");
    assert_eq!((a.entry.as_str(), a.fast_rom, a.sram, a.base_name()), ("main", true, 0, "game"));
    assert_eq!(f.read("~/a.c -o game.rom").base_name(), "game.rom");
}

#[test]
fn an_argument_file_comes_before_the_command_line() {
    let f = Folder::with("file", &[
        ("game/src/b.c", ""), ("game/src/a.c", ""), ("game/src/a.h", ""), ("lib/l.c", ""), ("c.c", ""),
        ("game/build.args", "# a comment\n-I ../inc\n-Isrc\n-D 'N'=\"a b\" # more\n--sram 2048\n--entry start\n-o out.sfc\nsrc\n--lib ../lib\n"),
    ]);
    let a = f.read("--entry main @~/game/build.args ~/c.c -DX");
    assert_eq!(a.sources, ["game/src/a.c", "game/src/b.c", "lib/l.c", "c.c"].map(|n| f.path(n)));
    assert_eq!(a.include_dirs, ["inc", "game/src"].map(|n| f.path(n)));
    assert_eq!((a.entry.as_str(), a.output), ("main", f.path("game/out.sfc")));
    // what a library file gets of the definitions
    let a = f.read("--entry main @~/game/build.args ~/c.c -DX");
    assert_eq!(a.defines_for(&f.path("c.c")), ["'N'=a b", "X", "SDEVKIT_SRAM_SIZE=2048"]);
    assert_eq!(a.defines_for(&f.path("lib/l.c")), ["SDEVKIT_SRAM_SIZE=2048"]);
}

#[test]
fn wrong_arguments_exit_with_2() {
    let f = Folder::with("wrong", &[("a.c", MAIN), ("two.args", "a b"), ("nest.args", "\n@x"), ("value.args", "-o"), ("quote.args", "\"x")]);
    for (line, message) in [
        ("", USAGE.lines().next().unwrap()),
        ("~/a.c", USAGE.lines().next().unwrap()),
        ("~/a.c -o", USAGE.lines().next().unwrap()),
        ("-o x.sfc -x", "dampf: no such file or folder: -x"),
        ("-o x.sfc ~/a.c --sram 32769", "dampf: --sram takes the bytes of save RAM, 0 to 32768: 32769"),
        ("-o x.sfc ~/a.c --lib ~/none", "dampf: --lib: no such file or folder: ~/none"),
        ("-o x.sfc ~/a.c --opt-limit many", "--opt-limit many: a number of pass applications, 0 or more"),
        ("-o x.sfc ~/a.c --opt-limit -1", "--opt-limit -1: a number of pass applications, 0 or more"),
        ("-o x.sfc ~/a.c --replace f", "--replace f: a function and its assembly file, as name=file.s"),
        ("--config", "dampf: --config needs a file"),
        ("@~/none", "dampf: no argument file ~/none"),
        ("@~/two.args @~/two.args", "dampf: only one argument file per call (~/two.args and ~/two.args)"),
        ("@~/two.args", "dampf: ~/two.args:1: one option with its value per line, or one file or folder"),
        ("@~/nest.args", "dampf: ~/nest.args:2: an argument file may not name another"),
        ("@~/value.args", "dampf: ~/value.args:1: -o needs one value"),
        ("@~/quote.args", "dampf: ~/quote.args:1: a quote is not closed"),
    ] {
        assert_eq!(f.refused(line), (2, message.to_string()), "{line}");
    }
}

#[test]
fn an_option_without_its_code_is_refused_by_name() {
    let f = Folder::with("options", &[("a.c", MAIN)]);
    for option in ["--block-counts x", "--assembler ca65", "--backend mir"] {
        let name = option.split(' ').next().unwrap();
        assert_eq!(f.refused(&format!("-o ~/x.sfc ~/a.c {option}")), (2, format!("dampf: {name} is not ported to dampfr yet")));
    }
}

#[test]
fn errors_of_the_program_exit_with_1() {
    let f = Folder::with("errors", &[
        ("none.c", "void start(void) { }"), ("args.c", "#include <stdint.h>\nvoid main(uint8_t x) { }"), ("union.c", "union u { char a; }; int main(void) { return 0; }"),
    ]);
    assert_eq!(f.refused("-o ~/x.sfc ~/none.c"), (1, "~/none.c:1:1: error: entry function 'main' is not defined".to_string()));
    assert_eq!(f.refused("-o ~/x.sfc ~/args.c").0, 1);
    let union = compile(&f.args("-o ~/x.sfc ~/union.c")).unwrap_err().text();
    assert!(union.ends_with("\nnote: dampf accepts a subset of C: docs/subset.md"), "{union}");
    assert!(!fs::exists(f.path("x.sfc")).unwrap());
    assert_eq!(Failure::Other(String::new()).exit_code(), 1);
    assert_eq!(Failure::NotPorted(String::new()).exit_code(), 3);
}

#[test]
fn a_program_of_two_files_becomes_a_rom_with_its_files() {
    let f = Folder::with("build", &[
        ("src/a.c", "#include <stdint.h>\nextern int32_t next(void); static int32_t count; int main(void) { count = next(); for (;;) { } }"),
        ("src/b.c", "#include <stdint.h>\nstatic int32_t count = 7; int32_t next(void) { return count++; }"),
    ]);
    compile(&f.args("-o ~/out/game.sfc ~/src --sram 8192")).unwrap_or_else(|e| panic!("{}", e.text()));
    let rom = fs::read(f.path("out/game.sfc")).unwrap();
    assert_eq!((rom[0x7FD6], rom[0x7FD8]), (2, 3));
    let text = |name: &str| fs::read_to_string(f.path(&format!("out/{name}"))).unwrap();
    assert!(text("game.s").contains("        .dbg    file, \"../src/b.c\", "));
    assert!(text("game.lbl").contains(" ._count\n") && text("game.lbl").contains(" ._count_2\n"));
    assert!(text("game.dbg").contains(",oname=\"game.sfc\","));
    assert!(text("dampf_runtime.s").contains("dampf_entry"));
}

/// Each file has a `step` of its own. The handler calls the second file's, as the main code does, so
/// the handler has a copy of that one. (Looked at before the optimizer, which inlines them all.)
#[test]
fn a_handler_gets_a_copy_of_the_function_of_its_own_file() {
    use dampfr_frontend::ast::Interrupt::IRQ;
    let f = Folder::with("handler", &[
        ("a.c", "#include <stdint.h>\nvoid tick(void); int32_t a; static void step(void) { a += 3; } int main(void) { step(); tick(); return 0; }"),
        ("b.c", "#include <dampf.h>\n#include <stdint.h>\nint32_t b; static void step(void) { b += 5; } void tick(void) { step(); }\n\
            DAMPF_INTERRUPT(irq) void on_irq(void) { step(); }"),
    ]);
    let sources = ["a.c", "b.c"].map(|name| front_end::Source { path: f.path(name), options: Default::default() });
    let program = front_end::program(&sources).unwrap_or_else(|e| panic!("{}", e[0])).program;
    let lowered = crate::program::lower(program, &crate::program::Options::new("main")).unwrap_or_else(|_| panic!("lowers"));
    let names: Vec<&str> = lowered.module.functions.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["_tick", "_step", "_main", "_step_2", "_on_irq", "__irq_step_2"]);
    let of = |name: &str| lowered.contexts.of.get(name).copied();
    assert_eq!(["_step_2", "_tick", "_on_irq", "__irq_step_2"].map(of), [None, None, Some(IRQ), Some(IRQ)]);

    let assembly = compiler::compile(&f.read("-o ~/x.sfc ~/a.c ~/b.c")).unwrap_or_else(|e| panic!("{}", e.text()));
    assert_eq!(assembly.interrupts, [IRQ]);
    assert!(assembly.modules[0].contains("dampf_irq_handler = _on_irq "));
    assert_eq!(assembly.warnings, Vec::<String>::new());
}

/// The message points to the timing report, so that is there; the ROM is not.
#[test]
fn a_program_over_a_budget_leaves_only_the_timing_report() {
    let f = Folder::with("budget", &[("a.c", "#include <dampf.h>\nDAMPF_BUDGET(1) void f(void) { }\nint main(void) { f(); return 0; }")]);
    let (exit, message) = f.refused("-o ~/out/x.sfc ~/a.c");
    assert_eq!(exit, 1);
    assert!(message.starts_with("~/a.c:2:") && message.contains(": error: 'f' takes up to ") && message.contains(", over its budget of 1 (DAMPF_BUDGET)"), "{message}");
    assert!(fs::read_to_string(f.path("out/x.timing.txt")).unwrap().contains("  _f   (inlined at every call, no code of its own; a.c:2-2)\n"));
    assert!(!fs::exists(f.path("out/x.sfc")).unwrap());
}

#[test]
fn paths_are_written_as_java_writes_them() {
    assert_eq!(paths::path("a//b/"), "a/b");
    assert_eq!(paths::path("./a/../b"), "./a/../b");
    assert_eq!(paths::normalized("/x/./a/../../b/"), "/b");
    assert_eq!(paths::normalized("../a/../../b"), "../../b");
    assert_eq!(paths::relative("/x/build/snes", "/x/src/a.c"), "../../src/a.c");
    assert_eq!(paths::relative("/x", "/x/a.c"), "a.c");
}

#[test]
fn check_takes_the_arguments_of_build_without_the_rom() {
    let f = Folder::with("check", &[("a.c", MAIN)]);
    let check = |line: &str| arguments::read_for_check(&f.args(line));
    let a = check("~/a.c -I ~/inc --entry start").unwrap_or_else(|e| panic!("{}", e.text()));
    assert_eq!((a.sources, a.entry.as_str(), a.output.as_str()), (vec![f.path("a.c")], "start", ""));
    // no file is no error: dampf checks none
    assert!(check("").is_ok_and(|a| a.sources.is_empty()));
    // the options dampfr has no code for change nothing in check, so they are taken, their values as dampf checks them
    assert!(check("~/a.c --block-counts x --assembler ca65 --backend NAIVE").is_ok());
    for (line, message) in [("~/a.c --assembler gas", "unknown assembler 'gas' (dampf or ca65)"), ("~/a.c --backend llvm", "unknown backend 'llvm' (mir or naive)")] {
        let failure = check(line).expect_err(line);
        assert_eq!((failure.exit_code(), failure.text().lines().next().unwrap()), (2, message), "{line}");
    }
}
