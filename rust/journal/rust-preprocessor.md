# dampf's preprocessor in Rust

## Before

`rust/src/lex.rs` read `#define`, `#include` and `#if` while it made tokens, good enough for the exec
tests: macros were replaced in their text, a macro kept its first definition, `#undef` and `#error` did
nothing, `#` (a string of an argument) was an error, a directive that made no sense was skipped, and a
header was looked for in every folder above the source file.

## Now

`rust/src/pp/` is `dampf.frontend.pp`, class by class: `lexer.rs`, `expander.rs`, `condition.rs`,
`token.rs` (with `Macro`), `directives.rs` (`Preprocess` with its emitter) and `mod.rs`, the interface:

    pp::preprocess(source, &pp::Options { include_dirs, defines, headers_dir }) -> Result<String, pp::Error>

- `lex::lex` takes that text. It reads the line markers and nothing else of a preprocessor; about 600
  lines of `lex.rs` are gone.
- `stdint.h`, `dampf.h` and `string.h` are built in with `include_str!` from the compiler's resources,
  so there is one copy of them. A unit test fails when the folder gets a header that the list in
  `mod.rs` lacks. No other folder is searched but those of `-I`.
- `headers_dir` is the name the markers and messages give the folder of these three (`<dampf>`
  without it). Java names a folder that exists, the distribution's `include/`; the driver to come has
  to pass that one, or a debugger does not find the headers.
- `pp::Options::from_args` takes `-I`, `-D` and `--headers-dir` out of a command's arguments. `dampf-rs`,
  `rust-mir` and `rust-codegen` all use it. A program that includes the kit's headers now needs
  `-I lib/include`, as with dampf; the gates pass it.
- `dampf-rs preprocess` prints the text.

## The gate

`rustPreprocessDiff` (in `check`) compares text and errors byte for byte: 862 cases, 858 the same (614
texts, 244 errors), 4 where Java crashes (below). They are

- 264 from `rust/fixtures/preprocess/cases.txt`: 132 sources, with LF and with CR LF line ends. The
  first are those of `PreprocessTest`, copied by hand: a new test there needs its case here;
- 164 files, the ones `OracleTest` takes, with its include folders;
- 134 files of the 12 examples' SNES builds, with the folders and defines of the kit's build;
- 300 programs of `RandomMacros`. The seeds 1 to 20,000 were compared once and gave no difference
  (`-PppSeeds=N` takes N).

Ten faults put into the Rust code by hand: six were found at once, three needed a case of their own
(now in the file), and one cannot show, in Java either (two tokens `..`, which the lexer never makes).

## The examples' files

`dampf-rs ast-dump` over the 134 files of the examples' builds, each with the options of the kit's
build: 126 are accepted as they are, 105 before. The old code could not find the converted assets and
some of the kit's headers. The 8 left all stop at "non-constant initialiser", which is the parser's. That
says nothing about the code made from them: `compile` still takes one file.

## What is different from Java

- `#if '\xg'` and `#if '\18'` (an escape with wrong digits) crash dampf's preprocessor with a
  `NumberFormatException`. Rust reports `invalid character constant '\xg' in #if`. The gate lists these
  cases and only asks that Rust refuses them. Java was not changed.
- Two characters outside ASCII next to each other and outside of a string or comment: Java decides
  with `Character.isLetterOrDigit` whether a space goes between them, Rust with `char::is_alphabetic`,
  which is also true for a few marks and letter-like numbers. Such a program does not compile.
- Paths are handled as on Linux. On Windows Java writes `\` into the markers; the driver has to
  decide that when it gets there.
- A column counts the preprocessed text, as Java's does: a token after a macro on the same line is
  not where the file has it. The old code gave the invocation's column.
