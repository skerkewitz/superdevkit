# ADR-6GKK31NY: dampf hints use C23 attribute spelling

**Context.** Three of dampf's hints decorate a function: `DAMPF_BUDGET(n)`, `DAMPF_INTERRUPT(kind)`
and `DAMPF_ASM("file.s")`. On `__DAMPF__` their macros expanded to GNU attributes:
`__attribute__((dampf_budget(1000)))` and so on. dampf's parser matched them with regular
expressions on the raw text of a `gnuAttribute` node. The GNU form predates dampf; C23's own
namespaced attribute form `[[vendor::name(args)]]` now does the same job in standard syntax,
and the subset already uses `[[nodiscard]]`, `[[fallthrough]]` and `[[maybe_unused]]` for the
three standard-attribute hints (ADR-6GH54YWC's cousins).

**Decision.** The three hints move to the C23 spelling on the dampf side:

- `DAMPF_BUDGET(n)` → `[[dampf::budget(n)]]`
- `DAMPF_INTERRUPT(kind)` → `[[dampf::interrupt(kind)]]`
- `DAMPF_ASM("file.s")` → `[[dampf::asm("file.s")]]`

The `DAMPF_*` macros stay — game code and tests write them, not the raw attribute — and expand
to the new form under `__DAMPF__`, to nothing on the PC. The old `__attribute__((dampf_*))`
spelling is no longer accepted: nothing in the kit wrote it by hand, and keeping two spellings
would mean two parsers.

Grammar deviation: `attributeToken` accepts `Identifier '::' Asm` as well as
`Identifier '::' Identifier`, so `dampf::asm` parses (ANTLR lexes `asm` as the `Asm`
token unconditionally, and C23 lets vendor-prefixed attribute tokens be any identifier-shaped
word, keyword or not). Listed in `compiler/src/main/antlr/dampf/parser/README.md`.

**Alternatives.**

- *Keep the GNU form.* It works, and dampf already has the regex. But the subset keeps
  pushing toward C23 (ADR-6GGQFFVD and the "Prefer C23 forms" sweep), and the `[[dampf::X]]`
  form fits the namespaced-attribute slot C23 was designed for. Vendor attributes a compiler
  does not recognise are ignored, so the PC compiler needs no macro wrapper at all for a
  future hint — though the existing macros still carry the "fact-checking assertion on the
  PC" story (docs/hints.md), and that keeps them useful.
- *Rename `DAMPF_ASM` to avoid the `asm` keyword conflict.* The macro name is user-facing; a
  rename would churn every example and test. A one-line grammar deviation to accept `Asm` in
  the attribute-token tail position is cheaper and the deviation is documented.

**Consequences.** `__attribute__((dampf_budget(...)))`, `__attribute__((dampf_interrupt(...)))`
and `__attribute__((dampf_asm(...)))` are no longer recognised; dampf reports the attribute as
unknown. The macro-mediated path is unaffected, which covers every call site in the kit.
Documentation shows the C23 spelling as the primary form.
