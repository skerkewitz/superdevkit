# ADR-6GK5F9HT: embed parameters: limit, prefix, suffix, if_empty

**Context.** ADR-6GHKSC00 brought `#embed` to dampf with the minimal form — the file
name alone — and deferred the C23 parameters as a follow-up (`Rejected to limit the
review surface`). The parameters have real use in game assets: trimming the tail of
a padded file, framing the bytes with a size word or a sentinel, handling the empty
case without a separate `#if`.

**Decision.** dampf accepts the four C23 standard `#embed` parameters:

- `limit(N)`: read at most N bytes (truncating the file; a larger `N` than the file
  has no effect). `N` is a decimal integer constant; a negative or non-integer value
  is an error.
- `prefix(tokens)`: the tokens are emitted before the bytes, when the (possibly
  limited) read is non-empty. Any preprocessor tokens are allowed; the usual spelling
  is a comma-terminated list that extends the array initializer.
- `suffix(tokens)`: same, emitted after the bytes.
- `if_empty(tokens)`: when the (possibly limited) read is empty, the embed expands to
  these tokens instead of nothing (and `prefix`/`suffix` are skipped).

Parameters may appear in any order and only once each; a repeated or unknown name is
rejected (`unknown #embed parameter 'X'`). Parsing is lexical: the parameter body
runs between the paired parentheses, with nested parens counted.

This record amends ADR-6GHKSC00's third decision point ("No parameters are supported
yet") and its "Implement limit(N) and the other parameters now" alternative. The rest
of 6GHKSC00 stands.

**Alternatives.**

- *Only `limit`.* The most-asked parameter; `prefix`/`suffix`/`if_empty` can wait.
  Rejected: the four parameters are one spec; implementing them together is less
  code than three successive PRs each re-touching `embed()`.
- *Also implement `__limit__`, `__prefix__`, `__suffix__` reserved names.* The C23
  standard reserves these for future vendor-prefixed spellings; dampf has no need
  for them. Rejected for now; easy to add later.

**Consequences.**

- Game code can embed a prefix byte count: `#embed "x.bin" prefix(sizeof("x.bin"),)`
  (not that useful, but shows the shape).
- `if_empty` removes the need for `#if __has_embed(...)`-style preprocessor
  arithmetic around optional assets; a sensible default comes for free.
- `limit(N)` lets a single packed file hold several resources read in slices across
  different translation units.
- The preprocessor's `embed()` handler grows by ~40 lines and one helper
  (`matchParen`); the token output shape is unchanged for the parameter-less form.
- Exec tests exist for the parameter-less form (`c23_embed.c`); unit tests in
  `PreprocessTest` cover each parameter individually.
