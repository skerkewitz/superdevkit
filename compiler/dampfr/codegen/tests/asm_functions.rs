//! DAMPF_ASM in a program: finding and reading the files, and what is refused. The messages are
//! those of dampf (`dampf.AsmFunctions`, `dampf.Compiler.checkAsmInInterrupts`).

use dampfr_frontend::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use dampfr_frontend::ast::Program;
use dampfr_codegen::asm_functions::{self, AsmFunction};

const TWICE_PLUS: &str = "
        .p816
        .smart  off
        .a16
        .i16
        .importzp _twice_plus__x, _twice_plus__k
        .export _twice_plus
        .segment \"C_twice_plus\"
.proc _twice_plus
        lda     z:_twice_plus__k
        and     #$00FF
        clc
        adc     z:_twice_plus__x
        clc
        adc     z:_twice_plus__x
        rtl
.endproc
";

/// A program in a folder of its own, with `asm/f.s` next to the C file.
struct Files {
    dir: PathBuf,
}

impl Files {
    fn new(test: &str, asm: &str) -> Files {
        let dir = std::env::temp_dir().join(format!("dampfr-asm-{}-{test}", std::process::id()));
        std::fs::create_dir_all(dir.join("asm")).unwrap();
        std::fs::write(dir.join("asm/f.s"), asm).unwrap();
        Files { dir }
    }

    /// (Not preprocessed, so the programs spell the attributes out.)
    fn program(&self, src: &str) -> Program {
        self.parse(&format!("typedef unsigned char uint8_t; typedef unsigned short uint16_t;\n{src}"))
    }

    fn parse(&self, src: &str) -> Program {
        let file = Arc::new(self.dir.join("p.c").display().to_string());
        let tokens = dampfr_frontend::lex::lex(src, file).unwrap_or_else(|e| panic!("lex: {}", e.msg));
        let mut program = dampfr_frontend::parse::parse(tokens).unwrap_or_else(|e| panic!("parse: {}", e.msg));
        dampfr_frontend::check::check(&mut program).unwrap_or_else(|e| panic!("check: {}", e.msg));
        program
    }

    fn collect(&self, src: &str) -> Result<Vec<AsmFunction>, String> {
        asm_functions::collect(&self.program(src), "test_main", true, &HashMap::default()).map_err(|e| self.without_folder(&e.to_string()))
    }

    fn error(&self, src: &str) -> String {
        self.collect(src).expect_err("must be refused")
    }

    fn without_folder(&self, message: &str) -> String {
        message.replace(&format!("{}/", self.dir.display()), "")
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn the_file_is_found_next_to_the_c_file_and_its_bounds_are_dampfs() {
    let files = Files::new("found", TWICE_PLUS);
    let asm = files.collect("
        uint16_t twice_plus(uint16_t x, uint8_t k) [[dampf::asm(\"asm/f.s\")]] { return x + x + k; }
        void test_main(void) { twice_plus(3, 4); }").expect("analysed");
    assert_eq!(asm.len(), 1);
    assert_eq!((asm[0].name.as_str(), asm[0].label.as_str()), ("twice_plus", "_twice_plus"));
    assert_eq!(files.without_folder(&asm[0].file), "asm/f.s");
    assert_eq!(asm[0].text.as_deref(), Some(TWICE_PLUS));
    // the bounds dampf's own test expects
    assert_eq!((asm[0].analysis.locals_bytes, asm[0].analysis.best, asm[0].analysis.worst), (0, 168, 168));
}

/// The folder is that of the file with the definition, also when that is a header. `-I` is for
/// headers only.
#[test]
fn the_file_is_next_to_the_header_that_defines_the_function() {
    let files = Files::new("header", "not this one");
    let folder = files.dir.join("kit");
    std::fs::create_dir_all(folder.join("asm")).unwrap();
    std::fs::write(folder.join("asm/f.s"), TWICE_PLUS).unwrap();
    std::fs::write(folder.join("asm/only_kit.s"), TWICE_PLUS).unwrap();
    std::fs::write(folder.join("f.h"), "
        #include <stdint.h>
        #include <dampf.h>
        static inline uint16_t twice_plus(uint16_t x, uint8_t k) DAMPF_ASM(\"asm/f.s\") { return x + x + k; }").unwrap();
    let collect = |src: &str| {
        let source = files.dir.join("p.c");
        std::fs::write(&source, src).unwrap();
        let options = dampfr_frontend::pp::Options { include_dirs: vec![folder.display().to_string()], ..Default::default() };
        let text = dampfr_frontend::pp::preprocess(&source.display().to_string(), &options).unwrap_or_else(|e| panic!("{e}"));
        asm_functions::collect(&files.parse(&text), "test_main", true, &HashMap::default()).map_err(|e| files.without_folder(&e.to_string()))
    };

    let asm = collect("#include <f.h>\nvoid test_main(void) { twice_plus(3, 4); }\n").expect("analysed");
    assert_eq!(files.without_folder(&asm[0].file), "kit/asm/f.s");
    assert_eq!(asm[0].text.as_deref(), Some(TWICE_PLUS));

    let e = collect("#include <f.h>\nuint16_t g(void) DAMPF_ASM(\"asm/only_kit.s\") { return 1; }\nvoid test_main(void) { g(); }\n");
    assert_eq!(e.expect_err("must be refused"),
        "p.c:2:10: error: the assembly of 'g', asm/only_kit.s, does not exist (DAMPF_ASM names it relative to the C file)");
}

#[test]
fn a_file_with_two_functions_is_one_module() {
    let one = |name: &str| format!("        .export _{name}\n        .segment \"C_{name}\"\n.proc _{name}\n        \
        lda     #1\n        rtl\n.endproc\n");
    let files = Files::new("shared", &format!("        .p816\n        .smart  off\n        .a16\n        .i16\n{}{}", one("a"), one("b")));
    let asm = files.collect("
        uint16_t a(void) [[dampf::asm(\"asm/f.s\")]] { return 1; }
        uint16_t b(void) [[dampf::asm(\"asm/../asm/f.s\")]] { return 1; }
        void test_main(void) { a(); b(); }").expect("analysed");
    assert_eq!(asm.iter().map(|a| a.text.is_some()).collect::<Vec<_>>(), [true, false]);
}

#[test]
fn what_cannot_be_written_in_assembly_is_refused() {
    let files = Files::new("refused", TWICE_PLUS);
    assert_eq!(files.error("uint16_t f(void) [[dampf::asm(\"asm/g.s\")]] { return 1; }\nvoid test_main(void) { f(); }"),
        "p.c:2:10: error: the assembly of 'f', asm/g.s, does not exist (DAMPF_ASM names it relative to the C file)");
    assert_eq!(files.error("void test_main(void) [[dampf::asm(\"asm/f.s\")]] { }"),
        "p.c:2:6: error: the entry function 'test_main' cannot be written in assembly");
    assert_eq!(files.error("uint16_t f(uint16_t locals) [[dampf::asm(\"asm/f.s\")]] { return locals; }\nvoid test_main(void) { f(1); }"),
        "p.c:2:21: error: the parameter 'locals' has the name of the locals' symbol _f__locals of an assembly function; rename it");
}

#[test]
fn an_error_in_the_assembly_is_at_its_own_line() {
    let program = "
        uint16_t other(uint16_t y) { return y; }
        uint16_t twice_plus(uint16_t x, uint8_t k) [[dampf::asm(\"asm/f.s\")]] { return x + x + k; }
        void test_main(void) { twice_plus(other(3), 4); }";
    let rts = Files::new("rts", &TWICE_PLUS.replace("rtl", "rts"));
    assert!(rts.error(program).starts_with("asm/f.s:16:1: error: RTS"), "{}", rts.error(program));
    let other = Files::new("other", &TWICE_PLUS.replace("lda     z:_twice_plus__k", "lda     z:_other__y"));
    assert_eq!(other.error(program), "asm/f.s:10:1: error: touches _other__y, a place in another function's frame");
}

#[test]
fn an_interrupt_handler_may_not_reach_an_assembly_function() {
    let seven = "        .p816\n        .smart  off\n        .a16\n        .i16\n        .export _seven\n        .segment \"C_seven\"\n\
        .proc _seven\n        lda     #7\n        rtl\n.endproc\n";
    let files = Files::new("interrupt", seven);
    let check = |src: &str| {
        let mut program = files.program(src);
        let asm = asm_functions::collect(&program, "test_main", true, &HashMap::default()).expect("analysed");
        let contexts = dampfr_mir::context_copies::run(&mut program, "test_main").expect("well formed");
        asm_functions::check_interrupts(&asm, &contexts, &program).map_err(|e| files.without_folder(&e.to_string()))
    };
    let seven = "uint16_t g;\nuint16_t seven(void) [[dampf::asm(\"asm/f.s\")]] { return 7; }\nvoid through(void) { g = seven(); }\n";
    assert_eq!(check(&format!("{seven}[[dampf::interrupt(irq)]] void on_irq(void) {{ through(); }}\nvoid test_main(void) {{ g = 1; }}")),
        Err("p.c:3:10: error: 'seven' is written in assembly (asm/f.s) and reached from the IRQ handler 'on_irq': an assembly \
            function assumes the direct page 0 and the main code's frames and may use the CPU's multiplier, so interrupt code \
            cannot call it yet (docs/hints.md, DAMPF_ASM)".to_string()));
    // also through a function that the main code calls too, of which the handler gets a copy
    assert!(check(&format!("{seven}[[dampf::interrupt(irq)]] void on_irq(void) {{ through(); }}\nvoid test_main(void) {{ through(); }}"))
        .is_err_and(|e| e.contains("reached from the IRQ handler 'on_irq'")));
    // the main code may, also next to a handler
    assert_eq!(check(&format!("{seven}[[dampf::interrupt(irq)]] void on_irq(void) {{ g = 2; }}\nvoid test_main(void) {{ through(); }}")), Ok(()));
}
