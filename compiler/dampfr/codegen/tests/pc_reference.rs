//! The PC's side of the tests that run programs (`runner::pc`): undefined behaviour in a program fails it with the
//! sanitizer's message, alone and among the programs of a batch; a batch names the program that fails and has
//! the values each program has alone; a program dampfr refuses is left out. The cases of `dampf.exec.PcReferenceTest`;
//! `generatedProgramsInABatch` for the generators ported so far.

mod runner;

use std::path::PathBuf;

use runner::pc::{self, Batch, Generated, value};

/// A folder of its own for each test, emptied first.
fn folder(test: &str) -> PathBuf {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("pc_reference").join(test);
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

/// A statement with undefined behaviour, and what the sanitizer says. The operands are globals, so clang cannot
/// see it.
const UNDEFINED: [(&str, &str, &str); 8] = [
    ("signed overflow", "out = big + one;", "signed integer overflow"),
    ("signed overflow in a product", "out = big * two;", "signed integer overflow"),
    ("index out of bounds", "out = a[four];", "index 4 out of bounds for type"),
    ("index below the array", "a[one - two] = 1;", "index -1 out of bounds for type"),
    ("shift too far", "out = one << (big & 63);", "shift exponent 63 is too large"),
    ("shift by a negative number", "out = one << (one - two);", "shift exponent -1 is negative"),
    ("division by zero", "out = one / (two - two);", "division by zero"),
    ("remainder by zero", "out = one % (two - two);", "division by zero"),
];

/// Uninteresting but for its value, which depends on n, and the undefined statement.
fn program(n: i64, statement: &str) -> String {
    format!("#include <stdint.h>
typedef struct {{ uint8_t x; int16_t y[2]; }} Pair;
int32_t big = 2147483647, one = 1, two = 2, four = 4, out;
int16_t a[4] = {{-1, 2, -3, 4}};
Pair pairs[2][3];
static int32_t twice(int32_t v) {{ return v * 2; }}
void test_main(void)
{{
    out = twice({n});
    for (int16_t i = 0; i < 3; i++) {{
        pairs[1][i].x = (uint8_t)(i + 250);
        pairs[i & 1][i].y[1] = (int16_t)(a[i] * {n});
    }}
    {statement}
}}
")
}

/// The program written into `folder`, and its globals as dampfr's front end gives them.
fn written(folder: &std::path::Path, text: &str) -> (PathBuf, Vec<runner::observed::Observed>) {
    let source = folder.join("program.c");
    std::fs::write(&source, text).unwrap();
    let globals = runner::observed::of(&runner::front_end(&source).expect("the front end takes it"));
    (source, globals)
}

#[test]
fn undefined_behaviour_fails_alone() {
    for (name, statement, message) in UNDEFINED {
        let dir = folder(&format!("alone-{}", name.replace(' ', "-")));
        let (source, globals) = written(&dir, &program(1, statement));
        let error = pc::run(&source, "test_main", &globals, &dir).expect_err(name);
        assert!(error.contains(&format!("runtime error: {message}")), "{name}: {error}");
    }
}

/// The sanitized build of a batch must stop for each of them, or the batch would pass what a run alone does not.
#[test]
fn undefined_behaviour_stops_a_batch() {
    for (name, statement, _) in UNDEFINED {
        let dir = folder(&format!("batch-{}", name.replace(' ', "-")));
        let (_, globals) = written(&dir, &program(1, statement));
        let two: Vec<Generated> = ["", statement].iter()
            .map(|s| Generated { text: program(1, s), entry: "test_main".into(), globals: globals.clone() }).collect();
        let error = pc::run_all(&two, &dir).expect_err(name);
        assert!(error.contains("pc_batch_ub failed"), "{name}: {error}");
    }
}

/// One bad program in a batch: the others keep their values, and it fails with its own name and message.
#[test]
fn a_batch_with_undefined_behaviour_names_the_program() {
    let seeds = [10, 11, 12, 13];
    let programs: Vec<(String, String)> = seeds.iter()
        .map(|&n| (format!("random{n}.c"), program(n, if n == 12 { "out = a[four];" } else { "" }))).collect();
    let batch = Batch::run(&programs, &folder("named"));
    for (k, &n) in seeds.iter().enumerate() {
        assert!(!batch.in_batch[k], "{n} ran in a batch that failed");
        match &batch.results[k] {
            Ok((_, values)) => assert_eq!(value(values, "out"), Some(2 * n), "{n}"),
            Err(e) => {
                assert_eq!(n, 12, "{n}: {e}");
                assert!(e.contains("random12.c") && e.contains("index 4 out of bounds"), "{e}");
            }
        }
    }
    assert!(batch.results[2].is_err());
}

/// A program dampfr refuses is left out; the batch has the others.
#[test]
fn a_program_dampfr_refuses_fails_alone() {
    let programs: Vec<(String, String)> = (1..=3)
        .map(|n| (format!("random{n}.c"), program(n, if n == 2 { "out = none;" } else { "" }))).collect();
    let batch = Batch::run(&programs, &folder("refused"));
    assert_eq!(batch.in_batch, [true, false, true]);
    assert_eq!(value(&batch.results[2].as_ref().unwrap().1, "out"), Some(6));
    let error = batch.results[1].as_ref().expect_err("dampfr refuses it");
    assert!(error.contains("random2.c") && error.contains("none"), "{error}");
}

#[test]
fn the_values_of_all_elements() {
    let dir = folder("values");
    let (source, globals) = written(&dir, &program(5, ""));
    let values = pc::wrap(&pc::run(&source, "test_main", &globals, &dir).unwrap(), &globals);
    assert_eq!(values.iter().map(|(p, _)| p.clone()).collect::<Vec<_>>(), globals.iter().map(|g| g.path.clone()).collect::<Vec<_>>());
    assert_eq!(values.len(), 5 + 4 + 6 * 3);
    let some = ["pairs[0][1].x", "pairs[1][1].y[1]", "pairs[1][1].x", "pairs[0][0].y[1]", "pairs[0][2].y[1]", "pairs[1][2].x"];
    assert_eq!(some.map(|p| value(&values, p).unwrap()), [0, 10, 251, -5, -15, 252]);
    // the initial values, which a ROM reports for globals no code touches
    assert_eq!(["big", "two", "a[2]", "out"].map(|p| globals.iter().find(|g| g.path == p).unwrap().initial), [2147483647, 2, -3, 0]);
    let text = std::fs::read_to_string(&source).unwrap();
    let p = || Generated { text: text.clone(), entry: "test_main".into(), globals: globals.clone() };
    let both = pc::run_all(&[p(), p()], &dir).unwrap();
    assert_eq!(both.iter().map(|v| pc::wrap(v, &globals)).collect::<Vec<_>>(), [values.clone(), values]);
}

#[test]
fn only_plain_generated_c_is_numbered() {
    assert_eq!(pc::numbered("#include <stdint.h>\nuint8_t a[3]; /* x */ int f(void) { return s.v + 0x1Fu + 3u; }", "_p7").unwrap(),
        "#include <stdint.h>\nuint8_t a_p7[3]; /* x_p7 */ int f_p7(void) { return s_p7.v_p7 + 0x1Fu + 3u; }");
    assert!(pc::numbered("#define A 1\n", "_p7").is_err());
    assert!(pc::numbered("char c = 'a';", "_p7").is_err());
}

#[test]
fn generated_programs_in_a_batch() {
    for g in runner::random::Generator::ALL {
        let work = folder(&format!("generated_{}", g.class()));
        let programs: Vec<(String, String)> = (1..=2).map(|s| (format!("random{s}.c"), g.program(s))).collect();
        let together = Batch::run(&programs, &work.join("together"));
        for (n, program) in programs.iter().enumerate() {
            assert!(together.in_batch[n], "{} seed {}: not in the batch: {:?}", g.class(), n + 1, together.results[n]);
            let alone = Batch::run(std::slice::from_ref(program), &work.join(format!("alone{n}")));
            assert!(!alone.in_batch[0]);
            assert_eq!(together.results[n], alone.results[0], "{} seed {}", g.class(), n + 1);
        }
    }
}
