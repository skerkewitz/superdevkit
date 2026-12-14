//! Where the interrupt contexts' frames lie, and how the code of a context names them. Port of
//! `dampf.target.ContextAreas` and of `context`, `frameSymbol`, `placeContexts` and
//! `handlerExports` of `dampf.backend.MirCodeGen`.
//!
//! The main code and each interrupt handler are the roots of contexts (ADR-6FM9TXV4). An interrupt
//! comes anywhere in the main code, so what a handler reaches has frames, a direct page and
//! scratch registers of its own. Each context takes whole pages right below the stack, the NMI's
//! highest, then the IRQ's: its direct page first, whose first 32 bytes are its copy of the
//! runtime's scratch registers, then its frames, laid out from there as the main code's are from
//! $0020. The main code's frames must end below the lowest of these pages.

use std::collections::BTreeMap;
use std::fmt::Write;

use dampfr_frontend::ast::Interrupt;
use dampfr_mir::context_copies::Contexts;
use dampfr_mir::mir::Module;

use crate::backend::module_layout::{ModuleLayout, PlacedFrames};
use crate::lir::FRAME;
use crate::snes;

/// Each interrupt context's direct page.
pub type Pages = BTreeMap<Interrupt, i32>;

/// The symbol of the absolute addresses of the frames in a context (`None`: the main code's). The
/// direct page operands are written with `dampf_frame` in every context: they are relative to the
/// direct page register, which the runtime's entry stub sets to the context's page.
pub fn frame_symbol(context: Option<Interrupt>) -> String {
    match context {
        None => FRAME.to_string(),
        Some(c) => format!("{FRAME}_{}", c.key()),
    }
}

/// A function of an interrupt context may only call functions of that context: any other has its
/// frame elsewhere.
pub fn check_calls(module: &Module, layout: &ModuleLayout, contexts: &Contexts) -> Result<(), String> {
    for f in &module.functions {
        let Some(context) = contexts.of.get(&f.name) else { continue };
        for callee in layout.callees.get(&f.name).into_iter().flatten() {
            if contexts.of.get(callee) != Some(context) {
                return Err(format!("{} ({}) calls {callee} of another context", f.name, context.name()));
            }
        }
    }
    Ok(())
}

/// Each context's direct page once all frames are placed; an error when the frames do not fit, of a
/// context or of the main code below the contexts.
pub fn place(module: &Module, contexts: &Contexts, placed: &PlacedFrames) -> Result<Pages, String> {
    let mut main_frames = 0;
    let mut frames: BTreeMap<Interrupt, i32> = contexts.handlers.keys().map(|c| (*c, 0)).collect();
    for f in &module.functions {
        let bytes = match contexts.of.get(&f.name) {
            None => &mut main_frames,
            Some(c) => frames.entry(*c).or_insert(0),
        };
        *bytes = placed.of(&f.name).end().max(*bytes);
    }
    let pages = pages(&frames)?;
    let room = main_end(&pages) - snes::FRAME_START;
    if main_frames > room {
        return Err(format!("the frames of the main code need {main_frames} bytes, more than {room} (the interrupt contexts take {})",
            describe(&pages)));
    }
    Ok(pages)
}

/// Each context's direct page, given the bytes of its frames.
fn pages(frames: &BTreeMap<Interrupt, i32>) -> Result<Pages, String> {
    let mut pages = Pages::new();
    let mut top = snes::STACK;
    for (c, bytes) in frames {
        let page = (top - snes::FRAME_START - bytes) & !0xFF;
        if page < snes::DIRECT_PAGE {
            return Err(format!("the frames of the {} context need {bytes} bytes, more than low RAM has", c.name()));
        }
        pages.insert(*c, page);
        top = page;
    }
    Ok(pages)
}

/// Where the main code's frames must end: at the lowest context's page, or at the stack.
fn main_end(pages: &Pages) -> i32 {
    pages.values().copied().min().unwrap_or(snes::STACK)
}

/// "$1C00-$1DFF (NMI $1D00, IRQ $1C00)", for messages.
fn describe(pages: &Pages) -> String {
    let each: Vec<String> = pages.iter().map(|(c, p)| format!("{} ${p:04X}", c.name())).collect();
    format!("${:04X}-${:04X} ({})", main_end(pages), snes::STACK - 1, each.join(", "))
}

/// The equates of the contexts' frames, for the prelude of every assembly module.
pub fn frame_equates(pages: &Pages) -> String {
    let mut out = String::new();
    for (c, page) in pages {
        writeln!(out, "{} = ${:04X}", frame_symbol(Some(*c)), page + snes::FRAME_START).unwrap();
    }
    out
}

/// The symbols the runtime's entry stubs import: each handler and its direct page.
pub fn handler_exports(contexts: &Contexts, pages: &Pages) -> String {
    let mut out = String::new();
    for (c, handler) in &contexts.handlers {
        let k = c.key();
        writeln!(out, "        .export dampf_{k}_handler, dampf_{k}_dp").unwrap();
        writeln!(out, "dampf_{k}_handler = {handler}             ; the runtime's {} entry calls this", c.name()).unwrap();
        writeln!(out, "dampf_{k}_dp = ${:04X}                   ; with the direct page here\n", pages[c]).unwrap();
    }
    out
}

#[cfg(test)]
mod tests;
