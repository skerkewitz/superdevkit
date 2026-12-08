//! Minimal SNES target info needed by Schedule. Ported from
//! `dampf.target.SnesTarget.isPlainRegister`.
//!
//! A plain register is a mapped register of the PPU, the APU (through its ports), or the CPU
//! that does not touch RAM and does not start a DMA when written: $2100-$217F, $4200-$420A,
//! $420D and $4300-$437F, in the banks that have them. $2180 (WRAM port) and $420B/$420C
//! (MDMAEN/HDMAEN) are not plain — they write memory or start transfers.

pub fn is_plain_register(address: i64) -> bool {
    let bank = (address >> 16) & 0xFF;
    let a = address & 0xFFFF;
    let bank_ok = bank < 0x40 || (0x80..0xC0).contains(&bank);
    let addr_ok = (0x2100..=0x217F).contains(&a)
        || (0x4200..=0x420A).contains(&a)
        || a == 0x420D
        || (0x4300..=0x437F).contains(&a);
    bank_ok && addr_ok
}
