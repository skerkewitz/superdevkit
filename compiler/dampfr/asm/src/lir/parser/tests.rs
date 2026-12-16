use super::*;

#[test]
fn empty_text_parses_to_empty_unit() {
    let u = parse("").unwrap();
    assert!(u.items.is_empty());
}

/// `b` runs in 8 bits although the code above it in the text ends in 16.
#[test]
fn the_width_follows_the_branches() {
    let text = ".proc f\n        sep     #$20\n        beq     b\n        rep     #$20\n        rtl\n\
            b:\n        lda     z:_x\n        rep     #$20\n        lda     z:_x\n        rtl\n.endproc\n";
    let widths = |text: &str| {
        let unit = parse(text).unwrap();
        let LItem::Function(f) = &unit.items[0] else { panic!("no function") };
        f.instrs().iter().filter(|i| i.mnemonic == "lda").map(|i| i.m16).collect::<Vec<_>>()
    };
    assert_eq!(widths(text), [false, true]);
    // where the ways in disagree, and where none leads, the order of the text decides
    assert_eq!(widths(&text.replace("        rtl\nb:", "b:")), [true, true]);
    assert_eq!(widths(&text.replace("        beq     b\n", "")), [true, true]);
}

#[test]
fn blank_line_is_a_blank_directive() {
    let item = line("", true).unwrap();
    match item {
        LItem::Directive(d) => assert_eq!(d.kind, DirectiveKind::Blank),
        other => panic!("expected blank, got {other:?}"),
    }
}

#[test]
fn instruction_with_cycles_drops_the_cycle_column() {
    let item = line("        rts                             ;                                                                            22", true).unwrap();
    match item {
        LItem::Instr(ins) => {
            assert_eq!(ins.mnemonic, "rts");
            assert_eq!(ins.operand, None);
            assert_eq!(ins.comment, None);
            assert!(ins.m16);
            assert!(ins.x16);
        }
        other => panic!("expected instr, got {other:?}"),
    }
}

#[test]
fn instruction_with_operand_and_comment_preserves_comment() {
    let input = "        lda             z:dampf_frame+2     ; u8 x                                                                        16";
    let item = line(input, true).unwrap();
    match item {
        LItem::Instr(ins) => {
            assert_eq!(ins.mnemonic, "lda");
            assert_eq!(ins.operand.as_deref(), Some("z:dampf_frame+2"));
            assert_eq!(ins.comment.as_deref(), Some("u8 x"));
        }
        other => panic!("expected instr, got {other:?}"),
    }
}

#[test]
fn conditional_branch_strips_slash_cycles() {
    let input = "        bne             loop                ;                                                                           6/8";
    let item = line(input, true).unwrap();
    match item {
        LItem::Instr(ins) => {
            assert_eq!(ins.mnemonic, "bne");
            assert_eq!(ins.operand.as_deref(), Some("loop"));
            assert_eq!(ins.comment, None);
        }
        other => panic!("expected instr, got {other:?}"),
    }
}

#[test]
fn unknown_instruction_cycles_still_strips_question() {
    let input = "        xyz                                 ;                                                                             ?";
    let item = line(input, true).unwrap();
    match item {
        LItem::Instr(ins) => {
            assert_eq!(ins.mnemonic, "xyz");
            assert_eq!(ins.comment, None);
        }
        other => panic!("expected instr, got {other:?}"),
    }
}

#[test]
fn top_level_comment_is_a_comment_directive() {
    let item = line("; hello world", true).unwrap();
    match item {
        LItem::Directive(d) => {
            assert_eq!(d.kind, DirectiveKind::Comment);
            assert_eq!(d.comment.as_deref(), Some("hello world"));
        }
        other => panic!("expected directive, got {other:?}"),
    }
}

#[test]
fn label_line_round_trips() {
    let item = line("loop:", true).unwrap();
    match item {
        LItem::Label(l) => {
            assert_eq!(l.name, "loop");
            assert_eq!(l.text, "loop:");
        }
        other => panic!("expected label, got {other:?}"),
    }
}

#[test]
fn unnamed_label_parses() {
    let item = line(":", true).unwrap();
    match item {
        LItem::Label(l) => assert!(l.unnamed()),
        other => panic!("expected label, got {other:?}"),
    }
}

#[test]
fn equate_parses() {
    let item = line("DONE_PORT = $21FB", true).unwrap();
    match item {
        LItem::Directive(d) => {
            assert_eq!(d.kind, DirectiveKind::Equate);
            assert_eq!(d.label.as_deref(), Some("DONE_PORT"));
            assert_eq!(d.args, vec!["$21FB".to_string()]);
        }
        other => panic!("expected directive, got {other:?}"),
    }
}

#[test]
fn directive_parses() {
    let item = line("        .segment \"STARTUP\"", true).unwrap();
    match item {
        LItem::Directive(d) => {
            assert_eq!(d.kind, DirectiveKind::Segment);
            assert_eq!(d.args, vec!["\"STARTUP\"".to_string()]);
        }
        other => panic!("expected directive, got {other:?}"),
    }
}

#[test]
fn source_line_without_cycles() {
    let item = line("; foo.c:12   int x = 1;", true).unwrap();
    match item {
        LItem::SourceLine(s) => {
            assert_eq!(s.text, "; foo.c:12   int x = 1;");
            assert!(s.cycles.is_none());
        }
        other => panic!("expected source line, got {other:?}"),
    }
}

#[test]
fn source_line_with_cycles_bracket() {
    let header = "; foo.c:12   int x = 1;";
    let line_text = format!("{header}                                                      [ 48-54 mc + calls ]");
    let item = line(&line_text, true).unwrap();
    match item {
        LItem::SourceLine(s) => {
            let c = s.cycles.expect("cycles present");
            assert_eq!(c.best, 48);
            assert_eq!(c.worst, 54);
            assert!(c.calls);
        }
        other => panic!("expected source line, got {other:?}"),
    }
}

#[test]
fn proc_and_endproc_open_and_close_a_function() {
    let text = "        .p816\n        .proc test\n        rts                                 ;                                                                            22\n        .endproc\n";
    let unit = parse(text).unwrap();
    let funcs: Vec<_> = unit.functions().collect();
    assert_eq!(funcs.len(), 1);
    assert_eq!(funcs[0].name(), "test");
    assert!(funcs[0].endproc.is_some());
}
