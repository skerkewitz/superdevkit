//! Rust port of `dampf.lir.LParser`: reads LIR text into an [`LUnit`].
//!
//! Slice-3a: the parser strips and discards the trailing cycle column (the printer recomputes
//! it from the opcode via `target::cycles65816` + `target::master_cycles`, matching Java's
//! `LPrinter` byte-for-byte). The accumulator's width of an instruction follows `REP`/`SEP #$20`
//! along the edges of its function's blocks, as the code runs; in the order of the text where no
//! way reaches a block.

use crate::lir::passes::widths;
use crate::lir::{
    Builder, Cycles, DirectiveKind, LDirective, LFunction, LInstr, LItem, LLabel, LSourceLine, LUnit,
};

/// Parse a whole LIR file. `text` is the raw text of the file.
///
/// Errors carry a `"line N: <reason>"` message, matching Java's error style.
pub fn parse(text: &str) -> Result<LUnit, String> {
    let mut b = Builder::new();
    if text.is_empty() {
        return b.finish();
    }
    let mut m16 = true;
    let body = text.strip_suffix('\n').unwrap_or(text);
    for (idx, raw) in body.split('\n').enumerate() {
        let item = line(raw, m16).map_err(|e| format!("line {}: {}", idx + 1, e))?;
        if let LItem::Instr(ins) = &item {
            if ins.operand.as_deref() == Some("#$20") {
                if ins.mnemonic == "rep" {
                    m16 = true;
                } else if ins.mnemonic == "sep" {
                    m16 = false;
                }
            }
        }
        b.add(item).map_err(|e| format!("line {}: {}", idx + 1, e))?;
    }
    let mut unit = b.finish()?;
    for item in &mut unit.items {
        if let LItem::Function(f) = item {
            follow_edges(f);
        }
    }
    Ok(unit)
}

/// The accumulator's width of each instruction along the edges, from the function's start with 16
/// bits, where the order of the text says otherwise: a block that a branch enters with another width
/// than the code above it in the text ends with. Blocks no way reaches, and functions whose ways in
/// disagree, keep the order of the text.
fn follow_edges(f: &mut LFunction) {
    if f.blocks.is_empty() {
        return;
    }
    let Some(entry) = widths::entry_widths(f) else { return };
    for (block, start) in entry {
        let mut m16 = start == 16;
        for item in &mut f.blocks[block].items {
            let LItem::Instr(i) = item else { continue };
            i.m16 = m16;
            if widths::is_width(i) {
                m16 = i.mnemonic == "rep";
            }
        }
    }
}

/// Parse one line, with the accumulator width that holds at it (`m16 = true`: 16-bit A).
pub fn line(text: &str, m16: bool) -> Result<LItem, String> {
    if text.is_empty() {
        return Ok(LItem::Directive(LDirective::blank_line()));
    }
    let first_char = text.chars().next().unwrap();
    // A line starting with ';' is a top-level comment (or a C source line header).
    if first_char == ';' {
        if let Some(sl) = parse_source_line(text) {
            return Ok(LItem::SourceLine(sl));
        }
        return Ok(LItem::Directive(LDirective {
            kind: DirectiveKind::Comment,
            label: None,
            args: Vec::new(),
            comment: Some(text[1..].trim().to_string()),
            text: text.to_string(),
        }));
    }
    let body = text.trim();
    // An indented ';' comment (after whitespace) is a note.
    if body.starts_with(';') {
        return Ok(LItem::Directive(LDirective {
            kind: DirectiveKind::Note,
            label: None,
            args: Vec::new(),
            comment: Some(body[1..].trim().to_string()),
            text: text.to_string(),
        }));
    }
    if first_char.is_ascii_whitespace() {
        return if body.starts_with('.') {
            Ok(LItem::Directive(parse_directive(None, body, text)?))
        } else {
            Ok(LItem::Instr(parse_instr(body, m16)?))
        };
    }
    if let Some((name, value)) = parse_equate(text) {
        let (val, comment) = split_comment(&value);
        return Ok(LItem::Directive(LDirective {
            kind: DirectiveKind::Equate,
            label: Some(name),
            args: vec![val.trim().to_string()],
            comment,
            text: text.to_string(),
        }));
    }
    if let Some((label, rest_raw)) = parse_label(text) {
        let rest = rest_raw.trim();
        if rest.is_empty() || rest.starts_with(';') {
            return Ok(LItem::Label(LLabel {
                name: label,
                text: text.to_string(),
            }));
        }
        if rest.starts_with('.') {
            return Ok(LItem::Directive(parse_directive(Some(label), rest, text)?));
        }
        return Err(format!("code after a label on the same line: {text}"));
    }
    if text.starts_with('.') {
        return Ok(LItem::Directive(parse_directive(None, body, text)?));
    }
    Err(format!("not understood: {text}"))
}

fn parse_equate(text: &str) -> Option<(String, String)> {
    // ^(ident)\s*=\s*(.*)$ — identifier before an '=' sign.
    let bytes = text.as_bytes();
    if bytes.is_empty() || !is_ident_start(bytes[0]) {
        return None;
    }
    let mut i = 1;
    while i < bytes.len() && is_ident_cont(bytes[i]) {
        i += 1;
    }
    let name_end = i;
    while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
        i += 1;
    }
    if i >= bytes.len() || bytes[i] != b'=' {
        return None;
    }
    i += 1;
    while i < bytes.len() && (bytes[i] == b' ' || bytes[i] == b'\t') {
        i += 1;
    }
    Some((text[..name_end].to_string(), text[i..].to_string()))
}

/// Matches `^(ident)?:(.*)$`: a label optionally followed by text.
fn parse_label(text: &str) -> Option<(String, String)> {
    let bytes = text.as_bytes();
    if bytes.is_empty() {
        return None;
    }
    let mut end = 0;
    if is_ident_start(bytes[0]) {
        end = 1;
        while end < bytes.len() && is_ident_cont(bytes[end]) {
            end += 1;
        }
    }
    if end >= bytes.len() || bytes[end] != b':' {
        return None;
    }
    Some((text[..end].to_string(), text[end + 1..].to_string()))
}

fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_' || b == b'@'
}

fn is_ident_cont(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'@'
}

fn parse_directive(label: Option<String>, body: &str, text: &str) -> Result<LDirective, String> {
    // body starts with '.'; split off any end-of-line comment first.
    let (code, comment) = split_comment(body);
    let d = code.trim();
    let mut sp = 0usize;
    for (i, c) in d.char_indices() {
        if c.is_ascii_whitespace() {
            sp = i;
            break;
        }
        sp = i + c.len_utf8();
    }
    // sp now points one past the end of the directive name (or to the first whitespace).
    let (name, rest) = if sp < d.len() {
        (&d[1..sp], &d[sp..])
    } else {
        (&d[1..], "")
    };
    let kind = DirectiveKind::from_ca65_name(name)
        .ok_or_else(|| format!("unknown directive .{name}"))?;
    Ok(LDirective {
        kind,
        label,
        args: split_args(rest.trim()),
        comment,
        text: text.to_string(),
    })
}

fn parse_instr(body: &str, m16: bool) -> Result<LInstr, String> {
    let (code_text, comment_and_cycles) = split_comment(body);
    let code = code_text.trim();
    let comment = match comment_and_cycles {
        Some(rest) => {
            // Mirror Java's ` ` + rest trick: anchor on a leading space, strip trailing cycle
            // token (`\d+(?:-\d+)?(?:/\d+)?|?`); what's left of the comment is the real
            // comment (empty → None). The cycle text itself is discarded: the printer
            // recomputes it from the opcode via `target::master_cycles`.
            let with_space = format!(" {rest}");
            let (comment_part, _) = extract_cycles(&with_space);
            let c = comment_part.trim().to_string();
            if c.is_empty() { None } else { Some(c) }
        }
        None => None,
    };
    let (mnemonic, operand) = match code.find(' ') {
        None => (code.to_string(), None),
        Some(i) => (code[..i].to_string(), Some(code[i..].trim().to_string())),
    };
    if !mnemonic.chars().all(|c| c.is_ascii_alphabetic()) {
        return Err(format!("not an instruction: {body}"));
    }
    Ok(LInstr {
        mnemonic,
        operand,
        comment,
        m16,
        // Java LInstr defaults x16 to true via the 4-arg constructor (dampf's code runs with
        // 16-bit index registers). The LParser never flips it either.
        x16: true,
        relaxable: false,
        owner: None,
        from_copy: false,
    })
}

/// Split off the trailing cycle column from a comment-and-cycles blob. Returns `(comment, cycles)`.
///
/// Java regex: `^(.*?)\s+(\d+(?:-\d+)?(?:/\d+)?|\?)$` — a minimal-match comment followed by at
/// least one whitespace and the cycle token at the end of the line.
fn extract_cycles(s: &str) -> (&str, Option<String>) {
    let trimmed_end = s.trim_end();
    // Walk backwards over the trailing cycle token.
    let bytes = trimmed_end.as_bytes();
    if bytes.is_empty() {
        return (trimmed_end, None);
    }
    // Case '?': a single '?' at the end.
    if bytes[bytes.len() - 1] == b'?' {
        // The preceding char must be whitespace (otherwise it's part of a longer token).
        if bytes.len() >= 2 && bytes[bytes.len() - 2].is_ascii_whitespace() {
            return (bytes_prefix(trimmed_end, bytes.len() - 1).trim_end(), Some("?".into()));
        }
        return (s, None);
    }
    // Otherwise the token is digits optionally with '-' and digits, optionally with '/' and digits.
    let mut i = bytes.len();
    while i > 0 && bytes[i - 1].is_ascii_digit() {
        i -= 1;
    }
    if i == bytes.len() {
        return (s, None);
    }
    // Optional "/digits" earlier
    if i > 0 && bytes[i - 1] == b'/' {
        i -= 1;
        let mut j = i;
        while j > 0 && bytes[j - 1].is_ascii_digit() {
            j -= 1;
        }
        if j == i {
            // stray '/' — not a valid token
            return (s, None);
        }
        i = j;
    }
    // Optional "-digits" earlier
    if i > 0 && bytes[i - 1] == b'-' {
        i -= 1;
        let mut j = i;
        while j > 0 && bytes[j - 1].is_ascii_digit() {
            j -= 1;
        }
        if j == i {
            return (s, None);
        }
        i = j;
    }
    // Need a whitespace separator before the token.
    if i == 0 || !bytes[i - 1].is_ascii_whitespace() {
        return (s, None);
    }
    let cycles = &trimmed_end[i..];
    let comment = bytes_prefix(trimmed_end, i).trim_end();
    (comment, Some(cycles.to_string()))
}

fn bytes_prefix(s: &str, n: usize) -> &str {
    &s[..n]
}

fn split_comment(s: &str) -> (String, Option<String>) {
    // Text before the first ';' outside of quotes, and the comment after it (`None` if no ';').
    let bytes = s.as_bytes();
    let mut quoted = false;
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'"' {
            quoted = !quoted;
        } else if b == b';' && !quoted {
            let before = s[..i].to_string();
            let after = s[i + 1..].trim().to_string();
            let after_opt = if after.is_empty() { None } else { Some(after) };
            return (before, after_opt);
        }
    }
    (s.to_string(), None)
}

/// Split arguments at top-level commas, outside of quotes and matched brackets.
fn split_args(s: &str) -> Vec<String> {
    if s.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let bytes = s.as_bytes();
    let mut depth = 0i32;
    let mut quoted = false;
    let mut start = 0usize;
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'"' {
            quoted = !quoted;
        } else if !quoted && (b == b'(' || b == b'[') {
            depth += 1;
        } else if !quoted && (b == b')' || b == b']') {
            depth -= 1;
        } else if !quoted && depth == 0 && b == b',' {
            out.push(s[start..i].trim().to_string());
            start = i + 1;
        }
    }
    out.push(s[start..].trim().to_string());
    out
}

fn parse_source_line(text: &str) -> Option<LSourceLine> {
    // Java regex: `^(; [^\s:]+:\d+(?:   .*?)?)(?:\s+\[ (\d+)(?:-(\d+))? mc( \+ calls)? \])?$`
    //
    // - Starts with `"; "`
    // - A file name (no whitespace, no ':'), `:`, a line number (digits)
    // - Optionally `"   "` (three spaces) followed by the source text
    // - Optionally a trailing `[ best-worst mc + calls ]` bracket
    if !text.starts_with("; ") {
        return None;
    }
    // Parse the "; file:line" part.
    let after_marker = &text[2..];
    let colon = after_marker.find(':')?;
    let file = &after_marker[..colon];
    if file.is_empty() || file.chars().any(|c| c.is_whitespace()) {
        return None;
    }
    let rest = &after_marker[colon + 1..];
    let digits_end = rest.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits_end == 0 {
        return None;
    }
    // After the line number: either EOL, a `   ` (three spaces) + source text, or an ` [` cycle
    // bracket preceded by whitespace.
    let line_number_end = 2 + colon + 1 + digits_end;
    let after_num = &text[line_number_end..];
    // Try to detect a trailing `[ ... ]` cycle bracket; everything before it is the header text.
    let (header_text, bracket) = match find_cycle_bracket(after_num) {
        Some((head_in_tail, bracket_body)) => {
            let head_len = head_in_tail.len();
            (&text[..line_number_end + head_len], Some(bracket_body))
        }
        None => (text, None),
    };
    // The "header" portion of a source line (without cycles) must be either empty after the
    // line number, or must start with "   " (three spaces).
    let tail_after_num = &header_text[line_number_end..];
    if !tail_after_num.is_empty() && !tail_after_num.starts_with("   ") {
        return None;
    }
    let cycles = bracket.and_then(|body| parse_cycle_bracket(body).ok());
    Some(LSourceLine {
        text: header_text.to_string(),
        cycles,
    })
}

/// Look for a trailing `\s+\[ ... ]` bracket in `s`. Returns `(header_before, bracket_body)`.
/// `bracket_body` is the text between `[` and `]` (exclusive, trimmed of the leading `' '` and
/// trailing `' '` the Java format requires).
fn find_cycle_bracket(s: &str) -> Option<(&str, &str)> {
    let trimmed_end = s.trim_end();
    if !trimmed_end.ends_with(" ]") {
        return None;
    }
    let close = trimmed_end.len() - 2; // index of the space before ']'
    let open = trimmed_end[..close].rfind("[ ")?;
    // Must be preceded by at least one whitespace char.
    if open == 0 || !trimmed_end.as_bytes()[open - 1].is_ascii_whitespace() {
        return None;
    }
    // The body is between "[ " and " ]".
    let body = &trimmed_end[open + 2..close];
    let header = &trimmed_end[..open];
    let header_trimmed = header.trim_end_matches(|c: char| c.is_ascii_whitespace());
    Some((header_trimmed, body))
}

/// Parse the body of `[ best(-worst)? mc( + calls)? ]`.
fn parse_cycle_bracket(body: &str) -> Result<Cycles, &'static str> {
    // Strip optional " + calls" suffix.
    let (main, calls) = match body.strip_suffix(" + calls") {
        Some(m) => (m, true),
        None => (body, false),
    };
    // Expect " mc" suffix.
    let numbers = main.strip_suffix(" mc").ok_or("missing 'mc' in cycle bracket")?;
    let (best, worst) = match numbers.find('-') {
        None => {
            let n = numbers.parse::<u32>().map_err(|_| "bad number")?;
            (n, n)
        }
        Some(dash) => {
            let b = numbers[..dash].parse::<u32>().map_err(|_| "bad best")?;
            let w = numbers[dash + 1..].parse::<u32>().map_err(|_| "bad worst")?;
            (b, w)
        }
    };
    Ok(Cycles { best, worst, calls })
}

#[cfg(test)]
mod tests {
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
}
