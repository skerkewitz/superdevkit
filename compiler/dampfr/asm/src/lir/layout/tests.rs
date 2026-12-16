use super::*;

#[test]
fn reaches_window() {
    assert!(reaches(0, 2));          // d = 0
    assert!(reaches(0, 129));        // d = +127
    assert!(!reaches(0, 130));       // d = +128
    assert!(reaches(0, -126));       // d = -128
    assert!(!reaches(0, -127));      // d = -129
}
