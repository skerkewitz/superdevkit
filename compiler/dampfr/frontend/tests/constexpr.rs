//! C23 `constexpr` objects: typed named compile-time constants, usable where an integer constant expression is. The
//! happy path is `exec/constexpr_objects.c`; these are the rejections and the folds. The cases are those of
//! `dampf.frontend.ConstexprTest`.

mod support;

/// The first error's message of this file.
fn refused(test: &str, text: &str) -> String { support::errors(test, text)[0].msg.clone() }

#[test]
fn an_initializer_is_required() {
    let msg = refused("constexpr_init", "#include <stdint.h>\nconstexpr uint8_t X;\n");
    assert!(msg.contains("constexpr object needs an initializer"), "{msg}");
}

#[test]
fn only_scalar_integer_types() {
    let msg = refused("constexpr_scalar", "#include <stdint.h>\nconstexpr uint8_t ARR[3] = { 1, 2, 3 };\n");
    assert!(msg.contains("constexpr is only supported for scalar integer types"), "{msg}");
}

#[test]
fn the_initializer_must_fold() {
    let msg = refused("constexpr_fold", "#include <stdint.h>\nextern uint8_t runtime;\nconstexpr uint8_t X = runtime;\n");
    assert!(msg.contains("initializer of a static object must be a constant")
        || msg.contains("initializer of a constexpr object must be a constant"), "{msg}");
}

#[test]
fn only_one_storage_class() {
    let msg = refused("constexpr_storage", "#include <stdint.h>\nstatic constexpr uint8_t X = 1;\n");
    assert!(msg.contains("more than one storage class"), "{msg}");
}

#[test]
fn local_constexpr_folds() {
    let checked = support::one("constexpr_local", "#include <stdint.h>
uint8_t out[8];
void f(void) {
    constexpr uint8_t N = 4;
    uint8_t arr[N];
    for (uint8_t i = 0; i < N; i++) arr[i] = i;
    for (uint8_t i = 0; i < N; i++) out[i] = arr[i];
}
");
    assert!(checked.is_ok(), "{:?}", checked.err());
}

#[test]
fn a_file_scope_constexpr_folds_into_an_array_size() {
    let checked = support::one("constexpr_size", "#include <stdint.h>
constexpr uint8_t N = 7;
uint8_t arr[N];
void f(void) { arr[0] = 0; }
");
    assert!(checked.is_ok(), "{:?}", checked.err());
}

#[test]
fn a_constexpr_folds_into_another_constexprs_initializer() {
    let checked = support::one("constexpr_chain", "#include <stdint.h>
constexpr uint16_t A = 100;
constexpr uint16_t B = (uint16_t)(A + 5);
uint16_t out;
void f(void) { out = B; }
");
    assert!(checked.is_ok(), "{:?}", checked.err());
}
