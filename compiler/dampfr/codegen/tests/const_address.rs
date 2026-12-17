//! Pointers made from numbers, as for hardware registers (`REG8(0x210B + i)`): the code generator addresses them
//! directly (long addressing, with X for an index), not through dampf_ptr. Such a program cannot run on the PC, so
//! it runs in dampfr-emu only, on WRAM addresses, and the values it reads back are compared with what C says. The
//! cases of `dampf.exec.ConstAddressTest`.

mod runner;

use std::path::PathBuf;

use runner::{observed, pc, snes};

/// The program built in a folder of its own, its assembly, and its globals after the run.
fn run(name: &str, text: &str) -> (String, pc::Values) {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("const_address").join(name);
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join(format!("{name}.c"));
    std::fs::write(&source, text).unwrap();
    let globals = observed::of(&runner::front_end(&source).unwrap());
    let built = snes::build(&source, &dir).unwrap();
    let assembly = std::fs::read_to_string(built.rom.with_extension("s")).unwrap();
    (assembly, snes::run(&built, &globals).unwrap().0)
}

#[test]
fn constant_addresses_are_addressed_directly() {
    let (assembly, values) = run("ca", "#include <stdint.h>
#define MEM8(a) (*(volatile uint8_t *)(a))
#define MEM16(a) (*(volatile uint16_t *)(a))

uint8_t read_far, read_low[4], idx;
uint16_t read_word;

static void put(uint8_t i, uint8_t v)
{
    MEM8(0x1E40 + i) = v;           /* bank 0, the WRAM mirror below $2000 */
}

void test_main(void)
{
    uint8_t i;
    MEM8(0x7F8000) = 77;            /* a long address in bank $7F */
    MEM16(0x7F8002) = 0x1234;
    for (i = 0; i < 4; i++) {
        put(i, (uint8_t)(i * 10 + 5));
    }
    idx = 2;
    put(idx, 99);
    read_far = MEM8(0x7F8000);
    read_word = MEM16(0x7F8002);
    for (i = 0; i < 4; i++) {
        read_low[i] = MEM8(0x7E1E40 + i);   /* the same bytes, read through bank $7E */
    }
}
");
    assert!(assembly.contains("f:$7F8000"), "a long address for the constant pointer");
    assert!(assembly.contains("f:$001E40,x"), "a long address indexed with X");
    assert!(!assembly.contains("[dampf_ptr]"), "no access through dampf_ptr");
    let read = |path: &str| pc::value(&values, path).unwrap();
    assert_eq!((read("read_far"), read("read_word")), (77, 0x1234));
    assert_eq!(["read_low[0]", "read_low[1]", "read_low[2]", "read_low[3]"].map(read), [5, 15, 99, 35]);
}

/// A register pair as the SNES platform's sdevkit_bg_set_scroll writes it: h = 0x210D + 2 * n, then REG8(h) and
/// REG8(h + 1). h is the sum of one constant address and the index of the other, so it must be computed (dampf's
/// code generator once folded it away and crashed), and the access through h must index with h: indexing with
/// n << 1 read a place the shift was never stored in. The numbers come from tables, so the calls are not folded
/// into constants.
#[test]
fn a_sum_that_is_also_an_index_is_computed() {
    let (_, values) = run("pair", "#include <stdint.h>
#define MEM8(a) (*(volatile uint8_t *)(a))

uint8_t read_low[6];
uint8_t which[3] = {0, 2, 1};
uint16_t what[3] = {0x1234, 0xABCD, 0x5678};

static void put2(uint8_t n, uint16_t x)
{
    uint16_t h = (uint16_t)(0x1E40 + (n << 1));
    MEM8(h) = (uint8_t)x;
    MEM8(h + 1) = (uint8_t)(x >> 8);
}

void test_main(void)
{
    uint8_t i;
    for (i = 0; i < 3; i++) {
        put2(which[i], what[i]);
    }
    for (i = 0; i < 6; i++) {
        read_low[i] = MEM8(0x7E1E40 + i);
    }
}
");
    let want = [0x34, 0x12, 0x78, 0x56, 0xCD, 0xAB];
    for (k, w) in want.iter().enumerate() {
        assert_eq!(pc::value(&values, &format!("read_low[{k}]")), Some(*w), "read_low[{k}]");
    }
}
