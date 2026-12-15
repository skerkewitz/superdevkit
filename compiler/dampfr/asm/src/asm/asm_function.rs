//! Reads a function written by hand in 65816 assembly (DAMPF_ASM, docs/hints.md) and checks it
//! against dampf's calling convention: what dampf needs to call it like a compiled leaf function.
//! Port of `dampf.asm.AsmFunction`.
//!
//! The file is assembled with dampf's own assembler (the part of ca65's syntax it reads); the
//! analysis then follows the machine code from the function's label: its control flow from the
//! branches and jumps the assembler resolved, the accumulator and index widths through `SEP`,
//! `REP`, `PHP` and `PLP`, and what is on the stack. It rejects
//! * calls (`JSR`, `JSL`), jumps out of the function's segment, indirect jumps, and any return but
//!   `RTL`;
//! * an `RTL` with another CPU state than at the entry: A, X and Y 16 bit, DBR and D as they were
//!   (DBR $7E, D 0), the interrupt flag as it was, decimal mode off, nothing left on the stack;
//! * a place of the frames other than its own: its parameters (`_<f>__<p>`) and its locals
//!   (`_<f>__locals+n`), each within its bytes; the runtime's scratch registers (`dampf_regs`,
//!   `dampf_ptr`), globals and I/O registers are allowed;
//! * a backward branch or jump without a bound, written as a comment on its line:
//!   `; dampf: at most N` (the loop that starts at its target runs at most N rounds each time it is
//!   entered);
//! * an immediate assembled for another width than the register has there.
//!
//! From the same walk it computes the best and the worst case in master cycles with the cost model
//! of the C code (ADR-6FVMDV79) and the bytes of locals the code uses.

use crate::asm::assembler;
use crate::asm::expr::Expr;
use crate::asm::obj::{AsmLine, ObjectFile};
use crate::snes;
use crate::target::cycles65816;
use crate::target::master_cycles::{self, Range};
use dampfr_frontend::source::SourcePos;
use dampfr_frontend::collections::{HashMap, HashSet};
use std::collections::{BTreeMap, VecDeque};
use std::fmt;
use std::sync::Arc;

/// The suffix of the symbol of an assembly function's own locals: `_<f>__locals`.
pub const LOCALS: &str = "__locals";

/// The bytes of a parameter's place in the convention: 2 for 8 and 16 bits (an 8-bit value in the
/// low byte), 4 for 32 bits and pointers (address, bank, 0).
pub fn param_bytes(size: i32) -> i32 {
    if size <= 2 { 2 } else { 4 }
}

/// A parameter: the symbol of its place and how many bytes the place has.
#[derive(Clone, Debug)]
pub struct Param {
    pub symbol: String,
    pub bytes: i32,
}

/// What dampf knows of the function: its label, its parameters in order, and the symbols of places
/// in other functions' frames (which the code must not touch).
#[derive(Clone, Debug)]
pub struct Spec {
    pub name: String,
    pub label: String,
    pub params: Vec<Param>,
    pub other_frames: HashSet<String>,
}

/// What the analysis found: the bytes of locals the code uses, the best and worst case in master
/// cycles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Analysis {
    pub locals_bytes: i32,
    pub best: i64,
    pub worst: i64,
}

/// An error in the program's source, the C or the assembly (Java: `CompileError`).
#[derive(Clone, Debug)]
pub struct SourceError {
    pub pos: SourcePos,
    pub message: String,
}

impl fmt::Display for SourceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: error: {}", self.pos, self.message)
    }
}

type Checked<T> = Result<T, SourceError>;

/// Assembles `text` (the file `file`, for messages) and analyses the function `spec` in it, with
/// the code in FastROM or SlowROM.
pub fn analyse(file: &str, text: &str, spec: &Spec, fast_rom: bool) -> Checked<Analysis> {
    let at = |line: usize, message: String| error(file, line, message);
    let obj = assemble(file, text)?;
    let label = &spec.label;
    let Some((section, start)) = obj.symbol(label).and_then(|s| Some((s.section.clone()?, s.offset))) else {
        return Err(at(1, format!("the file does not define the label {label} of '{}' (DAMPF_ASM: the function's code \
            starts at its label)", spec.name)));
    };
    let entry_line = obj.def_line.get(label).copied().unwrap_or(1);
    if !obj.exports.contains(label) {
        return Err(at(entry_line, format!("the file does not export {label} (.export {label})")));
    }
    if !section.starts_with("C_") {
        return Err(at(entry_line, format!("{label} is in the segment {section}; code goes into a segment of its own \
            named C_..., by convention .segment \"C{label}\"")));
    }
    let contents = obj.section(&section).expect("a label's segment exists");
    let mut walk = Walk {
        file,
        source: text.split('\n').collect(),
        spec,
        fast_rom,
        bytes: &contents.bytes,
        line_at: obj.asm_lines.iter().filter(|l| l.section == section).map(|l| (l.offset as i64, l)).collect(),
        value_at: contents.fixups.iter().map(|f| (f.offset as i64, &f.expr)).collect(),
        section: &section,
        obj: &obj,
        locals_end: 0,
        edges: BTreeMap::new(),
    };
    walk.run(start as i64)?;
    let bound = walk.timing(start as i64)?;
    Ok(Analysis { locals_bytes: walk.locals_end as i32, best: bound.best, worst: bound.worst })
}

/// The file assembled on its own; what the assembler does not read is an error at its line.
pub fn assemble(file: &str, text: &str) -> Checked<ObjectFile> {
    assembler::assemble(file, text, &[]).map_err(|e| {
        let at_line = e.strip_prefix(&format!("{file}:")).and_then(|rest| rest.split_once(": "))
            .and_then(|(line, why)| Some((line.parse::<usize>().ok()?, why)));
        let (line, why) = at_line.unwrap_or((1, &e));
        error(file, line, format!("{why} (dampf's assembler reads the part of ca65 that dampf writes: instructions, \
            labels, .proc, .segment, .import, .export, .byte, .word, .res, equates, .a8/.a16/.i8/.i16; no macros, \
            no .include)"))
    })
}

fn error(file: &str, line: usize, message: String) -> SourceError {
    SourceError { pos: SourcePos::new(Arc::new(file.to_string()), line as u32, 1), message }
}

// ------------------------------------------------------------------ the state of the CPU

/// The state of a register or flag the function has to give back: as at the entry, or changed.
/// For the interrupt flag: set or cleared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kept {
    Original,
    Changed,
    Cleared,
}

/// A byte on the stack: what pushed it, and for P, DBR and D the state it holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Token {
    Flags { m16: bool, x16: bool, interrupts: Kept, decimal: Kept },
    DataBank(Kept),
    DirectPage(Kept),
    Other,
}

/// What the analysis follows: widths, the stack, DBR, D, the interrupt and decimal flags.
#[derive(Clone, Debug, PartialEq, Eq)]
struct State {
    m16: bool,
    x16: bool,
    stack: Vec<Token>,
    data_bank: Kept,
    direct_page: Kept,
    interrupts: Kept,
    decimal: Kept,
}

impl State {
    const ENTRY: State = State {
        m16: true,
        x16: true,
        stack: Vec::new(),
        data_bank: Kept::Original,
        direct_page: Kept::Original,
        interrupts: Kept::Original,
        decimal: Kept::Original,
    };

    fn push(&mut self, t: Token, bytes: usize) {
        self.stack.extend(std::iter::repeat_n(t, bytes));
    }

    fn describe(&self) -> String {
        let bits = |wide: bool| if wide { 16 } else { 8 };
        format!("A {} bit, X/Y {} bit, {} byte(s) pushed", bits(self.m16), bits(self.x16), self.stack.len())
    }
}

// ------------------------------------------------------------------ the walk

/// Where an instruction goes: to an offset in the segment, or back to the caller (`None`).
type To = Option<i64>;

/// A cost interval in master cycles.
#[derive(Clone, Copy, Debug)]
struct Bound {
    best: i64,
    worst: i64,
}

impl Bound {
    fn plus(self, o: Bound) -> Bound {
        Bound { best: self.best + o.best, worst: self.worst.saturating_add(o.worst) }
    }

    fn union(self, o: Bound) -> Bound {
        Bound { best: self.best.min(o.best), worst: self.worst.max(o.worst) }
    }
}

impl From<Range> for Bound {
    fn from(r: Range) -> Self {
        Bound { best: r.best as i64, worst: r.worst as i64 }
    }
}

/// The ways from one place to others; two ways to the same place are one with both costs.
type Ways = BTreeMap<To, Bound>;

fn add_way(ways: &mut Ways, to: To, cost: Bound) {
    ways.entry(to).and_modify(|b| *b = b.union(cost)).or_insert(cost);
}

const BRANCHES: &[&str] = &["bpl", "bmi", "bvc", "bvs", "bcc", "bcs", "bne", "beq"];

/// An instruction at an offset of the segment.
#[derive(Clone, Copy)]
struct At<'a> {
    at: i64,
    line: usize,
    opcode: u8,
    mnemonic: &'a str,
    mode: &'a str,
}

impl At<'_> {
    fn is_index_op(&self) -> bool {
        matches!(self.mnemonic, "ldx" | "ldy" | "stx" | "sty" | "cpx" | "cpy")
    }

    fn upper(&self) -> String {
        self.mnemonic.to_uppercase()
    }
}

struct Walk<'a> {
    file: &'a str,
    source: Vec<&'a str>,
    spec: &'a Spec,
    fast_rom: bool,
    obj: &'a ObjectFile,
    section: &'a str,
    bytes: &'a [u8],
    /// The line whose bytes start at an offset.
    line_at: HashMap<i64, &'a AsmLine>,
    /// The expression the linker fills in at an offset.
    value_at: HashMap<i64, &'a Expr>,
    locals_end: i64,
    /// The ways out of each instruction the function reaches.
    edges: BTreeMap<i64, Vec<(To, Bound)>>,
}

impl Walk<'_> {
    fn error<T>(&self, line: usize, message: impl Into<String>) -> Checked<T> {
        Err(error(self.file, line, message.into()))
    }

    fn byte(&self, at: i64) -> i64 {
        self.bytes[at as usize] as i64
    }

    /// The number in the `size` bytes at `at`.
    fn number(&self, at: i64, size: i64) -> i64 {
        (0..size).map(|k| self.byte(at + k) << (8 * k)).sum()
    }

    /// Follows every way from the label, checks each instruction once, and fills `edges`.
    fn run(&mut self, start: i64) -> Checked<()> {
        let mut state_at: HashMap<i64, State> = HashMap::from_iter([(start, State::ENTRY)]);
        let mut work = VecDeque::from([start]);
        while let Some(at) = work.pop_front() {
            let s = state_at[&at].clone();
            let Some(line) = self.line_at.get(&at).copied() else {
                return self.error(self.last_line_before(at), "the code runs past the end of its segment without an RTL");
            };
            if self.is_data(line.line) {
                return self.error(line.line, "the code runs into data");
            }
            let opcode = self.bytes[at as usize];
            let (mnemonic, mode) = cycles65816::name(opcode).split_once(' ').unwrap_or((cycles65816::name(opcode), ""));
            let i = At { at, line: line.line, opcode, mnemonic, mode };
            let length = cycles65816::length(opcode, s.m16, s.x16) as usize;
            if length != line.size {
                let (register, wide) = if i.is_index_op() { ("X and Y are", s.x16) } else { ("A is", s.m16) };
                return self.error(i.line, format!("the immediate is assembled with {} byte(s), but {register} {} bit here: \
                    the .a8/.a16 and .i8/.i16 directives must follow SEP and REP", line.size - 1, if wide { 16 } else { 8 }));
            }
            let mut next = s.clone();
            self.step(i, &mut next)?;
            let out = self.ways(i, &s, at + length as i64)?;
            for to in out.iter().filter_map(|(to, _)| *to) {
                match state_at.get(&to) {
                    None => {
                        state_at.insert(to, next.clone());
                        work.push_back(to);
                    }
                    Some(known) if *known != next => {
                        let meet = self.line_at.get(&to).map_or(i.line, |l| l.line);
                        return self.error(meet, format!("the ways that meet here come with different states ({}, and from \
                            line {}: {}); dampf needs the register widths and the stack the same on every way",
                            known.describe(), i.line, next.describe()));
                    }
                    Some(_) => {}
                }
            }
            self.edges.insert(at, out);
        }
        Ok(())
    }

    /// The ways out of the instruction with their cycles; `after` is the instruction below it.
    fn ways(&self, i: At, s: &State, after: i64) -> Checked<Vec<(To, Bound)>> {
        let cost: Bound = self.master(i, s, false).into();
        Ok(match i.mnemonic {
            "rtl" => {
                self.returns(i.line, s)?;
                vec![(None, cost)]
            }
            "bra" | "brl" => vec![(Some(self.target(i)?), cost)],
            "jmp" | "jml" => {
                if i.mode != "abs" && i.mode != "long" {
                    return self.error(i.line, "an indirect jump, which dampf cannot follow; an assembly function has to \
                        show its control flow (branches and JMP to labels)");
                }
                vec![(Some(self.target(i)?), cost)]
            }
            _ => {
                let mut out = Vec::new();
                if BRANCHES.contains(&i.mnemonic) {
                    out.push((Some(self.target(i)?), self.master(i, s, true).into()));
                }
                // with 8-bit index registers an indexed read that crosses a page takes an internal cycle more
                let crossing = !s.x16 && cycles65816::page_crossing(i.opcode);
                let worst = cost.worst + if crossing { master_cycles::IO as i64 } else { 0 };
                out.push((Some(after), Bound { worst, ..cost }));
                out
            }
        })
    }

    /// The master cycles of the instruction in state `s`: the direct page in low RAM (the code may
    /// use it only with D as it was), data through DBR in bank $7E while DBR is as it was, a long
    /// address by its number, a symbol reached long and a pointer 6 to 8.
    fn master(&self, i: At, s: &State, taken: bool) -> Range {
        let data = match i.mode {
            "long" | "long,x" if self.value_at.contains_key(&(i.at + 1)) => master_cycles::POINTER,
            "long" => Range::of(master_cycles::speed(self.number(i.at + 1, 3) as i32, self.fast_rom)),
            "long,x" => {
                let a = self.number(i.at + 1, 3) as i32;
                master_cycles::speeds(a, a | 0xFFFF, self.fast_rom)
            }
            "[dp]" | "[dp],y" => master_cycles::POINTER,
            _ if s.data_bank == Kept::Original => {
                let bank = snes::DATA_BANK << 16;
                master_cycles::speeds(bank, bank | 0xFFFF, self.fast_rom)
            }
            _ => Range { best: master_cycles::FAST, worst: master_cycles::JOYPAD },
        };
        master_cycles::cost(i.opcode, s.m16, s.x16, taken, master_cycles::code(self.fast_rom), master_cycles::LOW_RAM,
            data, Range::of(master_cycles::SLOW))
    }

    /// Changes `s` to the state after the instruction; rejects what an assembly function may not do.
    fn step(&mut self, i: At, s: &mut State) -> Checked<()> {
        let bytes = |wide: bool| if wide { 2 } else { 1 };
        match i.mnemonic {
            "jsr" | "jsl" => return self.error(i.line, format!("calls {}: an assembly function is a leaf and calls nothing \
                (DAMPF_ASM)", self.operand_text(i))),
            "rts" | "rti" => return self.error(i.line, format!("{}: dampf calls the function with JSL, so it returns with \
                RTL", i.upper())),
            "brk" | "cop" | "stp" | "wai" | "wdm" =>
                return self.error(i.line, format!("{} is not allowed in an assembly function", i.upper())),
            "xce" => return self.error(i.line, "XCE: the function runs in native mode and stays there"),
            "mvn" | "mvp" => return self.error(i.line, format!("{} is not supported in an assembly function yet (its length \
                and its target bank are not followed); write a loop with a bound", i.upper())),
            "txs" | "tcs" => return self.error(i.line, format!("{} sets the stack pointer, which dampf cannot follow",
                i.upper())),
            "sep" | "rep" => {
                if self.value_at.contains_key(&(i.at + 1)) {
                    return self.error(i.line, format!("{} needs a number, so that dampf can follow the register widths",
                        i.upper()));
                }
                let flags = self.byte(i.at + 1);
                let on = i.mnemonic == "sep";
                if flags & 0x20 != 0 {
                    s.m16 = !on;
                }
                if flags & 0x10 != 0 {
                    s.x16 = !on;
                }
                if flags & 0x04 != 0 {
                    s.interrupts = if on { Kept::Changed } else { Kept::Cleared };
                }
                if flags & 0x08 != 0 {
                    s.decimal = if on { Kept::Changed } else { Kept::Original };
                }
            }
            "sei" => s.interrupts = Kept::Changed,
            "cli" => s.interrupts = Kept::Cleared,
            "sed" => s.decimal = Kept::Changed,
            "cld" => s.decimal = Kept::Original,
            "php" => {
                let flags = Token::Flags { m16: s.m16, x16: s.x16, interrupts: s.interrupts, decimal: s.decimal };
                s.push(flags, 1);
            }
            "plp" => {
                let Token::Flags { m16, x16, interrupts, decimal } = self.pull(i.line, s, 1)?[0] else {
                    return self.error(i.line, "PLP pulls a byte that PHP did not push: dampf cannot follow the register \
                        widths");
                };
                (s.m16, s.x16, s.interrupts, s.decimal) = (m16, x16, interrupts, decimal);
            }
            "pha" => s.push(Token::Other, bytes(s.m16)),
            "phx" | "phy" => s.push(Token::Other, bytes(s.x16)),
            "phb" => s.push(Token::DataBank(s.data_bank), 1),
            "phd" => s.push(Token::DirectPage(s.direct_page), 2),
            "phk" => s.push(Token::Other, 1),
            "pea" | "per" => s.push(Token::Other, 2),
            "pei" => {
                self.access(i, 2, s)?;
                s.push(Token::Other, 2);
            }
            "pla" => {
                self.pull(i.line, s, bytes(s.m16))?;
            }
            "plx" | "ply" => {
                self.pull(i.line, s, bytes(s.x16))?;
            }
            "plb" => {
                s.data_bank = match self.pull(i.line, s, 1)?[0] {
                    Token::DataBank(was) => was,
                    _ => Kept::Changed,
                };
            }
            "pld" => {
                s.direct_page = match self.pull(i.line, s, 2)?[..] {
                    [Token::DirectPage(low), Token::DirectPage(high)] if low == high => low,
                    _ => Kept::Changed,
                };
            }
            "tcd" => s.direct_page = Kept::Changed,
            _ => {
                let jumps = BRANCHES.contains(&i.mnemonic) || matches!(i.mnemonic, "bra" | "brl") || i.mnemonic.starts_with('j');
                if !matches!(i.mode, "" | "a" | "#imm") && !jumps {
                    self.access(i, bytes(if i.is_index_op() { s.x16 } else { s.m16 }) as i64, s)?;
                }
            }
        }
        Ok(())
    }

    /// Takes the top `n` bytes of the stack (the one pulled first last); an error if fewer were pushed.
    fn pull(&self, line: usize, s: &mut State, n: usize) -> Checked<Vec<Token>> {
        match s.stack.len().checked_sub(n) {
            Some(rest) => Ok(s.stack.split_off(rest)),
            None => self.error(line, "pulls more than the function pushed: below it is the return address"),
        }
    }

    /// The checks at an RTL: the state as it was at the entry.
    fn returns(&self, line: usize, s: &State) -> Checked<()> {
        if !s.stack.is_empty() {
            return self.error(line, format!("returns with {} byte(s) still on the stack", s.stack.len()));
        }
        if !s.m16 || !s.x16 {
            return self.error(line, format!("returns with {}; dampf's code expects A, X and Y 16 bit (REP #$30)",
                if !s.m16 { "an 8-bit accumulator" } else { "8-bit index registers" }));
        }
        if s.data_bank != Kept::Original {
            return self.error(line, format!("returns with another data bank; DBR must be ${:02X} again (PHB ... PLB)",
                snes::DATA_BANK));
        }
        if s.direct_page != Kept::Original {
            return self.error(line, "returns with another direct page; D must be 0 again (PHD ... PLD)");
        }
        if s.interrupts != Kept::Original {
            return self.error(line, "returns with the interrupt flag changed (SEI/CLI); keep it with PHP ... PLP");
        }
        if s.decimal != Kept::Original {
            return self.error(line, "returns in decimal mode (CLD)");
        }
        Ok(())
    }

    /// The offset in the segment a branch or jump goes to; an error if it leaves the segment.
    fn target(&self, i: At) -> Checked<i64> {
        match self.value_at.get(&(i.at + 1)).and_then(|e| e.eval(&mut |n| self.offset_in_section(n, 0))) {
            Some(to) => Ok(to),
            None => self.error(i.line, format!("jumps out of the function's segment {}: an assembly function calls nothing \
                and ends with RTL", self.section)),
        }
    }

    /// The offset of a label of the function's segment (also through equates of the file), else
    /// `None`. `depth`: how many equates led here; an equate defined by itself has no offset.
    fn offset_in_section(&self, name: &str, depth: usize) -> Option<i64> {
        let s = self.obj.symbol(name).filter(|_| depth <= self.obj.symbols.len())?;
        match (&s.section, &s.value) {
            (Some(section), _) => (section == self.section).then_some(s.offset as i64),
            (None, value) => value.as_ref()?.eval(&mut |n| self.offset_in_section(n, depth + 1)),
        }
    }

    fn operand_text(&self, i: At) -> String {
        if let Some(e) = self.value_at.get(&(i.at + 1)) {
            return text(e);
        }
        let size = cycles65816::length(i.opcode, true, true) as i64 - 1;
        let mode = if i.mode.is_empty() { String::new() } else { format!(" ({})", i.mode) };
        format!("${:X}{mode}", self.number(i.at + 1, size))
    }

    // ------------------------------------------------------------------ what the code touches

    /// Checks a memory access: `width` bytes at the operand (for the indirect modes, the pointer's
    /// bytes in the direct page).
    fn access(&mut self, i: At, width: i64, s: &State) -> Checked<()> {
        let mode = i.mode;
        let value = self.value_at.get(&(i.at + 1)).copied();
        if mode == "sr,s" || mode == "(sr,s),y" {
            let n = self.byte(i.at + 1);
            let there = if mode == "sr,s" { width } else { 2 };
            if value.is_some() || n < 1 || n + there - 1 > s.stack.len() as i64 {
                return self.error(i.line, "reaches into the stack beyond what the function pushed (the return address and \
                    the caller's)");
            }
            return Ok(());
        }
        let pointer = mode.starts_with('(') || mode.starts_with('[');
        let n = if mode.starts_with('[') { 3 } else if pointer { 2 } else { width };
        let indexed = !pointer && (mode.ends_with(",x") || mode.ends_with(",y")) || mode == "(dp,x)";
        let direct = mode.starts_with("dp") || pointer;
        if direct && s.direct_page != Kept::Original {
            return self.error(i.line, "uses the direct page while D is not 0");
        }
        match value {
            Some(e) => self.place(i.line, &self.resolve(i.line, e, 0)?, n, indexed),
            None => {
                let size = if mode.starts_with("long") { 3 } else if direct { 1 } else { 2 };
                self.fixed_address(i.line, self.number(i.at + 1, size), size == 3)
            }
        }
    }

    /// A fixed address: the frames' area and the stack are not the function's.
    fn fixed_address(&self, line: usize, address: i64, long: bool) -> Checked<()> {
        if long && !snes::in_low_ram(address) {
            return Ok(());
        }
        let low = address & 0xFFFF;
        let range = |from: i32, to: i32| format!("${from:04X}-${:04X}", to - 1);
        let within = |from: i32, to: i32| (from as i64..to as i64).contains(&low);
        if within(snes::FRAME_START, snes::STACK) {
            let params: Vec<&str> = self.spec.params.iter().map(|p| p.symbol.as_str()).collect();
            return self.error(line, format!("a fixed address in the frames ({}): an assembly function uses its parameters \
                ({}) and {}{LOCALS}+n", range(snes::FRAME_START, snes::STACK), params.join(", "), self.spec.label));
        }
        if within(snes::STACK, snes::LOW_RAM_END) {
            return self.error(line, format!("a fixed address in the stack ({})", range(snes::STACK, snes::LOW_RAM_END)));
        }
        Ok(())
    }

    /// The expression with the file's equates put in (labels and imported names stay). `depth`: how
    /// many equates led here.
    fn resolve(&self, line: usize, e: &Expr, depth: usize) -> Checked<Expr> {
        if depth > self.obj.symbols.len() {
            return self.error(line, "an equate is defined by itself");
        }
        let mut failed = None;
        let resolved = e.clone().map_symbols(&mut |name| {
            match self.obj.symbol(name).and_then(|s| s.value.as_ref()).map(|v| self.resolve(line, v, depth + 1)) {
                Some(Ok(v)) => v,
                Some(Err(e)) => {
                    failed = Some(e);
                    Expr::sym(name)
                }
                None => Expr::sym(name),
            }
        });
        failed.map_or(Ok(resolved), Err)
    }

    /// Checks an access to `n` bytes at a symbolic address.
    fn place(&mut self, line: usize, e: &Expr, n: i64, indexed: bool) -> Checked<()> {
        let mut names = Vec::new();
        collect(e, &mut names);
        let locals = format!("{}{LOCALS}", self.spec.label);
        let mut own = None;
        // (a label of the file is its own data)
        for name in names.iter().copied().filter(|n| !self.obj.has_symbol(n)) {
            if name == "dampf_frame" {
                return self.error(line, format!("reaches into the frames (dampf_frame); an assembly function uses its \
                    parameters and {locals}"));
            }
            if self.spec.other_frames.contains(name) {
                return self.error(line, format!("touches {name}, a place in another function's frame"));
            }
            if name == locals || self.spec.params.iter().any(|p| p.symbol == name) {
                own = Some(name);
            }
        }
        let Some(own) = own else {
            return Ok(());   // a global, an I/O register, the scratch registers
        };
        if names.len() > 1 {
            return self.error(line, format!("an address made of {own} and other symbols: dampf cannot check it"));
        }
        if indexed {
            return self.error(line, format!("an indexed access to {own}: dampf cannot check which bytes of the frame it \
                reaches; keep arrays in a segment of the file (BSS) instead"));
        }
        let Some(k) = e.eval(&mut |x| (x == own).then_some(0)).filter(|k| *k >= 0) else {
            return self.error(line, format!("an address before {own}, outside the function's own places"));
        };
        if let Some(p) = self.spec.params.iter().find(|p| p.symbol == own) {
            if k + n > p.bytes as i64 {
                return self.error(line, format!("reaches beyond the {} bytes of the parameter {own} (an access of {n} \
                    byte(s) at offset {k})", p.bytes));
            }
            return Ok(());
        }
        self.locals_end = self.locals_end.max(k + n);
        Ok(())
    }

    // ------------------------------------------------------------------ cycles

    /// The best and the worst case from `start` to the return: loops collapsed innermost first, as
    /// in the code generator's timing.
    fn timing(&self, start: i64) -> Checked<Bound> {
        let mut loops = self.loops()?;
        if let Some(l) = loops.iter().find(|l| start > l.head && start <= l.end) {
            return self.error(l.line, format!("the function's label {} lies inside this loop; a loop is entered at its \
                first instruction", self.spec.label));
        }
        let mut nodes = Nodes { all: Vec::new(), of: BTreeMap::new() };
        for (at, out) in &self.edges {
            let mut ways = Ways::new();
            for (to, cost) in out {
                add_way(&mut ways, *to, *cost);
            }
            nodes.of.insert(*at, nodes.all.len());
            nodes.all.push(Node { entry: *at, out: ways });
        }
        loops.sort_by_key(|l| l.end - l.head);   // innermost first: the smaller of two nested loops
        for l in &loops {
            let mut ways = nodes.paths(l.head, Some(l));
            let round = ways.remove(&Some(l.head));
            if let Some(round) = round {
                for out in ways.values_mut() {
                    out.worst = (l.rounds - 1).saturating_mul(round.worst).saturating_add(out.worst);
                }
            }
            let collapsed = nodes.all.len();
            nodes.all.push(Node { entry: l.head, out: ways });
            for (_, node) in nodes.of.range_mut(l.head..=l.end) {
                *node = collapsed;
            }
        }
        match nodes.paths(start, None).get(&None) {
            Some(bound) => Ok(*bound),
            None => self.error(self.line_at[&start].line, "the function never returns: no way ends in RTL"),
        }
    }

    /// The loops: every backward branch or jump needs a bound in a comment on its line; the loops
    /// of one head are one loop (the smallest bound counts); loops nest and are entered at their
    /// head only.
    fn loops(&self) -> Checked<Vec<Loop>> {
        let mut by_head: BTreeMap<i64, Loop> = BTreeMap::new();
        for (at, out) in &self.edges {
            for head in out.iter().filter_map(|(to, _)| *to).filter(|to| to <= at) {
                let line = self.line_at[at].line;
                let rounds = self.bound(line)?;
                by_head.entry(head)
                    .and_modify(|l| (l.end, l.rounds) = (l.end.max(*at), l.rounds.min(rounds)))
                    .or_insert(Loop { head, end: *at, rounds, line });
            }
        }
        let loops: Vec<Loop> = by_head.into_values().collect();
        for a in &loops {
            for b in &loops {
                let disjoint = a.end < b.head || b.end < a.head;
                let nested = a.contains(b.head) && a.contains(b.end) || b.contains(a.head) && b.contains(a.end);
                if !disjoint && !nested {
                    return self.error(b.line, format!("this loop overlaps the loop of line {} without lying inside it; dampf \
                        times loops that nest", a.line));
                }
            }
        }
        for (at, out) in &self.edges {
            for to in out.iter().filter_map(|(to, _)| *to) {
                if let Some(l) = loops.iter().find(|l| to != l.head && l.contains(to) && !l.contains(*at)) {
                    return self.error(self.line_at[at].line, format!("jumps into the middle of the loop of line {}; a loop is \
                        entered at its first instruction", l.line));
                }
            }
        }
        Ok(loops)
    }

    /// The bound in the comment of a backward branch's line.
    fn bound(&self, line: usize) -> Checked<i64> {
        let Some(digits) = comment(self.source[line - 1]).and_then(bound_in) else {
            return self.error(line, "a loop without a bound: write how many rounds it runs at most next to the branch back, \
                as '; dampf: at most 16'");
        };
        match digits.parse() {
            Ok(n) if n >= 1 => Ok(n),
            Ok(n) => self.error(line, format!("a loop runs at least once: 'dampf: at most {n}'")),
            Err(_) => self.error(line, format!("the bound {digits} is too large")),
        }
    }

    /// Whether the line holds data (.byte, .word, .res), not an instruction.
    fn is_data(&self, line: usize) -> bool {
        let text = self.source[line - 1];
        let code = text[..text.len() - comment(text).map_or(0, |c| c.len() + 1)].trim();
        let after_label = if code.starts_with('.') { None } else { code.split_once(':') };
        after_label.map_or(code, |(_, rest)| rest.trim()).starts_with('.')
    }

    fn last_line_before(&self, at: i64) -> usize {
        self.line_at.iter().filter(|(offset, _)| **offset < at).max_by_key(|(offset, _)| **offset).map_or(1, |(_, l)| l.line)
    }
}

/// A loop: its head, its last instruction (the last branch back), its bound in rounds, the line of
/// its first branch back.
struct Loop {
    head: i64,
    end: i64,
    rounds: i64,
    line: usize,
}

impl Loop {
    fn contains(&self, at: i64) -> bool {
        (self.head..=self.end).contains(&at)
    }
}

/// An instruction, or a loop collapsed into one node (entered at its head).
struct Node {
    entry: i64,
    out: Ways,
}

/// The nodes, and which of them each instruction belongs to.
struct Nodes {
    all: Vec<Node>,
    of: BTreeMap<i64, usize>,
}

impl Nodes {
    /// Shortest and longest ways from the node of `start` to everything outside `within` (or to the
    /// return, without a loop) and, for a loop, back to its head. Inner loops are collapsed and
    /// every other edge goes forward, so the nodes in the order of their addresses are in
    /// topological order.
    fn paths(&self, start: i64, within: Option<&Loop>) -> Ways {
        let inside = |at: i64| within.is_none_or(|l| l.contains(at));
        let start = self.of[&start];
        let mut arrive: BTreeMap<i64, Bound> = BTreeMap::from([(self.all[start].entry, Bound { best: 0, worst: 0 })]);
        let mut result = Ways::new();
        // (the instructions of a collapsed loop share the node whose entry is its head)
        for (at, u) in self.of.iter().filter(|(at, u)| **at == self.all[**u].entry && inside(**at)) {
            let Some(a) = arrive.get(at).copied() else { continue };
            for (to, cost) in &self.all[*u].out {
                let c = a.plus(*cost);
                let Some((to, v)) = to.map(|to| (to, self.of[&to])) else {
                    add_way(&mut result, None, c);
                    continue;
                };
                let entry = self.all[v].entry;
                if v == start && within.is_some() {
                    add_way(&mut result, Some(entry), c);   // a way around the loop
                } else if v == *u {
                    // a collapsed inner loop's way back to itself, counted inside it
                } else if inside(to) {
                    assert!(entry > self.all[*u].entry, "a backward edge that is no loop's: {at} -> {to}");
                    arrive.entry(entry).and_modify(|b| *b = b.union(c)).or_insert(c);
                } else {
                    add_way(&mut result, Some(entry), c);
                }
            }
        }
        result
    }
}

/// The text after the first `;` outside quotes.
fn comment(line: &str) -> Option<&str> {
    let mut quoted = false;
    for (k, c) in line.char_indices() {
        match c {
            '"' | '\'' => quoted = !quoted,
            ';' if !quoted => return Some(&line[k + 1..]),
            _ => {}
        }
    }
    None
}

/// The digits of the first `dampf: at most N` in a comment.
fn bound_in(comment: &str) -> Option<&str> {
    comment.match_indices("dampf:").find_map(|(k, marker)| {
        let rest = comment[k + marker.len()..].trim_start().strip_prefix("at most")?;
        let number = rest.trim_start();
        let digits = &number[..number.bytes().take_while(u8::is_ascii_digit).count()];
        let word_goes_on = number[digits.len()..].starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_');
        (number.len() < rest.len() && !digits.is_empty() && !word_goes_on).then_some(digits)
    })
}

/// The symbols an expression names, each once, in order.
fn collect<'e>(e: &'e Expr, names: &mut Vec<&'e str>) {
    match e {
        Expr::Num(_) => {}
        Expr::Sym(s) => {
            if !names.contains(&s.as_str()) {
                names.push(s);
            }
        }
        Expr::Unary(_, e) => collect(e, names),
        Expr::Binary(_, a, b) => {
            collect(a, names);
            collect(b, names);
        }
    }
}

/// An expression as text, for messages.
fn text(e: &Expr) -> String {
    match e {
        Expr::Num(n) => format!("${n:X}"),
        Expr::Sym(s) => s.clone(),
        Expr::Unary(op, e) => format!("{op}{}", text(e)),
        Expr::Binary(op, a, b) => format!("{}{op}{}", text(a), text(b)),
    }
}
