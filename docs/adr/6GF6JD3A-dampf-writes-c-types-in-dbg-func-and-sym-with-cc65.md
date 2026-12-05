# ADR-6GF6JD3A: dampf writes C types in .dbg func and sym, with cc65 encoding

**Context.** `.dbg func` and `.dbg sym` lines carry a quoted "type" field, which ca65 validates
as a hex string. Up to dampf 0.10.2 dampf wrote `"00"` for every type (the type Mesen reads
today); cc65 encodes a C type as a sequence of hex bytes, one or more per type. M11 planned to
"fill what the format has" so a later MesenCE patch
([ADR-6F3CK1V6](6F3CK1V6-mesence-is-the-emulator-for-the-console-checks.md)) can show C types,
struct fields and locals in Mesen.

**Decision.** The naive backend writes cc65-style hex type codes in every `.dbg func` and
`.dbg sym`:

- `A0` void, `A1` bool,
- `81` uint8_t, `91` int8_t, `82` uint16_t, `92` int16_t, `83` uint32_t, `93` int32_t,
- `55 <inner>` a pointer to `<inner>`,
- `00` a compound type (struct, array) whose encoding is not built yet.

The encoder lives in `NaiveCodeGen.dbgType`. ca65 accepts hex strings of even length; the
generated code of every example and every execution test keeps assembling.

**Alternatives.** A plain-text C type like `"uint8_t"`: rejected because ca65 validates the
length and alphabet of the type field. Full cc65 struct and array encoding: deferred; it needs
more research into cc65's type codes (`T_ARRAY`, `T_STRUCT`, field offsets), and no Mesen patch
would read it yet. The MIR backend does not emit `.dbg func` or `.dbg sym` at all today, so
MIR-built ROMs still show no C symbols in Mesen; emitting them needs AST type information
threaded into `MirCodeGen` (which works on MIR, where sign is lost) and is left for a follow-up
commit. The `offs` field on csym for direct-page locals is also left for the follow-up: dampf's
locals have a frame offset the writer can surface once the MIR-to-C-type link is in place.

**Consequences.** Mesen still ignores the field today, so users see no change until the MesenCE
patch is in. `.dbg` hashes in `BackendOutputTest` (naive side) change and were recorded. The
MIR backend stays silent on csyms until the follow-up; a game that cares about C debugging
builds with the naive backend meanwhile. The small follow-ups named here are tracked as part
of the Mesen debugging work in [docs/roadmap.md](../roadmap.md) under "better C debugging in
Mesen".
