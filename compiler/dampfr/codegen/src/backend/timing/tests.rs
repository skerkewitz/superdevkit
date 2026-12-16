use super::*;
use dampfr_frontend::source::SourcePos;
use dampfr_mir::mir::{Instr, MType, Op};
use std::sync::Arc;

fn pos() -> SourcePos { SourcePos { file: Arc::new("t.c".to_string()), line: 1, col: 1 } }

#[test]
fn empty_body_bound_is_finite() {
    let mut f = Function::new("f".to_string(), MType::Void, None);
    let b0 = f.new_block(Some("entry"));
    f.add(b0, Instr { op: Op::Ret, ty: MType::Void, ops: vec![], pos: pos(), block: None });
    let ranges = Ranges::analyze(&f);
    let bname = f.blocks[0].name.clone();
    let lf = LFunction {
        proc: crate::lir::LDirective {
            kind: crate::lir::DirectiveKind::Proc,
            label: None, args: vec!["f".to_string()], comment: None, text: ".proc f".to_string(),
        }.into(),
        endproc: None,
        blocks: vec![crate::lir::LBlock {
            items: vec![
                LItem::label(LLabel { name: bname.clone(), text: format!("{bname}:") }),
                LItem::Instr(LInstr::new("rts", None, None, true)),
            ],
        }],
    };
    let order = vec![BlockId(0)];
    let bound = of(&f, &lf, &HashMap::default(), &order, &ranges, &Code::fast(), &|_| Bound::zero());
    assert!(bound.bounded());
    assert!(bound.best > 0);
    assert_eq!(bound.best, bound.worst);
}

#[test]
fn unbounded_loop_without_count() {
    let mut f = Function::new("f".to_string(), MType::Void, None);
    let b0 = f.new_block(Some("entry"));
    f.add(b0, Instr { op: Op::Jump { target: b0 }, ty: MType::Void, ops: vec![], pos: pos(), block: None });
    let ranges = Ranges::analyze(&f);
    let bname = f.blocks[0].name.clone();
    let lf = LFunction {
        proc: crate::lir::LDirective {
            kind: crate::lir::DirectiveKind::Proc, label: None,
            args: vec!["f".to_string()], comment: None, text: ".proc f".to_string(),
        }.into(),
        endproc: None,
        blocks: vec![crate::lir::LBlock {
            items: vec![
                LItem::label(LLabel { name: bname.clone(), text: format!("{bname}:") }),
                LItem::Instr(LInstr::new("jmp", Some(bname.as_str().into()), None, true)),
            ],
        }],
    };
    let order = vec![BlockId(0)];
    let bound = of(&f, &lf, &HashMap::default(), &order, &ranges, &Code::fast(), &|_| Bound::zero());
    assert_eq!(bound.worst, UNBOUNDED);
}

#[test]
fn plus_saturates_on_unbounded() {
    let a = Bound::new(10, UNBOUNDED);
    let b = Bound::new(5, 100);
    assert_eq!(a.plus(b), Bound { best: 15, worst: UNBOUNDED });
}

#[test]
fn times_saturates_on_overflow() {
    assert_eq!(times(1000, UNBOUNDED), UNBOUNDED);
    assert_eq!(times(0, UNBOUNDED), 0);
    assert_eq!(times(UNBOUNDED, 1), UNBOUNDED);
    assert_eq!(times(2, 3), 6);
}

#[test]
fn runtime_fast_known_entries() {
    let rt = runtime_fast();
    assert_eq!(rt.get("dampf_mul16"), Some(&Bound::new(678, 678)));
    assert_eq!(rt.get("dampf_udiv32"), Some(&Bound::new(12894, 16670)));
    assert_eq!(runtime_soft(false).get("dampf_mul16_soft"), Some(&Bound::new(168, 4060)));
    assert!(is_runtime("dampf_mul32_soft") && is_runtime("dampf_mul32") && !is_runtime("_mul32"));
}
