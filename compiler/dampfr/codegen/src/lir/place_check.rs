//! Port of `dampf.lir.PlaceCheck`: the frame places of a function against what its code reads and
//! writes, by the owners of the operands. Two things are wrong code that still looks like code:
//!
//! 1. a byte of a place is read on a way on which nothing wrote it ([`written`]);
//! 2. a place is written over a byte of another owner's value that is still read later
//!    ([`check`], once the places have their addresses). Writing back what is there already is
//!    fine: a copy between two values that share the place, a [`crate::lir::LMark`].
//!
//! The bytes followed are those of the owners `tracked` accepts: the function's values, the
//! incoming places of its φs and its parameters (`entry`: the caller wrote them). A frame slot is
//! memory that pointers may reach, and a callee's parameter is written for the callee; neither is
//! followed.
//!
//! [`written`] runs before the choice of registers, which could turn the read of a place nobody
//! wrote into a transfer from a register nobody set, where [`check`] would not see it any more.

use dampfr_frontend::collections::HashMap;
use std::collections::VecDeque;

use crate::lir::reg_contents::{self, State};
use crate::lir::{Index, LFunction, LInstr, LItem, LOperand, Owner};

/// Which owners a check is about.
pub type Owners<'a> = &'a dyn Fn(&Owner) -> bool;

/// What an item does to the followed bytes, by their numbers.
#[derive(Default)]
struct Access {
    reads: Vec<usize>,
    writes: Vec<usize>,
}

/// A byte of an owner's place (`owner.word` is the byte), and its offset in the frame, -1 while
/// only marks name it.
struct Byte {
    owner: Owner,
    offset: i32,
}

/// The followed bytes of a function, and what each item of each block does to them.
struct Places {
    bytes: Vec<Byte>,
    access: Vec<Vec<Access>>,
    successors: Vec<Vec<usize>>,
}

/// The problems of code whose places have their addresses, empty if there are none.
pub fn check(f: &LFunction, tracked: Owners, entry: Owners) -> Vec<String> {
    let places = Places::of(f, tracked);
    let mut errors = places.unwritten_reads(f, entry);
    errors.extend(places.overlaps(f));
    errors
}

/// The first half of [`check`], for code whose places have no addresses yet: every byte read was
/// written on every way to the read.
pub fn written(f: &LFunction, tracked: Owners, entry: Owners) -> Vec<String> {
    Places::of(f, tracked).unwritten_reads(f, entry)
}

impl Places {
    fn of(f: &LFunction, tracked: Owners) -> Self {
        let mut places = Places { bytes: Vec::new(), access: Vec::new(), successors: f.successors() };
        let mut index = HashMap::default();
        for b in &f.blocks {
            let items = b.items.iter().map(|it| match it {
                LItem::Instr(i) => places.instruction(i, tracked, &mut index),
                LItem::Mark(m) => {
                    let mut a = Access::default();
                    for c in &m.copies {
                        if tracked(&c.from) {
                            a.reads.extend((0..c.bytes).map(|k| places.byte(&c.from, k, -1, &mut index)));
                        }
                        if tracked(&c.to) {
                            a.writes.extend((0..c.bytes).map(|k| places.byte(&c.to, k, -1, &mut index)));
                        }
                    }
                    a
                }
                _ => Access::default(),
            }).collect();
            places.access.push(items);
        }
        places
    }

    /// What `i` does to the place of a followed owner. An operand with an index is memory, not a
    /// place; through a pointer (`[place],y`) the three bytes of the pointer are read, whatever
    /// the instruction does with what it points to.
    fn instruction(&mut self, i: &LInstr, tracked: Owners, index: &mut HashMap<Owner, usize>) -> Access {
        let mut out = Access::default();
        let (Some(LOperand::Mem(m)), Some(owner)) = (i.op(), &i.owner) else { return out };
        if !m.frame() || !tracked(owner) || m.index != Index::None && !m.indirect {
            return out;
        }
        let (width, reads, writes) = if m.indirect {
            (3, true, false)
        } else {
            let mnemonic = i.mnemonic.as_str();
            let wide = if matches!(mnemonic, "ldx" | "ldy" | "stx" | "sty" | "cpx" | "cpy") { i.x16 } else { i.m16 };
            let (reads, writes) = match mnemonic {
                "sta" | "stx" | "sty" | "stz" => (false, true),
                "inc" | "dec" | "asl" | "lsr" | "rol" | "ror" | "tsb" | "trb" => (true, true),
                _ => (true, false),
            };
            (if wide { 2 } else { 1 }, reads, writes)
        };
        for k in 0..width {
            let b = self.byte(owner, k, m.offset + k, index);
            if reads { out.reads.push(b); }
            if writes { out.writes.push(b); }
        }
        out
    }

    /// The number of byte `k` from the one `owner` names on.
    fn byte(&mut self, owner: &Owner, k: i32, offset: i32, index: &mut HashMap<Owner, usize>) -> usize {
        let byte = Owner { word: owner.word + k, ..owner.clone() };
        let x = *index.entry(byte.clone()).or_insert_with(|| {
            self.bytes.push(Byte { owner: byte, offset });
            self.bytes.len() - 1
        });
        if self.bytes[x].offset < 0 {
            self.bytes[x].offset = offset;
        }
        x
    }

    /// Check 1: the reads of bytes that some way to the read has not written.
    fn unwritten_reads(&self, f: &LFunction, entry: Owners) -> Vec<String> {
        let mut errors = Vec::new();
        if f.blocks.is_empty() {
            return errors;
        }
        // what every way into a block brings; everything, until a way that brings less is known
        let mut before = vec![vec![true; self.bytes.len()]; f.blocks.len()];
        before[0] = self.bytes.iter().map(|b| entry(&b.owner)).collect();
        let mut work: VecDeque<usize> = (0..f.blocks.len()).collect();
        while let Some(b) = work.pop_front() {
            let mut now = before[b].clone();
            for &w in self.access[b].iter().flat_map(|a| &a.writes) {
                now[w] = true;
            }
            for &s in &self.successors[b] {
                // (nothing but the caller comes before the first block's start)
                if s == 0 || !before[s].iter().zip(&now).any(|(was, is)| *was && !is) {
                    continue;
                }
                before[s].iter_mut().zip(&now).for_each(|(was, is)| *was &= is);
                if !work.contains(&s) {
                    work.push_back(s);
                }
            }
        }
        for (b, block) in f.blocks.iter().enumerate() {
            let mut now = before[b].clone();
            for (it, a) in block.items.iter().zip(&self.access[b]) {
                for &r in a.reads.iter().filter(|&&r| !now[r]) {
                    errors.push(format!("{}: {} reads {} where it was not written on every way",
                        f.name(), text(it), self.bytes[r].text()));
                }
                a.writes.iter().for_each(|&w| now[w] = true);
            }
        }
        errors
    }

    /// Check 2: the writes to a byte at whose address another owner's byte is live after the
    /// write, unless A was loaded from that very address: then nothing changes there.
    fn overlaps(&self, f: &LFunction) -> Vec<String> {
        let mut live_in = vec![vec![false; self.bytes.len()]; f.blocks.len()];
        let mut predecessors = vec![Vec::new(); f.blocks.len()];
        for (b, successors) in self.successors.iter().enumerate() {
            successors.iter().for_each(|&s| predecessors[s].push(b));
        }
        let mut work: VecDeque<usize> = (0..f.blocks.len()).rev().collect();
        while let Some(b) = work.pop_front() {
            let mut live = self.live_out(b, &live_in);
            self.access[b].iter().rev().for_each(|a| a.backwards(&mut live));
            if live != live_in[b] {
                live_in[b] = live;
                for &p in &predecessors[b] {
                    if !work.contains(&p) {
                        work.push_back(p);
                    }
                }
            }
        }

        let mut errors = Vec::new();
        let holds = reg_contents::entries(f);
        for (b, block) in f.blocks.iter().enumerate() {
            // what A holds goes forwards, what is live backwards: which items are copies first
            let mut state = holds.get(&b).cloned().unwrap_or_else(State::none);
            let copies: Vec<bool> = block.items.iter().map(|it| match it {
                LItem::Mark(_) => true,
                LItem::Instr(i) => {
                    let copy = i.mnemonic == "sta" && i.op().is_some_and(|op| state.a.contains(&op));
                    reg_contents::step(i, &mut state);
                    copy
                }
                _ => false,
            }).collect();
            let mut live = self.live_out(b, &live_in);
            for (k, a) in self.access[b].iter().enumerate().rev() {
                for &w in a.writes.iter().filter(|_| !copies[k]) {
                    let to = &self.bytes[w];
                    for x in self.bytes.iter().zip(&live).filter(|(_, live)| **live).map(|(x, _)| x) {
                        if x.offset >= 0 && x.offset == to.offset && !x.same_place(to) {
                            errors.push(format!("{}: {} writes {} over {}, which is live",
                                f.name(), text(&block.items[k]), to.text(), x.text()));
                        }
                    }
                }
                a.backwards(&mut live);
            }
        }
        errors
    }

    fn live_out(&self, b: usize, live_in: &[Vec<bool>]) -> Vec<bool> {
        let mut live = vec![false; self.bytes.len()];
        for &s in &self.successors[b] {
            live.iter_mut().zip(&live_in[s]).for_each(|(l, s)| *l |= s);
        }
        live
    }
}

impl Access {
    /// The bytes live before the item, from those live after it.
    fn backwards(&self, live: &mut [bool]) {
        self.writes.iter().for_each(|&w| live[w] = false);
        self.reads.iter().for_each(|&r| live[r] = true);
    }
}

impl Byte {
    fn same_place(&self, other: &Byte) -> bool {
        self.owner.key == other.owner.key && self.owner.incoming == other.owner.incoming
    }

    fn text(&self) -> String {
        let incoming = if self.owner.incoming { "the incoming place of " } else { "" };
        format!("byte {} of {incoming}{}", self.owner.word, self.owner.key)
    }
}

fn text(it: &LItem) -> String {
    match it {
        LItem::Instr(i) => format!("{} {}", i.mnemonic, i.operand.as_deref().unwrap_or("")).trim_end().to_string(),
        _ => "a copy without code".to_string(),
    }
}

#[cfg(test)]
mod tests;
