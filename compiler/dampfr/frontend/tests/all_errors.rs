//! Every file is read, and of each the first error of every top-level declaration. The case is that of
//! `dampf.frontend.AllErrorsTest`.

mod support;

#[test]
fn every_declaration_and_every_file_is_reported() {
    let folder = support::folder("all_errors");
    let a = support::write(&folder, "a.c", "#include <stdint.h>
int a;
long b;
uint8_t fine;
void f(void) { float x = 1; double y = 2; }
");
    let b = support::write(&folder, "b.c", "#include <stdint.h>
void g(void) { goto out; out: ; }
void main(void) { }
");
    let Err(errors) = support::program(&folder, &[a, b]) else { panic!("no errors") };
    let places: Vec<String> = errors.iter().map(|e| {
        let pos = e.pos.as_ref().expect("a place");
        let file = std::path::Path::new(pos.file.as_str()).file_name().unwrap().to_string_lossy().into_owned();
        format!("{file}:{}", pos.line)
    }).collect();
    assert_eq!(places, ["a.c:2", "a.c:3", "a.c:5", "b.c:2"], "{errors:?}");
}
