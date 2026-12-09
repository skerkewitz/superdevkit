//! Tiny MirCodeGen (slice-2): emits ca65 assembly text for a very small MIR subset.
//!
//! Scope:
//! - Globals of scalar size (1 or 2 bytes), zero-initialised (BSS) or with a constant
//!   byte/word initialiser (DATA).
//! - A `void f(void)` function whose body is a sequence of `store i8 @g, const` instructions
//!   terminated by `ret`.
//!
//! Anything else returns an error — the real MIR → LIR selector (MirCodeGen + ArithSelection +
//! BranchSelection + CallSelection + FrameLayout + PlaceColouring + RegisterChoice + Selection
//! + SelectionPlan + Weights + MemorySelection + Timing) is slice-3.
//!
//! The output text is **not** byte-identical to Java's `.s`: cycle columns, `.dbg line`,
//! header comments and MIR-source comments are omitted (they don't affect ROM bytes). What
//! matters is that the ROM `.sfc` built from the emitted text matches Java's, which it does on
//! the fixture tested in `tests/rom_byte_identity.rs`.

use std::fmt::Write;

use rust_mir::mir::{self, Module, Op, Value};

/// Emit the asm text for a whole module. The `entry` function is marked with `dampf_entry`.
pub fn emit_module(module: &Module, entry: &str) -> Result<String, String> {
    let mut out = String::new();
    writeln!(out, "        .p816").unwrap();
    writeln!(out, "        .smart  off").unwrap();
    writeln!(out, "        .a16").unwrap();
    writeln!(out, "        .i16").unwrap();
    writeln!(out, "        .importzp dampf_regs, dampf_ptr").unwrap();
    writeln!(out, "        .import dampf_mul16, dampf_mul32, dampf_udiv16, dampf_udiv32, dampf_sdiv32").unwrap();
    writeln!(out).unwrap();
    writeln!(out, "R0  = dampf_regs+0").unwrap();
    writeln!(out, "R2  = dampf_regs+2").unwrap();
    writeln!(out, "R4  = dampf_regs+4").unwrap();
    writeln!(out, "R6  = dampf_regs+6").unwrap();
    writeln!(out, "R8  = dampf_regs+8").unwrap();
    writeln!(out, "R10 = dampf_regs+10").unwrap();
    writeln!(out, "R12 = dampf_regs+12").unwrap();
    writeln!(out, "R14 = dampf_regs+14").unwrap();
    writeln!(out, "dampf_frame = $0020").unwrap();
    writeln!(out).unwrap();

    for g in &module.globals {
        emit_global(&mut out, g)?;
    }
    writeln!(out).unwrap();

    writeln!(out, "        .export dampf_entry").unwrap();
    writeln!(out, "dampf_entry = {entry}").unwrap();
    writeln!(out).unwrap();

    for f in &module.functions {
        emit_function(&mut out, module, f)?;
    }
    Ok(out)
}

fn emit_global(out: &mut String, g: &mir::Global) -> Result<(), String> {
    if g.read_only {
        return Err(format!("slice-2 tiny MirCodeGen: read-only global '{}' is not supported", g.symbol));
    }
    if g.size != 1 && g.size != 2 {
        return Err(format!(
            "slice-2 tiny MirCodeGen: global '{}' is {} bytes (only 1 or 2 supported)",
            g.symbol, g.size
        ));
    }
    if g.init.is_empty() {
        // Zero-initialised: BSS.
        writeln!(out, "        .segment \"BSS\"").unwrap();
        writeln!(out, "{}:     .res    {}", g.symbol, g.size).unwrap();
        writeln!(out).unwrap();
        Ok(())
    } else {
        // Initialised: DATA with .byte/.word.
        writeln!(out, "        .segment \"DATA\"").unwrap();
        writeln!(out, "{}:", g.symbol).unwrap();
        for d in &g.init {
            if d.symbol.is_some() {
                return Err(format!("slice-2 tiny MirCodeGen: symbolic init for '{}' not supported", g.symbol));
            }
            match d.size {
                1 => writeln!(out, "        .byte   ${:02X}", d.value as u8).unwrap(),
                2 => writeln!(out, "        .word   ${:04X}", d.value as u16).unwrap(),
                n => return Err(format!("slice-2 tiny MirCodeGen: init datum size {n} not supported")),
            }
        }
        writeln!(out).unwrap();
        Ok(())
    }
}

fn emit_function(out: &mut String, module: &Module, f: &mir::Function) -> Result<(), String> {
    if !f.params.is_empty() {
        return Err(format!(
            "slice-2 tiny MirCodeGen: function '{}' has parameters (not supported)",
            f.name
        ));
    }
    if !matches!(f.result, mir::MType::Void) {
        return Err(format!(
            "slice-2 tiny MirCodeGen: function '{}' returns non-void (not supported)",
            f.name
        ));
    }
    if f.blocks.len() != 1 {
        return Err(format!(
            "slice-2 tiny MirCodeGen: function '{}' has {} blocks (only 1 supported)",
            f.name, f.blocks.len()
        ));
    }
    writeln!(out, "        .segment \"C_{}\"", f.name.strip_prefix('_').unwrap_or(&f.name)).unwrap();
    writeln!(out, ".proc {}", f.name).unwrap();
    let b = &f.blocks[0];
    // Slice-2 budget: a single store (of an i8 or i16 constant to a global) followed by ret.
    // Rejecting anything bigger keeps us from accidentally "accepting" an exec test whose MIR
    // happens to match the opcode shape but whose byte output drifts from Java's. Slice-3 drops
    // this check once the real selector is in.
    if b.instrs.len() > 2 {
        return Err(format!(
            "slice-2 tiny MirCodeGen: block '{}' has {} instructions (only 1 store + ret supported)",
            b.name, b.instrs.len()
        ));
    }
    writeln!(out, "{}:", b.name).unwrap();
    for &iid in &b.instrs {
        let ins = &f.nodes[iid.0];
        emit_instr(out, module, ins)?;
    }
    writeln!(out, ".endproc").unwrap();
    writeln!(out).unwrap();
    Ok(())
}

fn emit_instr(out: &mut String, _module: &Module, ins: &mir::Instr) -> Result<(), String> {
    match &ins.op {
        Op::Store { is_volatile: _ } => {
            // Expect: operands = [address, value]; address is a Value::GlobalAddr, value is a
            // Value::Const. This is the only form slice-2's tiny generator handles. The size
            // of the store comes from the value's type (`ins.ty` is void for stores).
            if ins.ops.len() != 2 {
                return Err(format!("store with {} operands (expected 2)", ins.ops.len()));
            }
            let addr = &ins.ops[0];
            let value = &ins.ops[1];
            let value_ty = match value {
                Value::Const { ty, .. } => *ty,
                other => return Err(format!("store of non-constant value {other:?} not supported")),
            };
            let ty = match value_ty {
                mir::MType::I8 => 8,
                mir::MType::I16 => 16,
                t => return Err(format!("store of type {t} not supported")),
            };
            let symbol = match addr {
                Value::GlobalAddr(name) => name.clone(),
                other => return Err(format!("store to non-global operand {other:?} not supported")),
            };
            let n = match value {
                Value::Const { bits, .. } => *bits,
                other => return Err(format!("store of non-constant value {other:?} not supported")),
            };
            match ty {
                8 => {
                    writeln!(out, "        sep     #$20").unwrap();
                    writeln!(out, "        .a8").unwrap();
                    writeln!(out, "        lda     #${:02X}", n as u8).unwrap();
                    writeln!(out, "        .a16").unwrap();
                    writeln!(out, "        sta     {symbol}").unwrap();
                }
                16 => {
                    writeln!(out, "        lda     #${:04X}", n as u16).unwrap();
                    writeln!(out, "        sta     {symbol}").unwrap();
                }
                _ => unreachable!(),
            }
            Ok(())
        }
        Op::Ret => {
            // void return: restore A16 then RTL. Matches Java's post-ret state.
            writeln!(out, "        rep     #$20").unwrap();
            writeln!(out, "        rtl").unwrap();
            Ok(())
        }
        other => Err(format!("slice-2 tiny MirCodeGen: MIR op {other:?} not supported")),
    }
}
