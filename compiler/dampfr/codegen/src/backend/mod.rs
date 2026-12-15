//! Rust port of `dampf.backend`: from MIR to LIR.
//!
//! * [`mir_codegen`] runs it all, function by function; [`visitor_driver`] walks the blocks of one.
//! * The instructions are chosen in [`selection`] (the state they share), [`arith_selection`],
//!   [`branch_selection`], [`call_selection`], [`memory_selection`] and [`switch_selection`], by what
//!   [`selection_plan`] decided before. [`asm_writer`] collects them.
//! * Where values live: [`frame_layout`] proposes a place in the frame, [`register_choice`] takes X or Y
//!   instead where that is faster, [`place_colouring`] gives the rest their addresses, and
//!   [`variable_banks`] and [`contexts`] place the variables and the frames of interrupts.
//! * How long the code takes: [`timing`], [`module_timing`], [`line_costs`], [`top_lines`], [`irq_window`].

pub mod arith_selection;
pub mod asm_writer;
pub mod branch_selection;
pub mod call_selection;
pub mod contexts;
pub mod frame_layout;
pub mod in_parallel;
pub mod irq_window;
pub mod line_costs;
pub mod memory_selection;
pub mod mir_codegen;
pub mod mir_prelude;
pub mod module_layout;
pub mod module_timing;
pub mod place_colouring;
pub mod register_choice;
pub mod selection;
pub mod selection_plan;
pub mod switch_selection;
pub mod timing;
pub mod top_lines;
pub mod variable_banks;
pub mod visitor_driver;
