# ADR-6HBXCFGN: dampfr's emulator maps only LoROM, and HiROM comes back with the compiler that needs it

**Context.** dampf's emulator maps a cartridge as LoROM or as HiROM, from its header, and dampfr-emu was ported
with both. The kit builds LoROM only (ADR-6F0R6C4B). HiROM came in for the benchmark ROM of Calypsi, which is no
longer built or run, and no gate runs a HiROM. Moving dampf's tests to dampfr (ADR-6HBNK8N7) asked whether
MappingTest's HiROM case moves too (question 6 of `docs/test-migration.md`). The user decided it does not.

**Decision.** dampfr-emu maps every ROM as LoROM, and it has no HiROM detection or mapping. Its save RAM is the
LoROM one at banks `$70` to `$7D` that the header announces. Of MappingTest only the LoROM and save RAM cases
move to dampfr. dampf's emulator keeps its HiROM until dampf goes; dampfrEmuDiff runs only dampf's LoROMs, so
the two emulators still agree on all of them.

**Alternatives.**
- Keep HiROM in dampfr-emu and port its case: code and a test that nothing in the kit uses.

**Consequences.** A ROM made for HiROM runs wrongly in dampfr-emu, without a warning. A function or a constant
object is at most 32 KB (ADR-6F0R6C4B). If a game ever needs more, HiROM comes back in one change with the
compiler's ROM layout, the linker and the emulator.
