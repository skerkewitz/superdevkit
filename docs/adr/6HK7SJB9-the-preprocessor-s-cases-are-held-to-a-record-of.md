# ADR-6HK7SJB9: The preprocessor's cases are held to a record of dampf's output, written once

**Context.** `compiler/dampfr/frontend/fixtures/preprocess/cases.txt` has 132 cases of the preprocessor: the 21
of PreprocessTest and every error the preprocessor has (89 of the cases end in one). dampfrPreprocessDiff runs
them with LF and with CR LF line ends through both preprocessors and compares the text with its line markers,
or the error, byte for byte. Of them only PreprocessTest's are tests of their own (`frontend/tests/preprocess.rs`,
which compares tokens); for the other 111 the gate is the only check, and it goes with dampf (ADR-6HBNK8N7). In
two cases, `#if '\xg'` and `#if '\18'`, dampf's preprocessor crashes with a NumberFormatException where dampfr's
reports an error. When the plan of batch 6 was approved (2026-12-18), the user decided that those two are held to
dampfr's error, not to dampf's crash.

**Decision.** `fixtures/preprocess/expected.txt` holds, for every case where dampf does not crash, the text or
the error that dampf's preprocessor gives, with the case's folder written `<dir>` and that of dampf's own headers
`<headers>`. It is written once from dampf by `codegen/java-side/PreprocessCases.java` and never edited by hand.
`frontend/tests/preprocess_cases.rs` runs every case with LF and with CR LF line ends through dampfr's
preprocessor and compares with the record byte for byte; the two cases where dampf crashes are held to dampfr's
error, written in the test.

**Alternatives.**
- A hash of each output, as the generators' fixture (ADR-6HH0NE0Y): a failure could not show what differs, and
  the record is only 16 KB.
- clang as the reference, as OracleTest: clang's messages, line markers and spacing are not dampf's, and most
  cases are errors whose wording is dampf's own.
- Expectations written by hand in the test source, as `preprocess.rs` has them: 130 texts to copy, where a
  record from dampf is exact by construction.

**Consequences.** What dampf's preprocessor gives for these cases stays the reference after dampf is gone. A
deliberate change of the text or of a message rewrites the case's entry, from dampfr, in the same pull request,
and says why. `dampfrPreprocessDiff` can go once its other inputs are checked elsewhere (batch 6 of
`docs/test-migration.md`).
