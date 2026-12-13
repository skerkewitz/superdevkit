//! `java.util.Random`: the inputs of the check are dampf's, so a message names the same one.

pub struct JavaRandom {
    seed: u64,
}

const MASK: u64 = (1 << 48) - 1;

impl JavaRandom {
    pub fn new(seed: u64) -> JavaRandom {
        JavaRandom { seed: (seed ^ 0x5_DEEC_E66D) & MASK }
    }

    /// The generator's next `bits` bits, at most 32, as Java has them in an int.
    fn next(&mut self, bits: u32) -> i32 {
        self.seed = self.seed.wrapping_mul(0x5_DEEC_E66D).wrapping_add(0xB) & MASK;
        (self.seed >> (48 - bits)) as i32
    }

    /// `nextInt(bound)` for a bound that is a power of two: 0 to `bound` - 1.
    pub fn below(&mut self, bound: u32) -> u32 {
        assert!(bound.is_power_of_two());
        ((u64::from(bound) * self.next(31) as u64) >> 31) as u32
    }

    /// `nextDouble()`: 0 up to, not including, 1.
    pub fn double(&mut self) -> f64 {
        let high = i64::from(self.next(26)) << 27;
        (high + i64::from(self.next(27))) as f64 * (1.0 / (1u64 << 53) as f64)
    }

    pub fn fill(&mut self, bytes: &mut [u8]) {
        for four in bytes.chunks_mut(4) {
            four.copy_from_slice(&self.next(32).to_le_bytes()[..four.len()]);
        }
    }
}

#[cfg(test)]
mod tests {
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
}
