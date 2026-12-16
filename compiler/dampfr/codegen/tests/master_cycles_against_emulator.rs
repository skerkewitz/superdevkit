//! The accesses of `target::master_cycles` against the emulator (`dampfr_emu`'s 65816, validated against the
//! SingleStepTests suite): every opcode with 8- and 16-bit accumulator and index registers, conditional branches
//! taken and not, run on a bus that sorts each cycle by the address it goes to. The instruction is at $80:C000,
//! its operand bytes and every other byte are $7E: D = 0 and X = Y = $0200 put the direct page below $1000,
//! S = $1F00 the stack at $1000-$1FFF, DBR = $7E and long operands and pointers the data in bank $7E, a jump table
//! in bank $80 below the code, and a pointer read in bank 0 (`JMP (abs)`, the vectors) at $2000 and up. STP and
//! WAI are left out, and WDM, which dampf never writes (the emulator spends its second byte as an internal cycle).
//! The cases of `dampf.target.MasterCyclesAgainstEmulatorTest`.

use dampfr_codegen::target::cycles65816;
use dampfr_codegen::target::master_cycles::{self, Accesses, Code, Range};
use dampfr_emu::{Bus, Cpu65816};

const PC: u32 = 0x80_C000;

#[derive(Default)]
struct Sorting {
    code: [u8; 4],
    counts: Accesses,
}

impl Sorting {
    fn sort(&mut self, address: u32) {
        let (bank, offset) = (address >> 16, address & 0xFFFF);
        let c = &mut self.counts;
        if (PC..PC + 4).contains(&address) {
            c.program += 1;
        } else if bank == 0x80 {
            c.table += 1;
        } else if bank == 0 && offset < 0x1000 {
            c.direct += 1;
        } else if bank == 0 && offset < 0x2000 {
            c.stack += 1;
        } else if bank == 0 {
            c.table += 1;
        } else {
            c.data += 1;
        }
    }
}

impl Bus for Sorting {
    fn read(&mut self, address: u32) -> u8 {
        self.sort(address);
        if (PC..PC + 4).contains(&address) { self.code[(address - PC) as usize] } else { 0x7E }
    }

    fn write(&mut self, address: u32, _value: u8) {
        self.sort(address);
    }

    fn idle(&mut self) {
        self.counts.io += 1;
    }
}

fn run(op: u8, m16: bool, x16: bool, taken: bool) -> Accesses {
    let mut bus = Sorting { code: [op, 0x7E, 0x7E, 0x7E], ..Sorting::default() };
    let mut cpu = Cpu65816::new();
    cpu.e = false;
    cpu.set_p(if m16 { 0 } else { 0x20 } | if x16 { 0 } else { 0x10 });
    cpu.pbr = (PC >> 16) as u8;
    cpu.pc = PC as u16;
    cpu.dbr = 0x7E;
    cpu.s = 0x1F00;
    cpu.x = if x16 { 0x0200 } else { 0x20 };
    cpu.y = cpu.x;
    if cycles65816::is_conditional_branch(op) {
        let branches_on_set = op & 0x20 != 0;
        let set = taken == branches_on_set;
        match op & 0xC0 {
            0x00 => cpu.n = set,
            0x40 => cpu.v = set,
            0x80 => cpu.c = set,
            _ => cpu.z = set,
        }
    }
    cpu.step(&mut bus);
    bus.counts
}

#[test]
fn the_accesses_match_the_emulator() {
    let mut wrong = Vec::new();
    let mut checked = 0;
    for op in 0..=255u8 {
        if matches!(op, 0xCB | 0xDB | 0x42) {
            continue;
        }
        for m16 in [false, true] {
            for x16 in [false, true] {
                let cases: &[bool] = if cycles65816::is_conditional_branch(op) { &[false, true] } else { &[false] };
                for &taken in cases {
                    let emu = run(op, m16, x16, taken);
                    let model = master_cycles::accesses(op, m16, x16, taken);
                    if emu != model {
                        wrong.push(format!(
                            "{op:02X} {} m16={m16} x16={x16} taken={taken}: model {model:?}, emulator {emu:?}",
                            cycles65816::name(op)
                        ));
                    }
                    checked += 1;
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{} differences:\n{}", wrong.len(), wrong.join("\n"));
    assert!(checked > 1000, "{checked}");
}

#[test]
fn the_speeds_of_the_memory() {
    assert_eq!(6, master_cycles::speed(0x00_2100, true));
    assert_eq!(12, master_cycles::speed(0x00_4016, true));
    assert_eq!(6, master_cycles::speed(0x00_4218, false));
    assert_eq!(8, master_cycles::speed(0x7E_2000, true));
    assert_eq!(6, master_cycles::speed(0x80_8000, true));
    assert_eq!(8, master_cycles::speed(0x80_8000, false));
    assert_eq!(8, master_cycles::speed(0x00_8000, true));
    assert_eq!(Range { best: 6, worst: 12 }, master_cycles::speeds(0x00_2100, 0x00_FFFF, true));
    assert_eq!(Range::of(6), master_cycles::speeds(0x00_4300, 0x00_43FF, true));
}

#[test]
fn an_instruction_of_the_generated_code() {
    let fast = Code::fast();
    let slow = Code::slow();
    let opcode = |mnemonic, mode| cycles65816::opcode(mnemonic, mode).expect("an opcode");
    // LDA [dampf_ptr],y, 16 bit: 2 program reads, 3 of the pointer, 2 through it (RAM, ROM or I/O)
    let lda = opcode("lda", "[dp],y");
    assert_eq!(
        Range { best: 2 * 6 + 3 * 8 + 2 * 6, worst: 2 * 6 + 3 * 8 + 2 * 8 },
        master_cycles::of(lda, "[dp],y", Some("[dampf_ptr],y"), true, true, false, &fast)
    );
    // STA f:$002118 in 8 bits: 4 program reads and an I/O register, all at 6
    let sta = opcode("sta", "long");
    assert_eq!(Range::of(30), master_cycles::of(sta, "long", Some("f:$002118"), false, true, false, &fast));
    assert_eq!(Range::of(38), master_cycles::of(sta, "long", Some("f:$002118"), false, true, false, &slow));
    // LDA long of a symbol: constant data in ROM, or a variable in bank $7F (ADR-6FVM9QWS)
    let lda_long = opcode("lda", "long");
    assert_eq!(Range::of(4 * 6 + 2 * 6), master_cycles::of(lda_long, "long", Some("f:_table+2"), true, true, false, &fast));
    let map = Code::with_ram_long(true, ["_map".to_string()]);
    assert_eq!(Range::of(4 * 6 + 2 * 8), master_cycles::of(lda_long, "long", Some("f:_map+2"), true, true, false, &map));
    // LDA abs, 16 bit: WRAM through DBR
    let lda_abs = opcode("lda", "abs");
    assert_eq!(Range::of(3 * 6 + 2 * 8), master_cycles::of(lda_abs, "abs", Some("_x"), true, true, false, &fast));
}
