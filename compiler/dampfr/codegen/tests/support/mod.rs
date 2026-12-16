//! What the tests of the LIR passes share: a function from its text, and its instructions as `mnemonic operand`.

#![allow(dead_code)] // each test file uses part of it

use dampfr_codegen::lir::{parser, LFunction};

/// The function `f` with this body: instructions indented, labels at the start of their line.
pub fn function(body: &str) -> LFunction {
    let unit = parser::parse(&format!(".proc f\n{body}\n.endproc\n")).expect("the LIR parses");
    unit.functions().next().expect("a function").clone()
}

/// The function `f` with these lines: a line that ends in `:` is a label, any other an instruction.
pub fn function_of(lines: &[&str]) -> LFunction {
    let body: Vec<String> =
        lines.iter().map(|l| if l.ends_with(':') { l.to_string() } else { format!("        {l}") }).collect();
    function(&body.join("\n"))
}

/// The instructions in layout order, without the labels.
pub fn code(f: &LFunction) -> Vec<String> {
    f.instrs().iter().map(|i| match &i.operand {
        Some(operand) => format!("{} {operand}", i.mnemonic),
        None => i.mnemonic.to_string(),
    }).collect()
}
