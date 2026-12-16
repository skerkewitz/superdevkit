use super::Name;

#[test]
fn equal_texts_are_one_name_and_the_order_is_the_texts() {
    let (b, a) = (Name::new("name_b"), Name::new("name_a"));
    assert_eq!(b, Name::from("name_b".to_string()));
    assert!(a < b && a != b && a == "name_a");
    assert_eq!(format!("{a:8}|{a:?}"), "name_a  |\"name_a\"");
}
