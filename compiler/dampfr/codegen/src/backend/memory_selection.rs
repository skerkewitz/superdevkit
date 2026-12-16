//! Rust port of `dampf.backend.MemorySelection` (249 LOC Java) — instruction selection for
//! loads, stores and copies: addresses, indexes and pointers.
//!
//! All of the Java file is ported here. The entry points `load`, `store`, and `copy` take a
//! [`Selection`] plus the MIR instruction id and emit LIR. The helpers (`fixed_at`, `is_fixed`,
//! `y_at`, `via`, `address`, MVN) are public within the crate so the `MirCodeGen` driver and the
//! other selectors can call them.

use dampfr_frontend::collections::HashSet;

use dampfr_mir::mir::{InstrId, Op, Value};

use crate::backend::frame_layout::{self as fl, Address};
use crate::backend::selection::{self as sel_mod, imm, ptr_p, ptr_q, Selection};
use crate::lir::{Index, LOperand, Mem, Raw, Width};
use crate::snes;

/// MVN threshold (Java `MVN_THRESHOLD = 8`). A copy of this many bytes or more between two
/// statically-banked addresses emits MVN; shorter copies use the `[dp],y` loop.
const MVN_THRESHOLD: i32 = 8;

/// Instructions dampf uses with an absolute,Y operand (Java `ABS_Y`).
fn abs_y() -> HashSet<&'static str> {
    HashSet::from_iter(["lda", "sta", "adc", "sbc", "and", "ora", "eor", "cmp"])
}

// ---------------------------------------------------------------- helpers

/// MIR-level address of a value (`FrameLayout.address` wrapped). Java: `address(Value)`.
pub fn address(sel: &Selection, v: &Value) -> Address {
    sel.address(v)
}

/// Whether the address goes to a fixed (direct) location (no pointer dereference). Mirrors
/// Java `isFixed(Address)`.
pub fn is_fixed(sel: &Selection, a: &Address) -> bool {
    sel.is_fixed(a)
}

/// The operand of `mnemonic` for a memory access at byte `k` of the object at [`Address`] `a`,
/// or `None` if it goes through a pointer. Loads X with the index first, or Y when the
/// instruction has an `abs,Y` form and the host prefers Y. Mirrors `MemorySelection.fixedAt`.
pub fn fixed_at(sel: &mut Selection, a: &Address, k: i32, mnemonic: &str) -> Option<LOperand> {
    let f = sel.fixed(&a.base, a.offset + k)?;
    let Some(ix_val) = a.index.clone() else {
        return Some(LOperand::Mem(f));
    };

    // Follow through MIR copies to find what the index really is.
    let ix_through = sel_mod::through_copies(&ix_val, &sel.function).clone();
    if let Value::Instr(ix_id) = &ix_through {
        if sel.x_resident.contains_key(ix_id) || sel.x_steps.contains_key(ix_id) {
            // X holds the loop's index already (or the stepped one).
            return Some(LOperand::Mem(f.indexed(Index::X)));
        }
    }

    let index_op = sel.operand_of(&a.index.clone().unwrap(), 0);
    let abs_y_set = abs_y();
    let y_form = abs_y_set.contains(mnemonic)
        && f.width != Width::Dp
        && f.width != Width::Long;
    let prefer_y = sel.y_indexes.contains(&ix_through);

    // In Java this is `sel.xHolds != null && !(sel.xHolds instanceof LOperand.Imm)` — a
    // non-immediate value is "committed" to X.
    let x_holds_non_imm = sel.x_holds.as_ref().is_some_and(|o| !matches!(o, LOperand::Imm(_)));

    if y_form
        && !sel_mod::same(Some(&index_op), sel.x_holds.as_ref())
        && (sel_mod::same(Some(&index_op), sel.y_holds.as_ref())
            || prefer_y
            || sel.x_taken.is_some()
            || x_holds_non_imm)
    {
        sel.ins("ldy", Some(index_op));
        return Some(LOperand::Mem(f.indexed(Index::Y)));
    }
    sel.ins("ldx", Some(index_op));
    Some(LOperand::Mem(f.indexed(Index::X)))
}

/// Y for a `[dp],y` access at byte `k` of the object at [`Address`] `a`: a constant offset, the
/// index (a pointer plus a 16-bit value that is never negative), or `INY INY` for the next
/// word. Mirrors `MemorySelection.yAt`.
pub fn y_at(sel: &mut Selection, a: &Address, k: i32) {
    match &a.index {
        None => {
            sel.ins("ldy", Some(LOperand::Imm(imm((a.offset + k) as i64))));
        }
        Some(ix) => {
            if k == 0 {
                let op = sel.operand_of(ix, 0);
                sel.ins("ldy", Some(op));
            } else {
                sel.ins("iny", None);
                sel.ins("iny", None);
            }
        }
    }
}

/// The `[dp],y` operand for a pointer: either its own place if that is in the direct page, or
/// `dampf_ptr` (or `dampf_ptr+4`) after copying the value there, unless it is there already.
/// Mirrors `MemorySelection.via`.
pub fn via(sel: &mut Selection, pointer: Value, dp: &Mem) -> LOperand {
    // Follow through transparent instructions.
    let mut p = pointer;
    while let Value::Instr(iid) = &p {
        if !fl::transparent(&sel.function, *iid) {
            break;
        }
        let inner = sel.function.nodes[iid.0].ops[0].clone();
        p = inner;
    }

    // If the pointer's own place is in the direct page, use it directly as `[place],y`.
    if let Value::Param(pid) = &p {
        let off = *sel.place.get(&fl::FrameKey::Param(*pid)).expect("no place for param");
        if snes::in_direct_page(off, 4) {
            return LOperand::Mem(Mem::new(
                Width::None,
                crate::lir::FRAME,
                off,
                Index::Y,
                true,
            ).owned(crate::lir::Owner { key: format!("p{}", pid.0).into(), incoming: false, word: 0 }));
        }
    } else if let Value::Instr(iid) = &p {
        let off = *sel.place.get(&fl::FrameKey::Instr(*iid)).expect("no place for instr");
        if snes::in_direct_page(off, 4) {
            return LOperand::Mem(Mem::new(
                Width::None,
                crate::lir::FRAME,
                off,
                Index::Y,
                true,
            ).owned(crate::lir::Owner { key: format!("i{}", iid.0).into(), incoming: false, word: 0 }));
        }
    }

    // Else copy the pointer into dampf_ptr (or dampf_ptr+4) and use the VIA operand.
    let first = dp.offset == 0;
    let same_as_held = if first {
        same_pointer_value(&p, &sel.ptr_p_val)
    } else {
        same_pointer_value(&p, &sel.ptr_q_val)
    };
    let is_undef = matches!(&p, Value::Undef(_));
    if !same_as_held || is_undef {
        sel.pointer(p.clone(), dp);
        if first {
            sel.ptr_p_val = Some(p.clone());
        } else {
            sel.ptr_q_val = Some(p.clone());
        }
    }
    LOperand::Mem(if first { sel_mod::via_p() } else { sel_mod::via_q() })
}

fn same_pointer_value(v: &Value, held: &Option<Value>) -> bool {
    match held {
        Some(h) => Value::same(h, v),
        None => false,
    }
}

// ---------------------------------------------------------------- load

/// Select the LIR for a load. Java: `MemorySelection.load(Instr.Load l)`.
pub fn load(sel: &mut Selection, iid: InstrId) {
    let instr = sel.function.nodes[iid.0].clone();
    let is_volatile = matches!(instr.op, Op::Load { is_volatile: true });
    let addr = instr.ops[0].clone();
    let a = sel.address(&addr);
    let direct = sel.is_fixed(&a);
    let via_op: Option<LOperand> = if direct {
        None
    } else {
        Some(via(sel, a.base.clone(), &ptr_p()))
    };
    let t = instr.ty;
    if t.size() == 1 {
        if !direct {
            y_at(sel, &a, 0);
        }
        if is_volatile {
            sel.ins("sep", Some(LOperand::Imm(sel_mod::width_imm())));
            let op = if direct {
                fixed_at(sel, &a, 0, "lda").expect("direct lda has fixed_at")
            } else {
                via_op.clone().unwrap()
            };
            sel.ins("lda", Some(op));
            sel.ins("rep", Some(LOperand::Imm(sel_mod::width_imm())));
        } else {
            let op = if direct {
                fixed_at(sel, &a, 0, "lda").expect("direct lda has fixed_at")
            } else {
                via_op.clone().unwrap()
            };
            sel.ins("lda", Some(op));
        }
        sel.mask_result(iid);
        sel.result(iid, 0);
        return;
    }
    for w in 0..sel_mod::words(t) as i32 {
        if !direct {
            y_at(sel, &a, 2 * w);
        }
        let op = if direct {
            fixed_at(sel, &a, 2 * w, "lda").expect("direct lda has fixed_at")
        } else {
            via_op.clone().unwrap()
        };
        sel.ins("lda", Some(op));
        sel.result(iid, w);
    }
}

// ---------------------------------------------------------------- store

/// Select the LIR for a store. Java: `MemorySelection.store(Instr.Store s)`.
pub fn store(sel: &mut Selection, iid: InstrId) {
    let instr = sel.function.nodes[iid.0].clone();
    let addr = instr.ops[0].clone();
    let value = instr.ops[1].clone();
    let a = sel.address(&addr);
    let t = value.ty(&sel.function);
    let direct = sel.is_fixed(&a);
    let via_op: Option<LOperand> = if direct { None } else {
        Some(via(sel, a.base.clone(), &ptr_p()))
    };

    // STZ fast path: a direct store of a 0 constant.
    if direct {
        if let Value::Const { bits: 0, .. } = &value {
            let at0 = fixed_at(sel, &a, 0, "stz").expect("direct stz");
            let at0_long = matches!(&at0, LOperand::Mem(m) if m.width == Width::Long);
            if !at0_long {
                if t.size() == 1 {
                    sel.ins("sep", Some(LOperand::Imm(sel_mod::width_imm())));
                    sel.ins("stz", Some(at0));
                    sel.ins("rep", Some(LOperand::Imm(sel_mod::width_imm())));
                    return;
                }
                sel.ins("stz", Some(at0));
                for w in 1..sel_mod::words(t) as i32 {
                    let at = fixed_at(sel, &a, 2 * w, "stz").expect("direct stz");
                    sel.ins("stz", Some(at));
                }
                return;
            }
        }
    }

    if t.size() == 1 {
        let vop = sel.operand_of(&value, 0);
        sel.ins("lda", Some(vop));
        if !direct {
            y_at(sel, &a, 0);
        }
        sel.ins("sep", Some(LOperand::Imm(sel_mod::width_imm())));
        let op = if direct {
            fixed_at(sel, &a, 0, "sta").expect("direct sta")
        } else {
            via_op.clone().unwrap()
        };
        sel.ins("sta", Some(op));
        sel.ins("rep", Some(LOperand::Imm(sel_mod::width_imm())));
        return;
    }
    for w in 0..sel_mod::words(t) as i32 {
        let vop = sel.operand_of(&value, w);
        sel.ins("lda", Some(vop));
        if !direct {
            y_at(sel, &a, 2 * w);
        }
        let op = if direct {
            fixed_at(sel, &a, 2 * w, "sta").expect("direct sta")
        } else {
            via_op.clone().unwrap()
        };
        sel.ins("sta", Some(op));
    }
}

// ---------------------------------------------------------------- copy

/// Whether a copy becomes a block move: 8 bytes or more, both banks known, the destination's the
/// one DBR has (MVN changes DBR to it). It needs A, X and Y. Mirrors `MemorySelection.moves`.
pub fn moves(sel: &Selection, dst: &Value, src: &Value, size: i32) -> bool {
    size >= MVN_THRESHOLD
        && bank_operand(sel, src).is_some()
        && bank_operand(sel, dst) == Some(bank(snes::FRAME_BANK))
}

/// Select the LIR for a `copy` MIR instruction. Mirrors `MemorySelection.copy(Instr.Copy c)`.
pub fn copy(sel: &mut Selection, iid: InstrId) {
    let instr = sel.function.nodes[iid.0].clone();
    let Op::Copy { size } = instr.op else {
        panic!("memory_selection::copy called on non-copy op");
    };
    let dst = instr.ops[0].clone();
    let src = instr.ops[1].clone();
    if moves(sel, &dst, &src, size) {
        emit_mvn(sel, &src, &dst, size);
        return;
    }

    // Pointer-based copy.
    sel.pointer(src.clone(), &ptr_p());
    sel.pointer(dst.clone(), &ptr_q());
    sel.ptr_p_val = Some(src);
    sel.ptr_q_val = Some(dst);

    if size % 2 == 1 {
        sel.ins("ldy", Some(LOperand::Imm(imm((size - 1) as i64))));
        sel.ins("sep", Some(LOperand::Imm(sel_mod::width_imm())));
        sel.ins("lda", Some(LOperand::Mem(sel_mod::via_p())));
        sel.ins("sta", Some(LOperand::Mem(sel_mod::via_q())));
        sel.ins("rep", Some(LOperand::Imm(sel_mod::width_imm())));
    }
    if size >= 2 {
        let loop_label = sel.next_label();
        sel.ins("ldy", Some(LOperand::Imm(imm(((size & !1) - 2) as i64))));
        sel.place(&loop_label);
        sel.out.loop_bound(&loop_label, (size / 2) as u32);
        sel.ins("lda", Some(LOperand::Mem(sel_mod::via_p())));
        sel.ins("sta", Some(LOperand::Mem(sel_mod::via_q())));
        sel.ins("dey", None);
        sel.ins("dey", None);
        sel.ins("bpl", Some(LOperand::Label(crate::lir::Label::new(loop_label))));
    }
}

/// `mvn source, destination` copies A + 1 bytes from X in the one bank to Y in the other. The bank
/// read is the operand's, not DBR; DBR becomes the destination's, which it is already.
fn emit_mvn(sel: &mut Selection, src: &Value, dst: &Value, size: i32) {
    let banks = format!("{},{}", bank_operand(sel, src).expect("known"), bank_operand(sel, dst).expect("known"));
    let s0 = sel.operand_of(src, 0);
    sel.ins("ldx", Some(s0));
    let d0 = sel.operand_of(dst, 0);
    sel.ins("ldy", Some(d0));
    sel.ins("lda", Some(LOperand::Imm(imm((size - 1) as i64))));
    sel.ins("mvn", Some(LOperand::Raw(Raw { text: banks })));
    sel.x_holds = None;
    sel.y_holds = None;
}

/// The bank of an address as an operand of MVN, or `None` if it is only known at run time. The
/// address is followed back to its base: an object never crosses a bank, so a byte offset stays in
/// it. Variables and slots have a fixed bank (`#$7E`, or `#$7F` for the second bank); constant data
/// lies in the ROM bank the linker gives it (`#^symbol`). Mirrors `MemorySelection.bankOperand`.
fn bank_operand(sel: &Selection, v: &Value) -> Option<String> {
    let mut base = v.clone();
    loop {
        match &base {
            Value::Instr(iid) => {
                let node = &sel.function.nodes[iid.0];
                if matches!(node.op, Op::PtrAdd) {
                    base = node.ops[0].clone();
                    continue;
                }
                break;
            }
            _ => break,
        }
    }
    match &base {
        Value::GlobalAddr(sym) if sel.rom.contains(sym) => Some(format!("#^{sym}")),
        Value::GlobalAddr(sym) => Some(bank(sel.bank_of(sym))),
        Value::SlotAddr(_) => Some(bank(snes::FRAME_BANK)),
        _ => None,
    }
}

fn bank(bank: i32) -> String {
    format!("#${:02X}", bank & 0xFF)
}

// ---------------------------------------------------------------- tests

#[cfg(test)]
mod tests;
