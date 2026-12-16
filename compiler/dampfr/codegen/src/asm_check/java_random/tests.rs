use super::*;

#[test]
fn the_numbers_are_those_of_java() {
    // jshell: var r = new Random(0x5EED0000L); r.nextInt(256), r.nextInt(0x10000), r.nextDouble(), r.nextBytes(new byte[6])
    let mut r = JavaRandom::new(0x5EED_0000);
    let mut bytes = [0; 6];
    let numbers = (r.below(256), r.below(0x1_0000), r.double());
    r.fill(&mut bytes);
    assert_eq!(numbers, (27, 64_733, 0.751_812_188_570_950_2));
    assert_eq!(bytes.map(|b| b as i8), [-9, -21, 83, -75, -89, 80]);
}
