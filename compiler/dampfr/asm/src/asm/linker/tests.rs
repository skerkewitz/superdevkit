use super::*;
use crate::asm::assembler::assemble;

#[test]
fn link_tiny_assembly() {
    let src = concat!(
        "        .export dampf_entry\n",
        "dampf_entry = _main\n",
        "        .segment \"STARTUP\"\n",
        "_main:\n",
        "        rtl\n",
    );
    let obj = assemble("t.s", src, &[]).unwrap();
    let banks: Vec<Vec<String>> = vec![vec![]];
    let image = link(vec![obj], &banks).unwrap();
    // ROM padded to 1 bank = 32KB.
    assert_eq!(image.rom.len(), 0x8000);
    // At offset 0 (bank $80, start of STARTUP), we expect 0x6B (RTL).
    assert_eq!(image.rom[0], 0x6B);
}
