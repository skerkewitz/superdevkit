//! MIR as text. Direct port of `dampf.mir.Printer`. The format is byte-for-byte identical
//! to the Java side, so a plain text diff proves equivalence of the two lowerers.
//!
//! One instruction per line; the format itself is documented on `dampf.mir.Printer`.
//!
//! Instructions are numbered `%0, %1, ...` in block order (value-producing only); Java does
//! this with `MFunction.number()`. Here it is a local pass: we build an InstrId → id map
//! before rendering a function.

use crate::mir::*;
use dampfr_frontend::collections::HashMap;
use std::path::Path;

pub fn print(m: &Module) -> String {
    let mut out = String::new();
    for g in &m.globals {
        print_global(g, &mut out);
    }
    for f in &m.functions {
        out.push('\n');
        print_function(f, &mut out);
    }
    out
}

fn print_global(g: &Global, out: &mut String) {
    out.push_str("global @");
    out.push_str(&g.symbol);
    out.push_str(" : ");
    out.push_str(&g.size.to_string());
    if g.read_only {
        out.push_str(" const");
    }
    if !g.init.is_empty() {
        out.push_str(" = [");
        for (k, d) in g.init.iter().enumerate() {
            if k != 0 {
                out.push_str(", ");
            }
            out.push_str(&d.offset.to_string());
            out.push_str(": ");
            if let Some(sym) = &d.symbol {
                out.push_str("ptr @");
                out.push_str(sym);
                if d.value != 0 {
                    if d.value > 0 {
                        out.push('+');
                    }
                    out.push_str(&d.value.to_string());
                }
            } else {
                let t = match d.size {
                    1 => MType::I8,
                    2 => MType::I16,
                    _ => MType::I32,
                };
                out.push_str(&format!("{} {}", t, t.signed(d.value)));
            }
        }
        out.push(']');
    }
    out.push('\n');
}

fn print_function(f: &Function, out: &mut String) {
    let ids = number(f);

    out.push_str("func @");
    out.push_str(&f.name);
    out.push('(');
    for (i, p) in f.params.iter().enumerate() {
        if i != 0 {
            out.push_str(", ");
        }
        out.push_str(&format!("{} %{}", p.ty, p.name));
    }
    out.push_str(") -> ");
    out.push_str(&format!("{}", f.result));
    out.push_str(" {\n");

    for s in &f.slots {
        out.push_str(&format!("    slot ${} : {}\n", s.name, s.size));
    }

    // Block index map (so preds can be deduped and sorted by block order).
    let block_order: HashMap<usize, usize> = f
        .blocks
        .iter()
        .enumerate()
        .map(|(i, _)| (i, i))
        .collect();

    for (bi, b) in f.blocks.iter().enumerate() {
        out.push_str(&b.name);
        out.push(':');
        if !b.preds.is_empty() {
            let mut preds: Vec<BlockId> = b.preds.clone();
            preds.sort_by_key(|p| block_order[&p.0]);
            preds.dedup();
            out.push_str("                    ; from ");
            for (k, p) in preds.iter().enumerate() {
                if k != 0 {
                    out.push_str(", ");
                }
                out.push_str(&f.blocks[p.0].name);
            }
        }
        out.push('\n');

        for iid in &b.instrs {
            let text = instr_text(f, &ids, *iid);
            out.push_str("    ");
            out.push_str(&text);
            let pos = &f.nodes[iid.0].pos;
            // Matches Java's `i.pos() != null` — we always carry a pos, but dampfr-frontend can hand
            // us a synthetic-looking pos; print it the same way.
            if !pos.file.is_empty() {
                let pad = std::cmp::max(1, 44usize.saturating_sub(text.len()));
                for _ in 0..pad {
                    out.push(' ');
                }
                out.push_str("; ");
                let file_name = Path::new(pos.file.as_str()).file_name()
                    .map(|f| f.to_string_lossy().to_string())
                    .unwrap_or_else(|| pos.file.to_string());
                out.push_str(&file_name);
                out.push(':');
                out.push_str(&pos.line.to_string());
            }
            out.push('\n');
        }
        let _ = bi;
    }

    out.push_str("}\n");
}

/// Numbers value-producing instructions %0, %1, ... in block order. Mirrors `MFunction.number`.
fn number(f: &Function) -> HashMap<usize, i32> {
    let mut out = HashMap::default();
    let mut n = 0i32;
    for b in &f.blocks {
        for iid in &b.instrs {
            if f.nodes[iid.0].ty != MType::Void {
                out.insert(iid.0, n);
                n += 1;
            } else {
                out.insert(iid.0, -1);
            }
        }
    }
    out
}

fn value_text(f: &Function, ids: &HashMap<usize, i32>, v: &Value) -> String {
    match v {
        Value::Const { ty, bits, .. } => {
            if *ty == MType::I1 {
                if *bits != 0 { "true".to_string() } else { "false".to_string() }
            } else {
                ty.signed(*bits).to_string()
            }
        }
        Value::Param(p) => format!("%{}", f.params[p.0].name),
        Value::GlobalAddr(s) => format!("@{}", s),
        Value::SlotAddr(s) => format!("${}", f.slots[s.0].name),
        Value::Undef(_) => "undef".to_string(),
        Value::Instr(i) => format!("%{}", ids[&i.0]),
    }
}

fn value_ty(f: &Function, v: &Value) -> MType {
    v.ty(f)
}

/// One instruction rendered as text, without a trailing source-position comment. Numbers the
/// function on the fly so callers (verifier, assertion messages) don't need to carry a map.
/// Matches `dampf.mir.Printer.instr(Instr)`.
pub fn instr_text_bare(f: &Function, iid: InstrId) -> String {
    let ids = number(f);
    instr_text(f, &ids, iid)
}

/// The name of an instruction's value as the printer writes it (`%3`): Java's `Instr.toString()`.
pub fn value_name(f: &Function, iid: InstrId) -> String {
    format!("%{}", number(f)[&iid.0])
}

fn instr_text(f: &Function, ids: &HashMap<usize, i32>, iid: InstrId) -> String {
    let instr = &f.nodes[iid.0];
    let lhs = if instr.ty == MType::Void {
        String::new()
    } else {
        format!("%{} = ", ids[&iid.0])
    };
    let rhs = match &instr.op {
        Op::Bin(b) => format!(
            "{} {} {}, {}",
            bin_op(*b),
            instr.ty,
            value_text(f, ids, &instr.ops[0]),
            value_text(f, ids, &instr.ops[1])
        ),
        Op::Cmp(pred) => format!(
            "cmp {} {} {}, {}",
            pred_text(*pred),
            value_ty(f, &instr.ops[0]),
            value_text(f, ids, &instr.ops[0]),
            value_text(f, ids, &instr.ops[1])
        ),
        Op::Cast(k) => format!(
            "{} {} {} to {}",
            cast_text(*k),
            value_ty(f, &instr.ops[0]),
            value_text(f, ids, &instr.ops[0]),
            instr.ty
        ),
        Op::PtrAdd => format!(
            "ptradd {}, {} {}",
            value_text(f, ids, &instr.ops[0]),
            value_ty(f, &instr.ops[1]),
            value_text(f, ids, &instr.ops[1])
        ),
        Op::Load { is_volatile } => format!(
            "load{} {} {}",
            if *is_volatile { " volatile" } else { "" },
            instr.ty,
            value_text(f, ids, &instr.ops[0])
        ),
        Op::Store { is_volatile } => format!(
            "store{} {} {}, {}",
            if *is_volatile { " volatile" } else { "" },
            value_ty(f, &instr.ops[1]),
            value_text(f, ids, &instr.ops[0]),
            value_text(f, ids, &instr.ops[1])
        ),
        Op::Copy { size } => format!(
            "copy {} {}, {}",
            size,
            value_text(f, ids, &instr.ops[0]),
            value_text(f, ids, &instr.ops[1])
        ),
        Op::Call { callee } => {
            let mut s = format!("call {} @{}(", instr.ty, callee);
            for (k, v) in instr.ops.iter().enumerate() {
                if k != 0 { s.push_str(", "); }
                s.push_str(&format!("{} {}", value_ty(f, v), value_text(f, ids, v)));
            }
            s.push(')');
            s
        }
        Op::Phi { from } => {
            let mut s = format!("phi {}", instr.ty);
            for (k, (b, v)) in from.iter().zip(instr.ops.iter()).enumerate() {
                if k == 0 { s.push(' '); } else { s.push_str(", "); }
                s.push_str(&format!("[{}, {}]", f.blocks[b.0].name, value_text(f, ids, v)));
            }
            s
        }
        Op::Jump { target } => format!("jump {}", f.blocks[target.0].name),
        Op::Branch { if_true, if_false, .. } => format!(
            "br {}, {}, {}",
            value_text(f, ids, &instr.ops[0]),
            f.blocks[if_true.0].name,
            f.blocks[if_false.0].name
        ),
        Op::Ret => {
            if instr.ops.is_empty() {
                "ret".to_string()
            } else {
                format!(
                    "ret {} {}",
                    value_ty(f, &instr.ops[0]),
                    value_text(f, ids, &instr.ops[0])
                )
            }
        }
        Op::Unreachable => "unreachable".to_string(),
        Op::Switch { cases, targets, otherwise } => {
            let mut s = format!(
                "switch {} {}, {} [",
                value_ty(f, &instr.ops[0]),
                value_text(f, ids, &instr.ops[0]),
                f.blocks[otherwise.0].name
            );
            for (k, (c, t)) in cases.iter().zip(targets.iter()).enumerate() {
                if k != 0 { s.push_str(", "); }
                s.push_str(&format!("{}: {}", c, f.blocks[t.0].name));
            }
            s.push(']');
            s
        }
    };
    format!("{}{}", lhs, rhs)
}

fn bin_op(b: BinOp) -> &'static str {
    match b {
        BinOp::Add => "add", BinOp::Sub => "sub", BinOp::Mul => "mul",
        BinOp::Udiv => "udiv", BinOp::Sdiv => "sdiv", BinOp::Urem => "urem", BinOp::Srem => "srem",
        BinOp::And => "and", BinOp::Or => "or", BinOp::Xor => "xor",
        BinOp::Shl => "shl", BinOp::Lshr => "lshr", BinOp::Ashr => "ashr",
        BinOp::Abds => "abds",
    }
}

fn pred_text(p: Pred) -> &'static str {
    match p {
        Pred::Eq => "eq", Pred::Ne => "ne",
        Pred::Ult => "ult", Pred::Ule => "ule", Pred::Ugt => "ugt", Pred::Uge => "uge",
        Pred::Slt => "slt", Pred::Sle => "sle", Pred::Sgt => "sgt", Pred::Sge => "sge",
    }
}

fn cast_text(k: CastKind) -> &'static str {
    match k {
        CastKind::Zext => "zext", CastKind::Sext => "sext", CastKind::Trunc => "trunc",
        CastKind::PtrToInt => "ptrtoint", CastKind::IntToPtr => "inttoptr",
    }
}
