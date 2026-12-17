//! What an interrupt may not touch, checked while a ROM runs in dampfr-emu. Port of dampfrLirRunDiff's
//! `java-side/InterruptCheck.java`.
//!
//! An interrupt comes anywhere in the main code, so its handler must leave alone what the main code holds
//! (ADR-6FM9TXV4). At every interrupt this keeps low RAM as it was, and compares it at the end of its RTI: the
//! frames, direct page and scratch registers of the main code and of the other context, and the stack above the
//! interrupt must be the same. Only the context's own pages may differ (and the NMI's, where one came during the
//! IRQ). And no instruction that runs in an interrupt may name a register of the CPU's multiplier and divider.
//!
//! With [`Mode::AnywhereIrq`] and [`Mode::AnywhereNmi`] the interrupts do not wait for the hardware: between
//! `dampf_entry` and `dampf_done` one is taken before every instruction of the main code, IRQ and NMI in turn,
//! and an NMI in each IRQ, one instruction later each time. Two runs, so that both come before every instruction.

use dampfr_emu::{Cpu65816, Snes, Stop, snes::SnesBus};

use super::snes::{Built, FRAME};

/// `Hardware`: the interrupts the program switches on; the others: before every instruction, starting with that
/// one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Hardware,
    AnywhereIrq,
    AnywhereNmi,
}

const LOW_RAM: usize = 0x2000;
/// The stack's page, below which the contexts' pages lie (`SnesTarget.STACK`).
const STACK: usize = 0x1E00;
const NMI_VECTOR: u16 = 0xFFEA;
const IRQ_VECTOR: u16 = 0xFFEE;
const LIMIT: i64 = 20_000 * FRAME;

/// An interrupt being handled: which, the stack pointer before it, and low RAM as it was.
struct Taken {
    nmi: bool,
    stack: usize,
    before: Vec<u8>,
    nested: bool,
    steps: u64,
}

/// The memory after the program, and what an interrupt did that it may not.
pub struct Checked {
    pub wram: Vec<u8>,
    pub wrong: Option<String>,
}

struct Check {
    mode: Mode,
    entry: u32,
    done: u32,
    nmi: Option<u32>,
    nmi_page: usize,
    irq_page: usize,
    open: Vec<Taken>,
    seen: u64,
    main_steps: u64,
    irqs: u64,
    in_main: bool,
    /// NMIs, IRQs, NMIs in an IRQ.
    taken: [u64; 3],
    wrong: Option<String>,
}

/// Runs the ROM under the check.
pub fn run(built: &Built, mode: Mode) -> Result<Checked, String> {
    let image = std::fs::read(&built.rom).map_err(|e| format!("{}: {e}", built.rom.display()))?;
    let label = |name: &str| built.labels.get(name).copied().ok_or(format!("no label {name}"));
    let nmi_page = built.labels.get("dampf_nmi_dp").map_or(STACK, |&a| a as usize);
    let mut check = Check {
        mode, entry: label("dampf_entry")?, done: label("dampf_done")?, nmi: built.labels.get("dampf_nmi").copied(),
        nmi_page, irq_page: built.labels.get("dampf_irq_dp").map_or(nmi_page, |&a| a as usize),
        open: Vec::new(), seen: 0, main_steps: 0, irqs: 0, in_main: false, taken: [0; 3], wrong: None,
    };
    let mut snes = Snes::new(image);
    if snes.run_with(LIMIT, |cpu, bus| check.before(cpu, bus)) == Stop::Limit {
        return Err(format!("did not end with interrupts ({mode:?})"));
    }
    let both = check.taken[0] > 0 && check.taken[1] > 0 || check.irq_page == check.nmi_page || check.nmi_page == STACK;
    if check.wrong.is_none() && (!both || mode != Mode::Hardware && check.taken[2] == 0) {
        let [nmis, irqs, nested] = check.taken;
        check.wrong = Some(format!("proves nothing: {nmis} NMIs, {irqs} IRQs, {nested} NMIs in an IRQ"));
    }
    Ok(Checked { wram: snes.bus.wram.clone(), wrong: check.wrong })
}

impl Check {
    fn before(&mut self, cpu: &mut Cpu65816, bus: &mut SnesBus) {
        let address = u32::from(cpu.pbr) << 16 | u32::from(cpu.pc);
        let another = cpu.interrupts != self.seen;
        let mut back = false;
        while self.open.len() > if another { cpu.depth - 1 } else { cpu.depth } {
            let t = self.open.pop().unwrap();
            self.finished(&t, &bus.wram);
            back = true;
        }
        if another {
            self.take(cpu, &bus.wram, Some(address | 0x80_0000) == self.nmi);
        }
        if cpu.depth > 0 {
            self.multiplier(address, bus);
        }
        self.in_main = (self.in_main || address == self.entry) && address != self.done;
        if self.mode == Mode::Hardware || !self.in_main {
            return;
        }
        if self.open.is_empty() && !back { // (after an interrupt the instruction it came before runs)
            let step = self.main_steps;
            self.main_steps += 1;
            let nmi = step.is_multiple_of(2) == (self.mode == Mode::AnywhereNmi);
            if nmi || !cpu.i {
                cpu.interrupt(bus, if nmi { NMI_VECTOR } else { IRQ_VECTOR });
                self.take(cpu, &bus.wram, nmi);
            }
        } else if self.open.len() == 1 && !back && self.nest_now() {
            cpu.interrupt(bus, NMI_VECTOR);
            self.take(cpu, &bus.wram, true);
        }
    }

    /// Whether the NMI comes into the one IRQ open now: one instruction later in each IRQ, up to 1500.
    fn nest_now(&mut self) -> bool {
        let irqs = self.irqs;
        let t = self.open.last_mut().unwrap();
        if t.nmi || t.nested {
            return false;
        }
        t.steps += 1;
        t.steps - 1 == irqs % 1500
    }

    fn take(&mut self, cpu: &Cpu65816, wram: &[u8], nmi: bool) {
        self.seen = cpu.interrupts;
        if let Some(t) = self.open.last_mut() {
            t.nested = true;
            self.taken[2] += 1;
        } else if !nmi {
            self.irqs += 1;
        }
        self.taken[usize::from(!nmi)] += 1;
        self.open.push(Taken { nmi, stack: usize::from(cpu.s) + 4, before: wram[..LOW_RAM].to_vec(), nested: false, steps: 0 });
    }

    /// After the RTI of `t`: nothing but its own pages may have changed.
    fn finished(&mut self, t: &Taken, now: &[u8]) {
        if self.wrong.is_some() {
            return;
        }
        let (nmi_page, irq_page) = (self.nmi_page, self.irq_page);
        let own = |a: usize| if t.nmi {
            (nmi_page..STACK).contains(&a)
        } else {
            (irq_page..nmi_page).contains(&a) || t.nested && (nmi_page..STACK).contains(&a)
        };
        let free_stack = |a: usize| (STACK..=t.stack).contains(&a);
        if let Some(a) = (0..LOW_RAM).find(|&a| !own(a) && !free_stack(a) && now[a] != t.before[a]) {
            self.wrong = Some(format!("an {} changed ${a:04X} from ${:02X} to ${:02X}, which is not its own (NMI ${nmi_page:04X}, IRQ ${irq_page:04X})",
                if t.nmi { "NMI" } else { "IRQ" }, t.before[a], now[a]));
        }
    }

    /// An instruction with a long address (opcodes $xF) that names the multiplier or the divider.
    fn multiplier(&mut self, address: u32, bus: &SnesBus) {
        if bus.peek(address) & 0x0F != 0x0F {
            return; // (16-bit addresses go through the data bank, which is RAM)
        }
        let offset = u16::from(bus.peek(address + 1)) | u16::from(bus.peek(address + 2)) << 8;
        let bank = bus.peek(address + 3);
        if bank & 0x40 == 0 && matches!(offset, 0x4202..=0x4206 | 0x4214..=0x4217) && self.wrong.is_none() {
            self.wrong = Some(format!("interrupt code at ${address:06X} uses the CPU's multiplier (${offset:04X})"));
        }
    }
}
