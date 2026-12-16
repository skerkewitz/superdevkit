use super::*;

#[test]
fn wrap_cases() {
    assert_eq!(U8.wrap(300), 44);
    assert_eq!(U8.wrap(-100), 156);
    assert_eq!(I8.wrap(-200), 56);
    assert_eq!(U16.wrap(65535 + 2), 1);
    assert_eq!(U16.wrap(-100), 65436);
    assert_eq!(I16.wrap(65535), -1);
}

#[test]
fn promote_narrows_to_i32() {
    assert_eq!(common_int(&I32, &I32), I32);
    assert_eq!(common_int(&I32, &U32), U32);
    assert_eq!(common_int(&U32, &I32), U32);
}
