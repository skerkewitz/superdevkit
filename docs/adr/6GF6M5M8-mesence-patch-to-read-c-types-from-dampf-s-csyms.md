# ADR-6GF6M5M8: MesenCE patch to read C types from dampf's csyms is upstream work

**Context.** M11 planned to patch MesenCE, the maintained fork of Mesen
([ADR-6F3CK1V6](6F3CK1V6-mesence-is-the-emulator-for-the-console-checks.md)), to read the
richer `.dbg` csym records dampf now writes (ADR-6GF6JD3A): the cc65-style hex type codes in
the `type` field, and later the `sc` storage class and the `offs` offset for direct-page
locals. Mesen today reads only the csym's `name` and `sym` fields and ignores `type`, `sc`,
and `offs`; variables show up without their C type, and function locals are not shown at all.
NES developers who use cc65 would gain from the same patch, since cc65 fills these fields the
same way.

**Decision.** The MesenCE patch stays as upstream work in the MesenCE repository. The repository
of superdevkit holds the dampf side only (dampf writes the type codes; see ADR-6GF6JD3A); the
patch itself is out of scope here because MesenCE has its own build, tests and reviewers.

What the patch has to do, so the next step in MesenCE (or a parallel fork) can pick it up:

- Parse the `type` field of `csym` as a cc65 type descriptor (hex string, bytes decoded
  left-to-right). Primitive codes: `A0` void, `A1` bool, `81` uint8_t, `91` int8_t,
  `82` uint16_t, `92` int16_t, `83` uint32_t, `93` int32_t. `55 <inner>` is a pointer; the inner
  bytes are another type descriptor. `00` is a compound type dampf has not encoded yet (fall
  back to "unknown" in the UI).
- Show the decoded C type next to the variable in the C debugger view; respect the type's byte
  width for memory inspection (a `uint16_t` shows two bytes, a pointer four at long addressing,
  two at direct-page addressing).
- Read the `sc` field (`ext` global, `static` function-local) for the scope the symbol belongs
  to, and `offs` on direct-page locals (when dampf starts writing it) so the right memory
  address is used instead of the symbol's compile-time address.

**Alternatives.** A standalone external tool that reads dampf's `.dbg` file and feeds Mesen
through its scripting API, bypassing the built-in C debugger. Rejected: it duplicates what
MesenCE already does for cc65 and leaves the UX fragmented; a patch upstream helps every cc65
user too. Keep writing `"00"` in dampf and never patch Mesen. Rejected: without the patch,
Mesen users see no C types; dampf writes the data for free once the encoder is in place, so
the marginal cost of also writing it is near zero.

**Consequences.** M11 of the roadmap is done on the dampf side (type codes, frame budget, hot
lines in the report, budget error, budgeted-function emulator checks); the Mesen side is
tracked here and in `docs/roadmap.md` under "open without a milestone", taken up when the
MesenCE patch is submitted. Until then, Mesen users see variables with their names and raw
bytes, as before; the extra type bytes dampf writes are ignored silently, as they are today.
