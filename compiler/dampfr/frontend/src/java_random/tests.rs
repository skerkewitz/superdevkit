use super::*;

#[test]
fn the_numbers_are_those_of_java() {
    // jshell: var r = new Random(0x5EED0000L); r.nextInt(256), r.nextInt(0x10000), r.nextDouble(), r.nextBytes(new byte[6])
    let mut r = JavaRandom::new(0x5EED_0000);
    let mut bytes = [0; 6];
    let numbers = (r.next_int_below(256), r.next_int_below(0x1_0000), r.next_double());
    r.next_bytes(&mut bytes);
    assert_eq!(numbers, (27, 64_733, 0.751_812_188_570_950_2));
    assert_eq!(bytes.map(|b| b as i8), [-9, -21, 83, -75, -89, 80]);
}

#[test]
fn every_method_gives_what_java_gives() {
    // Java 27, new Random(20261120): nextInt(3) 4 times, nextInt(1_000_000_007) 3 times, nextInt() 3 times,
    // nextLong() 3 times, nextLong(400) 3 times, nextLong(256) twice, nextLong(6_000_000_000_000_000_001L) twice,
    // nextBoolean() 4 times, nextDouble(), nextBytes(new byte[6])
    let mut r = JavaRandom::new(20_261_120);
    assert_eq!([0; 4].map(|_| r.next_int_below(3)), [1, 0, 1, 2]);
    assert_eq!([0; 3].map(|_| r.next_int_below(1_000_000_007)), [607_805_198, 338_389_460, 51_550_341]);
    assert_eq!([0; 3].map(|_| r.next_int()), [-310_635_196, 645_316_613, 686_693_492]);
    assert_eq!([0; 3].map(|_| r.next_long()), [-2_122_374_056_861_658_380, 9_101_362_951_773_591_150, 1_291_586_992_564_713_809]);
    assert_eq!([0; 3].map(|_| r.next_long_below(400)), [57, 42, 36]);
    assert_eq!([0; 2].map(|_| r.next_long_below(256)), [139, 77]);
    assert_eq!([0; 2].map(|_| r.next_long_below(6_000_000_000_000_000_001)), [2_879_949_017_653_502_500, 4_640_188_476_285_882_919]);
    assert_eq!([0; 4].map(|_| r.next_boolean()), [false, false, true, true]);
    assert_eq!(r.next_double(), 0.116_113_948_215_227_91);
    let mut bytes = [0; 6];
    r.next_bytes(&mut bytes);
    assert_eq!(bytes.map(|b| b as i8), [103, 73, 95, 87, 45, -8]);
}

#[test]
fn a_bound_that_rejects_often_gives_what_java_gives() {
    // new Random(7).nextInt((1 << 30) + 1), 5 times: about half of the draws are thrown away
    let mut r = JavaRandom::new(7);
    assert_eq!([0; 5].map(|_| r.next_int_below((1 << 30) + 1)), [20_678_044, 747_989_380, 1_053_566_254, 755_731_200, 259_278_708]);
}
