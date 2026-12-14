//! `HashMap` and `HashSet` with a fast hash function. The standard library's is made to withstand keys
//! an attacker chose; the compiler's keys are its own small numbers and names, and it looks them up so
//! often that a third of its time went there.
//!
//! The order of the entries is not that of Java's maps and means nothing: whoever needs an order sorts.

use std::hash::{BuildHasherDefault, Hasher};

pub type HashMap<K, V> = std::collections::HashMap<K, V, BuildHasherDefault<FastHasher>>;
pub type HashSet<T> = std::collections::HashSet<T, BuildHasherDefault<FastHasher>>;

/// Multiplies and rotates each word of the key into the state.
#[derive(Default, Clone, Copy)]
pub struct FastHasher(u64);

const FACTOR: u64 = 0xF135_7AEA_2E62_A9C5;

impl FastHasher {
    #[inline]
    fn add(&mut self, word: u64) {
        self.0 = (self.0.rotate_left(5) ^ word).wrapping_mul(FACTOR);
    }
}

impl Hasher for FastHasher {
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let mut words = bytes.chunks_exact(8);
        for w in &mut words {
            self.add(u64::from_le_bytes(w.try_into().unwrap()));
        }
        let rest = words.remainder();
        if !rest.is_empty() {
            let mut last = [0u8; 8];
            last[..rest.len()].copy_from_slice(rest);
            self.add(u64::from_le_bytes(last));
        }
    }
    #[inline]
    fn write_u8(&mut self, n: u8) {
        self.add(n.into());
    }
    #[inline]
    fn write_u32(&mut self, n: u32) {
        self.add(n.into());
    }
    #[inline]
    fn write_u64(&mut self, n: u64) {
        self.add(n);
    }
    #[inline]
    fn write_usize(&mut self, n: usize) {
        self.add(n as u64);
    }
    /// The table takes its place from the low bits and a tag from the high ones; the product's low
    /// bits depend on few of the key's.
    #[inline]
    fn finish(&self) -> u64 {
        self.0.rotate_left(26)
    }
}
