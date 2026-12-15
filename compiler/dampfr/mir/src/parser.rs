//! MIR text → MIR tree. Direct port of `dampf.mir.MirParser`.
//!
//! Reads the output of [`crate::printer::print`] back into a [`Module`]. Pass tests use it:
//! MIR text in, run the pass, compare with the expected text. Values may be referenced before
//! the line that defines them (a phi operand from a loop's back edge); those operands are
//! resolved at the end of each function. Source positions are recovered from the trailing
//! "; file:line" comments the printer emits.
//!
//! Error reporting: on a malformed input the parser panics with `MIR line N: <message>: <line>`,
//! matching the Java side's `IllegalArgumentException`.
//!
//! The parser leaves the predecessor lists coherent: adding a terminator via `Function::add`
//! appends the right pred edges automatically.
//!
//! Known limitations relative to Java's parser:
//! - `plain_char` and other Rust-only AST details are not relevant here — MIR text has no
//!   analogue.

use crate::mir::*;
use dampfr_frontend::source::SourcePos;
use dampfr_frontend::collections::HashMap;
use std::sync::Arc;

pub fn parse(text: &str) -> Module {
    let mut p = Parser::new(text);
    p.module();
    p.module
}

struct Parser {
    lines: Vec<String>,
    line_no: usize,
    module: Module,

    // per function
    params: HashMap<String, ParamId>,
    slots: HashMap<String, SlotId>,
    blocks: HashMap<String, BlockId>,
    defined: HashMap<String, InstrId>,
    /// Pending forward references: operand (instr, operand index) names an SSA value by `name`
    /// that has not been defined yet. Replaced at the end of each function.
    fixups: Vec<Fixup>,
    /// Which function in `module.functions` we're currently filling.
    current_fn: Option<usize>,
}

struct Fixup {
    instr: InstrId,
    operand: usize,
    name: String,
}

impl Parser {
    fn new(text: &str) -> Self {
        let lines: Vec<String> = text.split('\n').map(|s| s.to_string()).collect();
        Parser {
            lines,
            line_no: 0,
            module: Module::default(),
            params: HashMap::default(),
            slots: HashMap::default(),
            blocks: HashMap::default(),
            defined: HashMap::default(),
            fixups: Vec::new(),
            current_fn: None,
        }
    }

    fn error(&self, msg: &str) -> ! {
        panic!(
            "MIR line {}: {}: {}",
            self.line_no + 1,
            msg,
            self.lines[self.line_no].trim()
        );
    }

    fn fn_mut(&mut self) -> &mut Function {
        let i = self.current_fn.expect("no current function");
        &mut self.module.functions[i]
    }

    fn module(&mut self) {
        while self.line_no < self.lines.len() {
            let line = code(&self.lines[self.line_no]).to_string();
            if line.is_empty() {
                self.line_no += 1;
                continue;
            }
            if let Some(rest) = line.strip_prefix("global ") {
                self.global(Tokens::new(rest));
                self.line_no += 1;
            } else if line.starts_with("func ") {
                self.function();
            } else {
                self.error("expected 'global' or 'func'");
            }
        }
    }

    // ------------------------------------------------------------------ globals

    fn global(&mut self, mut t: Tokens) {
        let symbol = t.symbol('@', self);
        t.expect(":", self);
        let size = t.integer(self);
        let read_only = t.accept("const");
        let mut init: Vec<Datum> = Vec::new();
        if t.accept("=") {
            t.expect("[", self);
            while !t.accept("]") {
                let offset = t.integer(self);
                t.expect(":", self);
                let ty = self.parse_type(&t.next(self));
                if ty == MType::Ptr {
                    let target = t.next(self);
                    let rest = target.strip_prefix('@').unwrap_or_else(|| {
                        self.error("expected an address");
                    });
                    let (sym, off) = split_offset(rest);
                    init.push(Datum {
                        offset,
                        size: 4,
                        value: off,
                        symbol: Some(sym.to_string()),
                    });
                } else {
                    let v = t.long(self);
                    init.push(Datum {
                        offset,
                        size: ty.size(),
                        value: ty.wrap(v),
                        symbol: None,
                    });
                }
                t.accept(",");
            }
        }
        self.module.globals.push(Global {
            symbol,
            size,
            init,
            read_only,
        });
    }

    // ------------------------------------------------------------------ functions

    fn function(&mut self) {
        let header_line = self.line_no;
        let header = code(&self.lines[header_line]).to_string();
        let mut t = Tokens::new(&header[5..]); // skip "func "
        let name = t.symbol('@', self);
        self.params.clear();
        self.slots.clear();
        self.blocks.clear();
        self.defined.clear();
        self.fixups.clear();

        t.expect("(", self);
        let mut params_meta: Vec<(String, MType)> = Vec::new();
        while !t.accept(")") {
            let ty_tok = t.next(self);
            let ty = self.parse_type(&ty_tok);
            let pname = t.next(self);
            if !pname.starts_with('%') {
                self.error("expected a parameter name");
            }
            params_meta.push((pname[1..].to_string(), ty));
            t.accept(",");
        }
        t.expect("->", self);
        let result_tok = t.next(self);
        let result = self.parse_type(&result_tok);
        t.expect("{", self);

        let f = Function::new(name.clone(), result, None);
        self.module.push_function(f);
        self.current_fn = Some(self.module.functions.len() - 1);
        for (pname, pty) in &params_meta {
            let pid = self.fn_mut().add_param(pname.clone(), *pty);
            self.params.insert(pname.clone(), pid);
        }

        // Find the end of the body.
        let start = header_line + 1;
        let mut end = start;
        while end < self.lines.len() && code(&self.lines[end]) != "}" {
            end += 1;
        }
        if end == self.lines.len() {
            self.line_no = header_line;
            self.error("function without '}'");
        }

        // First pass: create every block by label so forward jumps resolve.
        for i in start..end {
            let c = code(&self.lines[i]);
            if c.ends_with(':') && !c.contains(' ') {
                let label = c[..c.len() - 1].to_string();
                let bid = self.fn_mut().new_block(None);
                // Rename the block to match the parsed label.
                self.fn_mut().blocks[bid.0].name = label.clone();
                self.blocks.insert(label, bid);
            }
        }

        // Second pass: fill the body.
        let mut current: Option<BlockId> = None;
        self.line_no = start;
        while self.line_no < end {
            let raw = self.lines[self.line_no].clone();
            let c = code(&raw).to_string();
            if c.is_empty() {
                self.line_no += 1;
                continue;
            }
            if let Some(rest) = c.strip_prefix("slot ") {
                let mut s = Tokens::new(rest);
                let sname = s.symbol('$', self);
                s.expect(":", self);
                let size = s.integer(self);
                let sid = self.fn_mut().add_slot(sname.clone(), size);
                self.slots.insert(sname, sid);
                self.line_no += 1;
                continue;
            }
            if c.ends_with(':') && !c.contains(' ') {
                let name = &c[..c.len() - 1];
                current = Some(*self.blocks.get(name).unwrap_or_else(|| {
                    self.error(&format!("unknown block {name}"));
                }));
                self.line_no += 1;
                continue;
            }
            let Some(block) = current else {
                self.error("an instruction before the first block");
            };
            let pos = position(&raw).unwrap_or_else(|| SourcePos {
                file: Arc::new(String::new()),
                line: 0,
                col: 0,
            });
            self.instruction(block, Tokens::new(&c), pos);
            self.line_no += 1;
        }

        // Apply fixups.
        let fixups = std::mem::take(&mut self.fixups);
        for fx in fixups {
            let def = *self.defined.get(&fx.name).unwrap_or_else(|| {
                panic!(
                    "MIR function {}: %{} is used but never defined",
                    name, fx.name
                );
            });
            self.fn_mut().nodes[fx.instr.0].ops[fx.operand] = Value::Instr(def);
        }

        self.line_no = end + 1;
    }

    fn instruction(&mut self, b: BlockId, mut t: Tokens, pos: SourcePos) {
        let mut result: Option<String> = None;
        if t.peek().starts_with('%') && t.peek_at(1) == "=" {
            result = Some(t.next(self)[1..].to_string());
            t.next(self); // '='
        }
        let op = t.next(self);
        let mut pending: Vec<(usize, String)> = Vec::new();

        let instr: Instr = match op.as_str() {
            "add" | "sub" | "mul" | "udiv" | "sdiv" | "urem" | "srem"
            | "and" | "or" | "xor" | "shl" | "lshr" | "ashr" | "abds" => {
                let ty = self.parse_type(&t.next(self));
                let x_tok = t.next(self);
                let x = self.value(&x_tok, ty, &mut pending, 0);
                t.expect(",", self);
                let y_tok = t.next(self);
                let y = self.value(&y_tok, ty, &mut pending, 1);
                Instr {
                    op: Op::Bin(bin_op(&op)),
                    ty,
                    ops: vec![x, y],
                    pos,
                    block: None,
                }
            }
            "cmp" => {
                let pred_tok = t.next(self);
                let pred = pred_from(&pred_tok);
                let ty = self.parse_type(&t.next(self));
                let x_tok = t.next(self);
                let x = self.value(&x_tok, ty, &mut pending, 0);
                t.expect(",", self);
                let y_tok = t.next(self);
                let y = self.value(&y_tok, ty, &mut pending, 1);
                Instr {
                    op: Op::Cmp(pred),
                    ty: MType::I1,
                    ops: vec![x, y],
                    pos,
                    block: None,
                }
            }
            "zext" | "sext" | "trunc" | "ptrtoint" | "inttoptr" => {
                let from = self.parse_type(&t.next(self));
                let x_tok = t.next(self);
                let x = self.value(&x_tok, from, &mut pending, 0);
                t.expect("to", self);
                let to = self.parse_type(&t.next(self));
                Instr {
                    op: Op::Cast(cast_kind(&op)),
                    ty: to,
                    ops: vec![x],
                    pos,
                    block: None,
                }
            }
            "ptradd" => {
                let p_tok = t.next(self);
                let p = self.value(&p_tok, MType::Ptr, &mut pending, 0);
                t.expect(",", self);
                let ot = self.parse_type(&t.next(self));
                let o_tok = t.next(self);
                let o = self.value(&o_tok, ot, &mut pending, 1);
                Instr {
                    op: Op::PtrAdd,
                    ty: MType::Ptr,
                    ops: vec![p, o],
                    pos,
                    block: None,
                }
            }
            "load" => {
                let is_volatile = t.accept("volatile");
                let ty = self.parse_type(&t.next(self));
                let a_tok = t.next(self);
                let a = self.value(&a_tok, MType::Ptr, &mut pending, 0);
                Instr {
                    op: Op::Load { is_volatile },
                    ty,
                    ops: vec![a],
                    pos,
                    block: None,
                }
            }
            "store" => {
                let is_volatile = t.accept("volatile");
                let ty = self.parse_type(&t.next(self));
                let a_tok = t.next(self);
                let a = self.value(&a_tok, MType::Ptr, &mut pending, 0);
                t.expect(",", self);
                let v_tok = t.next(self);
                let v = self.value(&v_tok, ty, &mut pending, 1);
                Instr {
                    op: Op::Store { is_volatile },
                    ty: MType::Void,
                    ops: vec![a, v],
                    pos,
                    block: None,
                }
            }
            "copy" => {
                let size = t.integer(self);
                let to_tok = t.next(self);
                let to = self.value(&to_tok, MType::Ptr, &mut pending, 0);
                t.expect(",", self);
                let from_tok = t.next(self);
                let from = self.value(&from_tok, MType::Ptr, &mut pending, 1);
                Instr {
                    op: Op::Copy { size },
                    ty: MType::Void,
                    ops: vec![to, from],
                    pos,
                    block: None,
                }
            }
            "call" => {
                let ty = self.parse_type(&t.next(self));
                let callee = t.symbol('@', self);
                t.expect("(", self);
                let mut args: Vec<Value> = Vec::new();
                while !t.accept(")") {
                    let at = self.parse_type(&t.next(self));
                    let arg_tok = t.next(self);
                    let arg = self.value(&arg_tok, at, &mut pending, args.len());
                    args.push(arg);
                    t.accept(",");
                }
                Instr {
                    op: Op::Call { callee },
                    ty,
                    ops: args,
                    pos,
                    block: None,
                }
            }
            "phi" => {
                let ty = self.parse_type(&t.next(self));
                let mut from: Vec<BlockId> = Vec::new();
                let mut operands: Vec<Value> = Vec::new();
                let mut k = 0usize;
                while t.accept("[") {
                    let b_tok = t.next(self);
                    let bid = self.block_id(&b_tok);
                    t.expect(",", self);
                    let v_tok = t.next(self);
                    let v = self.value(&v_tok, ty, &mut pending, k);
                    from.push(bid);
                    operands.push(v);
                    t.expect("]", self);
                    t.accept(",");
                    k += 1;
                }
                Instr {
                    op: Op::Phi { from },
                    ty,
                    ops: operands,
                    pos,
                    block: None,
                }
            }
            "jump" => {
                let b_tok = t.next(self);
                let bid = self.block_id(&b_tok);
                Instr {
                    op: Op::Jump { target: bid },
                    ty: MType::Void,
                    ops: vec![],
                    pos,
                    block: None,
                }
            }
            "unreachable" => Instr {
                op: Op::Unreachable,
                ty: MType::Void,
                ops: vec![],
                pos,
                block: None,
            },
            "br" => {
                let c_tok = t.next(self);
                let c = self.value(&c_tok, MType::I1, &mut pending, 0);
                t.expect(",", self);
                let yes_tok = t.next(self);
                let yes = self.block_id(&yes_tok);
                t.expect(",", self);
                let no_tok = t.next(self);
                let no = self.block_id(&no_tok);
                Instr {
                    op: Op::Branch {
                        if_true: yes,
                        if_false: no,
                        hint: BranchHint::None,
                    },
                    ty: MType::Void,
                    ops: vec![c],
                    pos,
                    block: None,
                }
            }
            "ret" => {
                if !t.has_next() {
                    Instr {
                        op: Op::Ret,
                        ty: MType::Void,
                        ops: vec![],
                        pos,
                        block: None,
                    }
                } else {
                    let ty = self.parse_type(&t.next(self));
                    let v_tok = t.next(self);
                    let v = self.value(&v_tok, ty, &mut pending, 0);
                    Instr {
                        op: Op::Ret,
                        ty: MType::Void,
                        ops: vec![v],
                        pos,
                        block: None,
                    }
                }
            }
            "switch" => {
                let ty = self.parse_type(&t.next(self));
                let v_tok = t.next(self);
                let v = self.value(&v_tok, ty, &mut pending, 0);
                t.expect(",", self);
                let other_tok = t.next(self);
                let otherwise = self.block_id(&other_tok);
                t.expect("[", self);
                let mut cases: Vec<i64> = Vec::new();
                let mut targets: Vec<BlockId> = Vec::new();
                while !t.accept("]") {
                    cases.push(t.long(self));
                    t.expect(":", self);
                    let tgt_tok = t.next(self);
                    targets.push(self.block_id(&tgt_tok));
                    t.accept(",");
                }
                Instr {
                    op: Op::Switch {
                        cases,
                        targets,
                        otherwise,
                    },
                    ty: MType::Void,
                    ops: vec![v],
                    pos,
                    block: None,
                }
            }
            other => self.error(&format!("unknown instruction '{other}'")),
        };

        if t.has_next() {
            self.error(&format!("unexpected '{}'", t.peek()));
        }

        let has_result = instr.ty != MType::Void;
        let iid = self.fn_mut().add(b, instr);
        for (operand, name) in pending {
            self.fixups.push(Fixup {
                instr: iid,
                operand,
                name,
            });
        }
        match (result, has_result) {
            (Some(name), true) => {
                if self.defined.insert(name.clone(), iid).is_some() {
                    self.error(&format!("%{name} is defined twice"));
                }
            }
            (Some(_), false) => self.error("this instruction has no result"),
            (None, true) => self.error("the result is not named"),
            (None, false) => {}
        }
    }

    fn value(
        &mut self,
        token: &str,
        ty: MType,
        pending: &mut Vec<(usize, String)>,
        operand: usize,
    ) -> Value {
        if let Some(rest) = token.strip_prefix('%') {
            if let Some(pid) = self.params.get(rest).copied() {
                return Value::Param(pid);
            }
            if let Some(iid) = self.defined.get(rest).copied() {
                return Value::Instr(iid);
            }
            pending.push((operand, rest.to_string()));
            return Value::Undef(ty);
        }
        if let Some(rest) = token.strip_prefix('@') {
            return Value::GlobalAddr(rest.to_string());
        }
        if let Some(rest) = token.strip_prefix('$') {
            let sid = *self.slots.get(rest).unwrap_or_else(|| {
                self.error(&format!("unknown slot ${rest}"));
            });
            return Value::SlotAddr(sid);
        }
        match token {
            "true" => Value::constant(MType::I1, 1),
            "false" => Value::constant(MType::I1, 0),
            "undef" => Value::Undef(ty),
            other => match other.parse::<i64>() {
                Ok(n) => Value::constant(ty, n),
                Err(_) => self.error(&format!("not a value: '{other}'")),
            },
        }
    }

    fn block_id(&self, name: &str) -> BlockId {
        *self.blocks.get(name).unwrap_or_else(|| {
            panic!(
                "MIR line {}: unknown block {}: {}",
                self.line_no + 1,
                name,
                self.lines[self.line_no].trim()
            );
        })
    }

    fn parse_type(&self, token: &str) -> MType {
        match token {
            "void" => MType::Void,
            "i1" => MType::I1,
            "i8" => MType::I8,
            "i16" => MType::I16,
            "i32" => MType::I32,
            "ptr" => MType::Ptr,
            _ => self.error(&format!("not a type: '{token}'")),
        }
    }
}

fn code(line: &str) -> &str {
    match line.find(';') {
        Some(i) => line[..i].trim(),
        None => line.trim(),
    }
}

fn position(line: &str) -> Option<SourcePos> {
    let c = line.find(';')?;
    let comment = line[c + 1..].trim();
    let colon = comment.rfind(':')?;
    let line_no: u32 = comment[colon + 1..].parse().ok()?;
    Some(SourcePos {
        file: Arc::new(comment[..colon].to_string()),
        line: line_no,
        col: 1,
    })
}

/// "sym+4" / "sym-2" / "sym" → (sym, offset).
fn split_offset(s: &str) -> (&str, i64) {
    let bytes = s.as_bytes();
    let mut i = 1;
    while i < bytes.len() {
        let c = bytes[i] as char;
        if (c == '+' || c == '-') && i + 1 < bytes.len() && (bytes[i + 1] as char).is_ascii_digit() {
            let signed = if c == '+' { &s[i + 1..] } else { &s[i..] };
            return (&s[..i], signed.parse::<i64>().unwrap_or(0));
        }
        i += 1;
    }
    (s, 0)
}

fn bin_op(op: &str) -> BinOp {
    match op {
        "add" => BinOp::Add,
        "sub" => BinOp::Sub,
        "mul" => BinOp::Mul,
        "udiv" => BinOp::Udiv,
        "sdiv" => BinOp::Sdiv,
        "urem" => BinOp::Urem,
        "srem" => BinOp::Srem,
        "and" => BinOp::And,
        "or" => BinOp::Or,
        "xor" => BinOp::Xor,
        "shl" => BinOp::Shl,
        "lshr" => BinOp::Lshr,
        "ashr" => BinOp::Ashr,
        "abds" => BinOp::Abds,
        _ => unreachable!("unknown bin op token: {op}"),
    }
}

fn pred_from(s: &str) -> Pred {
    match s {
        "eq" => Pred::Eq,
        "ne" => Pred::Ne,
        "ult" => Pred::Ult,
        "ule" => Pred::Ule,
        "ugt" => Pred::Ugt,
        "uge" => Pred::Uge,
        "slt" => Pred::Slt,
        "sle" => Pred::Sle,
        "sgt" => Pred::Sgt,
        "sge" => Pred::Sge,
        _ => panic!("unknown predicate: {s}"),
    }
}

fn cast_kind(s: &str) -> CastKind {
    match s {
        "zext" => CastKind::Zext,
        "sext" => CastKind::Sext,
        "trunc" => CastKind::Trunc,
        "ptrtoint" => CastKind::PtrToInt,
        "inttoptr" => CastKind::IntToPtr,
        _ => unreachable!("unknown cast op: {s}"),
    }
}

/// Simple whitespace/punctuation tokenizer, matching `MirParser.Tokens`.
struct Tokens {
    list: Vec<String>,
    pos: usize,
}

impl Tokens {
    fn new(text: &str) -> Self {
        let mut list: Vec<String> = Vec::new();
        let mut word = String::new();
        let bytes: Vec<char> = text.chars().collect();
        let mut i = 0;
        while i < bytes.len() {
            let c = bytes[i];
            if c == '-' && i + 1 < bytes.len() && bytes[i + 1] == '>' {
                if !word.is_empty() {
                    list.push(std::mem::take(&mut word));
                }
                list.push("->".to_string());
                i += 2;
                continue;
            }
            if matches!(c, ',' | '[' | ']' | '(' | ')' | ':' | '=') {
                if !word.is_empty() {
                    list.push(std::mem::take(&mut word));
                }
                list.push(c.to_string());
            } else if c.is_whitespace() {
                if !word.is_empty() {
                    list.push(std::mem::take(&mut word));
                }
            } else {
                word.push(c);
            }
            i += 1;
        }
        if !word.is_empty() {
            list.push(word);
        }
        Tokens { list, pos: 0 }
    }

    fn has_next(&self) -> bool {
        self.pos < self.list.len()
    }

    fn peek(&self) -> &str {
        self.list.get(self.pos).map(String::as_str).unwrap_or("")
    }

    fn peek_at(&self, k: usize) -> &str {
        self.list
            .get(self.pos + k)
            .map(String::as_str)
            .unwrap_or("")
    }

    fn next(&mut self, p: &Parser) -> String {
        if self.pos >= self.list.len() {
            p.error("the line ends too early");
        }
        let v = self.list[self.pos].clone();
        self.pos += 1;
        v
    }

    fn accept(&mut self, s: &str) -> bool {
        if self.peek() == s {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn expect(&mut self, s: &str, p: &Parser) {
        if !self.accept(s) {
            p.error(&format!("expected '{}', found '{}'", s, self.peek()));
        }
    }

    fn integer(&mut self, p: &Parser) -> i32 {
        let s = self.next(p);
        s.parse::<i32>().unwrap_or_else(|_| {
            p.error(&format!("expected a number, found '{s}'"));
        })
    }

    fn long(&mut self, p: &Parser) -> i64 {
        let s = self.next(p);
        s.parse::<i64>().unwrap_or_else(|_| {
            p.error(&format!("expected a number, found '{s}'"));
        })
    }

    fn symbol(&mut self, sigil: char, p: &Parser) -> String {
        let s = self.next(p);
        if s.is_empty() || s.chars().next().unwrap() != sigil {
            p.error(&format!("expected a name starting with '{sigil}'"));
        }
        s[1..].to_string()
    }
}
