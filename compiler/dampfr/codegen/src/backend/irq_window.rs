//! Port of `dampf.backend.IrqWindow` (ADR-6FRX1GYC, ADR-6FVWK4JE): the game's IRQ handler waits for
//! the horizontal blank before its row (`sdevkit_irq_wait_hblank`, a loop that polls HVBJOY) and then
//! writes PPU registers, which must land before the PPU fetches the row's first tiles. This finds, in
//! the handler's code, the master cycles from the end of the wait to the end of the last write to a
//! PPU register ($2100-$213F) on any way, the worst case, calls included.
//!
//! The end of the wait: the instruction after the branch that leaves a loop reading HVBJOY ($4212),
//! wherever dampf inlined the wait, or after a `JSL` to the wait, plus the wait's own way from its loop
//! to its `RTL`. A second wait on the way starts the count anew (its writes are for the next row). A
//! write is a store to a long address in $2100-$213F, given as a number, with or without an index; a
//! callee's writes count with their own time from its entry, a function written in assembly as if it
//! wrote at its end. Writes through a pointer are not seen. A loop between the wait and a write leaves
//! the window without a bound.

use dampfr_frontend::collections::HashMap;

use dampfr_frontend::ast::LineHdma;

use crate::backend::timing::{self, Bound, UNBOUNDED};
use crate::lir::{block_moves, LFunction, LInstr, LItem};
use crate::target::master_cycles::{self, Code as Speeds};

/// The master cycles from the latest return of the wait to the last moment a write still shows
/// cleanly in the row, without HDMA on that line: hClock 1,208 to about 1,366, measured in Mesen
/// (ADR-6FRX1GYC).
pub const WINDOW: i64 = 158;

/// What a handler does after its waits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    /// Whether it waits at all.
    pub waits: bool,
    /// The master cycles to its last write after a wait, [`UNBOUNDED`] with a loop on the way; `None`
    /// when it writes nothing after one.
    pub worst: Option<i64>,
}

/// The master cycles HDMA takes on a line, the worst case for these channels and bytes: 18 once when a
/// channel runs, and per channel 8 and 8 more for a new entry of its table (its line count byte), and 8
/// for each byte written (fullsnes, "SNES Timings"; ADR-6FVWK4JE).
pub fn hdma_cycles(hdma: LineHdma) -> i64 {
    match i64::from(hdma.channels.count_ones()) {
        0 => 0,
        channels => 18 + 16 * channels + 8 * i64::from(hdma.bytes),
    }
}

/// The master cycles the writes have after the wait: the window less the HDMA declared for the line.
pub fn room(hdma: LineHdma) -> i64 {
    WINDOW - hdma_cycles(hdma)
}

/// What a function does, seen from its entry or from a place in it: its last write and its return, in
/// master cycles; `None` where there is none.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Reach {
    last_write: Option<i64>,
    to_return: Option<i64>,
}

impl Reach {
    const UNKNOWN: Reach = Reach { last_write: Some(UNBOUNDED), to_return: Some(UNBOUNDED) };
}

pub struct IrqWindow<'a> {
    speeds: &'a Speeds,
    /// The label of the wait function (`_sdevkit_irq_wait_hblank`).
    wait: &'a str,
    /// A function's code by label, `None` for one without code here (the runtime's, one written in
    /// assembly).
    code_of: &'a dyn Fn(&str) -> Option<&'a LFunction>,
    bound_of: &'a dyn Fn(&str) -> Bound,
    reach: HashMap<String, Reach>,
}

impl<'a> IrqWindow<'a> {
    pub fn new(
        speeds: &'a Speeds, wait: &'a str, code_of: &'a dyn Fn(&str) -> Option<&'a LFunction>, bound_of: &'a dyn Fn(&str) -> Bound,
    ) -> Self {
        IrqWindow { speeds, wait, code_of, bound_of, reach: HashMap::default() }
    }

    /// The window of the handler with this code.
    pub fn of(&mut self, handler: &LFunction) -> Window {
        let code = Code::new(handler);
        let mut window = Window { waits: false, worst: None };
        for i in 0..code.items.len() {
            let Item::Instr(instr, _) = code.items[i] else { continue };
            let (start, first) = if let Some(wait) = self.wait_called(instr) {
                (i + 1, self.wait_tail(wait))
            } else if let Some(exit) = code.wait_exit(i) {
                (exit, 0)
            } else {
                continue;
            };
            window.waits = true;
            let write = Walk::new(self, &code).from(start).last_write;
            window.worst = window.worst.max(write.map(|w| timing::add(first, w)));
        }
        window
    }

    /// The wait function's own way from the end of its loop to the end of its RTL.
    fn wait_tail(&mut self, label: &str) -> i64 {
        let Some(f) = (self.code_of)(label) else { return 0 };
        let code = Code::new(f);
        let exits: Vec<usize> = (0..code.items.len()).filter_map(|i| code.wait_exit(i)).collect();
        exits.into_iter().filter_map(|exit| Walk::new(self, &code).from(exit).to_return).max().unwrap_or(0)
    }

    /// What a callee does from its entry; a function without code here writes at its end at the latest.
    fn callee(&mut self, label: &str) -> Reach {
        if let Some(known) = self.reach.get(label) {
            return *known;
        }
        let worst = self.worst(label);
        let last_write = match (self.code_of)(label) {
            None => (!timing::is_runtime(label)).then_some(worst),
            Some(f) => {
                self.reach.insert(label.to_string(), Reach::UNKNOWN); // (no recursion; a guard all the same)
                Walk::new(self, &Code::new(f)).from(0).last_write
            }
        };
        let reach = Reach { last_write, to_return: Some(worst) };
        self.reach.insert(label.to_string(), reach);
        reach
    }

    fn worst(&self, label: &str) -> i64 {
        (self.bound_of)(label).worst.min(UNBOUNDED)
    }

    /// The wait that `instr` calls, or its copy for the IRQ's context (`__irq` in front,
    /// [`dampfr_mir::context_copies`]).
    fn wait_called<'i>(&self, instr: &'i LInstr) -> Option<&'i str> {
        let label = instr.operand.as_deref().filter(|_| instr.is_call())?;
        (label.strip_prefix("__irq").unwrap_or(label) == self.wait).then_some(label)
    }
}

/// Whether `bank` shows the hardware registers.
fn has_registers(bank: i32) -> bool {
    (0..0x40).contains(&bank) || (0x80..0xC0).contains(&bank)
}

/// A store into the PPU's registers, $2100-$213F, at a long address given as a number.
fn writes_ppu(instr: &LInstr) -> bool {
    matches!(instr.mnemonic.as_str(),
        "sta" | "stx" | "sty" | "stz" | "inc" | "dec" | "asl" | "lsr" | "rol" | "ror" | "tsb" | "trb")
        && matches!(instr.mode(), "long" | "long,x")
        && master_cycles::long_address(instr.operand.as_deref())
            .is_some_and(|a| has_registers(a >> 16) && (0x2100..=0x213F).contains(&(a & 0xFFFF)))
}

/// A read of HVBJOY ($4212), the horizontal blank's flag.
fn reads_hvbjoy(instr: &LInstr) -> bool {
    instr.mode() == "long" && !writes_ppu(instr) && !instr.mnemonic.starts_with("st")
        && master_cycles::long_address(instr.operand.as_deref()).is_some_and(|a| has_registers(a >> 16) && a & 0xFFFF == 0x4212)
}

#[derive(Clone, Copy)]
enum Item<'a> {
    /// An instruction, and the bytes it copies if it is a block move of known length.
    Instr(&'a LInstr, Option<i64>),
    Label,
}

/// A function's instructions and labels in layout order.
struct Code<'a> {
    f: &'a LFunction,
    items: Vec<Item<'a>>,
    label_at: HashMap<&'a str, usize>,
}

impl<'a> Code<'a> {
    fn new(f: &'a LFunction) -> Self {
        let mut code = Code { f, items: Vec::new(), label_at: HashMap::default() };
        let moves = block_moves::bytes(f);
        let items = f.blocks.iter().enumerate().flat_map(|(b, block)| block.items.iter().enumerate().map(move |(i, item)| ((b, i), item)));
        for (at, item) in items {
            match item {
                LItem::Instr(i) => code.items.push(Item::Instr(i, moves.get(&at).copied())),
                LItem::Label(l) => {
                    code.label_at.insert(&l.name, code.items.len());
                    code.items.push(Item::Label);
                }
                _ => {}
            }
        }
        code
    }

    /// Where the loop that reads HVBJOY at `at` is left: after the first conditional branch behind the
    /// read that goes back to it or before it (the loop goes on while the flag is clear), or at the
    /// target of one that goes forward; `None` if there is no such read or it is in no such loop.
    fn wait_exit(&self, at: usize) -> Option<usize> {
        if !matches!(self.items[at], Item::Instr(i, _) if reads_hvbjoy(i)) {
            return None;
        }
        let (j, branch) = self.items.iter().enumerate().skip(at + 1).take(8).find_map(|(j, item)| match item {
            Item::Instr(i, _) if i.is_conditional_branch() => Some((j, i)),
            _ => None,
        })?;
        let target = self.target(branch)?;
        Some(if target <= at { j + 1 } else { target })
    }

    fn target(&self, branch: &LInstr) -> Option<usize> {
        self.label_at.get(branch.operand.as_deref()?).copied()
    }
}

/// The longest ways from one place of a function's code to its PPU writes and its return.
struct Walk<'w, 'a> {
    window: &'w mut IrqWindow<'a>,
    code: &'w Code<'w>,
    memo: HashMap<usize, Reach>,
    /// The places on the way being followed, with their depth.
    open: HashMap<usize, usize>,
}

/// A result, and the depth of the shallowest open place it went back to (a loop).
type Step = (Reach, Option<usize>);

impl<'w, 'a> Walk<'w, 'a> {
    fn new(window: &'w mut IrqWindow<'a>, code: &'w Code<'w>) -> Self {
        Walk { window, code, memo: HashMap::default(), open: HashMap::default() }
    }

    fn from(&mut self, i: usize) -> Reach {
        self.visit(i).0
    }

    fn visit(&mut self, i: usize) -> Step {
        if i >= self.code.items.len() {
            return (Reach::default(), None);
        }
        if let Some(known) = self.memo.get(&i) {
            return (*known, None);
        }
        if let Some(back) = self.open.get(&i) {
            return (Reach::default(), Some(*back)); // round a loop: what lies beyond is counted at its head
        }
        let depth = self.open.len();
        self.open.insert(i, depth);
        let (mut reach, mut back) = self.step(i);
        if back == Some(depth) {
            // the head of a loop: whatever is reached from it may come after any number of rounds
            reach = Reach { last_write: reach.last_write.map(|_| UNBOUNDED), to_return: reach.to_return.map(|_| UNBOUNDED) };
            back = None;
        }
        self.open.remove(&i);
        if back.is_none() {
            self.memo.insert(i, reach);
        }
        (reach, back)
    }

    fn step(&mut self, i: usize) -> Step {
        let Item::Instr(instr, moved) = self.code.items[i] else { return self.visit(i + 1) };
        if reads_hvbjoy(instr) || self.window.wait_called(instr).is_some() {
            return (Reach::default(), None); // another wait: its writes count from its own end
        }
        let own = timing::cost_of(instr, self.window.speeds, moved).worst;
        let mut reach = Reach { last_write: writes_ppu(instr).then_some(own), to_return: None };
        let mut next: Vec<(Option<usize>, i64)> = Vec::new(); // the item, the cost to get there
        if instr.is_return() {
            reach.to_return = Some(own);
        } else if instr.is_call() {
            let label = instr.operand.as_deref().unwrap_or_default();
            let callee = self.window.callee(label);
            reach.last_write = reach.last_write.max(callee.last_write.map(|w| timing::add(own, w)));
            next.push((Some(i + 1), timing::add(own, self.window.worst(label))));
        } else if instr.is_conditional_branch() {
            next.push((self.code.target(instr), i64::from(instr.master_taken(self.window.speeds).worst)));
            next.push((Some(i + 1), own));
        } else if instr.is_table_jump() {
            let entries = self.code.f.table_targets(&instr.table_label().unwrap_or_default());
            next.extend(entries.iter().filter_map(|e| self.code.label_at.get(e.as_str())).map(|t| (Some(*t), own)));
        } else if instr.is_jump() {
            next.push((self.code.target(instr), own));
        } else {
            next.push((Some(i + 1), own));
        }
        let mut back: Option<usize> = None;
        for (target, cost) in next {
            let Some(target) = target else { return (Reach::UNKNOWN, None) };
            let (there, loop_head) = self.visit(target);
            back = [back, loop_head].into_iter().flatten().min();
            reach.last_write = reach.last_write.max(there.last_write.map(|w| timing::add(cost, w)));
            reach.to_return = reach.to_return.max(there.to_return.map(|r| timing::add(cost, r)));
        }
        (reach, back)
    }
}

#[cfg(test)]
mod tests;
