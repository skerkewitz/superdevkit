# The Rust compiler refuses what dampf refuses

dampf refuses C that would do something else on the PC than on the SNES, and warns about more. The
Rust compiler accepted a part of that without a word. It gives dampf's errors and warnings now, with
dampf's text, place and exit code. `rustRefusedDiff` compares them.

## What was missing

Measured before any change, on 1137 small programs: one or more for each place in Java that gives an
error or a warning, and the programs of Java's own tests of them.

| Before | Programs |
|---|---|
| the same output and exit code | 589 |
| refused by both, with another text, place or number of errors | 256 |
| accepted by Rust | 192 |
| the warnings differ (Rust had none of the front end's) | 55 |
| no C at all; the text is ANTLR's | 34 |
| refused by Rust, accepted by dampf | 6 |
| dampf itself ends with an exception | 5 |

Now all of them give the same output and exit code, except those with syntax errors (line and exit code
are the same) and dampf's own faults below. The cases have grown since. `rustRefusedDiff` compares 1350
programs: 1330 cases and files, among them the execution tests, and 20 random programs. A run with 200
random programs (`-PrefusedSeeds=100`) had no difference either. Rust refuses one program known that
dampf accepts, `_Alignof u`.

## One pass

dampf's `AstBuilder` types, checks, converts and folds while it walks over the syntax tree. So the first
error of a declaration is the first one in that order, and each declaration of a file gives its own.
Rust parsed first and checked afterwards; the same errors came out in another order, and one error hid
the rest of the file. No list of extra checks would have mended that, so the parser does now what
`AstBuilder` does, in its order. `check.rs` was left with the types of operations, the folding and the
check for recursion.

- After an error the parser goes on behind the declaration. `extent()` finds its end before it is read.
- A file that is no C gives only that error, as in dampf, where ANTLR reads the whole file first.
- `sizeof` of a type with another size on the PC is reported at the end of a file, for only then it is
  known that it was not the `sizeof a / sizeof a[0]` that dampf allows.
- `front_end::program`, which `build` uses, is strict. `parse::parse`, for `compile` and the unit tests,
  takes plain `int` and unused names as before, and knows the types of `<stdint.h>` without the header.

The column after a macro, which an older note says is counted differently, is the same now: both
count in the expanded line, and the gate compares columns.

## Panics that C could reach

| Program | Before | Now |
|---|---|---|
| `unreachable()` as the end of a function's code | panic in `timing.rs`, "the code of the last block falls through" | error at the `unreachable()` |
| a φ that names a block without a way to it | panic in `remove_unreachable` of `lower.rs` | compiles |
| `*(uint8_t *)w`, `w` of 16 bits or fewer | an internal message without a place (fault j) | the same at the function's place |
| `*p = *p`, `p` to an incomplete struct | compiled to nothing | "the size of struct s is unknown" |
| `v = (w = v)` with structs | "incompatible struct types", which is not the reason | "not supported yet: the value of a struct assignment" |

To look for more, 92 statements were filled with 106 operands each (`u = @;`, `--(@);`, `sv = @;` ...),
9752 programs, run by hand:

| 9752 programs | |
|---|---|
| refused by both, same output | 5227 |
| accepted by both, same ROM byte for byte | 4413 |
| no C: same line and exit code | 92 |
| dampf ends with an exception (faults d and j) | 20 |
| accepted by one only, or a panic | 0 |

The panics still in `lower.rs` state what the parser promises. No program is known that reaches one.

The older note counted 27 programs whose raw MIR differs because both branches of `?:` are the same
constant (`u ? 1 : 1`): dampf compares constants by identity and keeps a φ there. Nothing was
changed about that. It makes no difference in the code: `u ? 1 : 1` is among the 106 operands, and the
ROMs are the same.

## What still differs

- **Syntax errors** have ANTLR's words in dampf ("mismatched input ... expecting ..."). Rust has its own.
  The line and the exit code are the same.
- **Two kinds of error in one declaration.** Where a declaration has an error of meaning and behind it
  one of syntax, dampf reports only the syntax. Rust does not read on and reports the first.
- **Several `sizeof` errors in a file** come in no fixed order in dampf (it keeps them in a map by
  identity), so the cases have one each.
- **The spelling of a budget.** dampf takes decimal digits alone, with or without `u`, and reads them as a
  decimal number. Rust's parser sees the number, not its spelling: `DAMPF_BUDGET(0x1000)` and `(90'000)`
  compile, `(010000)` is 4096 and not 10000, and a number above 32 bits is refused. To mend it, a token
  needs its text.

## Faults of dampf itself

Found by the comparison. Java was not changed; its fixes are separate work after release 0.12.1. Until
then Rust copies a, b, c, e, f and i, so that the output can be compared, and each place says `Java fault`
and the letter in a comment, to be taken out together with Java's fix. In d, g, h and j Rust does something
else; `rust-codegen/fixtures/refused/expected-differences.txt` names those cases for the gate, where
any other difference fails. The programs are in `java-faults.txt` beside it. `AstBuilder` is meant where
no file is named.

### a) Names of a function with an error are reported again

```c
#include <stdint.h>
uint8_t u;
void first(uint8_t x) { nope(); u = x; }
void second(void) { }
void test_main(void) { second(); }
```
```text
a.c:3:25: error: implicit declaration of function 'nope'
a.c:3:20: error: unused parameter 'x': mark it [[maybe_unused]] to silence
```

`reportUnused` (1409) alone clears `possiblyUnused`, `read` and `written`, and a function with an error
never gets there. The parameters and variables it left are then reported by the next function that has no
error. Here `x` is used, but behind the error, where dampf did not read on. The catch in the loop over the
declarations (line 106) could clear the three.

### b) An enumerator behind a function with an error is not found

```c
#include <stdint.h>
void first(void) { nope(); }
enum late { LATE = 3 };
void test_main(void) { uint8_t x = LATE; (void)x; }
```
```text
a.c:2:20: error: implicit declaration of function 'nope'
a.c:4:36: error: 'LATE' is not declared
```

`blockScopes` is cleared only at the next function (1381). An enum at file scope goes into the innermost
block scope there is (369), here one of the failed function, and is thrown away with it. Clear
`blockScopes` in the same catch.

### c) `break` outside a loop is accepted

```c
#include <stdint.h>
void first(uint8_t x) { switch (x) { case 1: nope(); break; default: break; } }
void test_main(void) { break; }
```
```text
a.c:2:46: error: implicit declaration of function 'nope'
```

`breakDepth` is counted up at a loop or `switch` and down behind it (1816, 1845). An error between the two
leaves it raised for the rest of the program. The `break` in `test_main` should be a second error. Set it
to 0 in the same catch, or count down in a `finally`.

### d) An exception instead of an error

```c
#include <stdint.h>
#include <dampf.h>
struct s { uint8_t x; } v, w; struct open;
uint8_t a[3], u;
void f(uint8_t x) { u = x; ... }
void test_main(void) { f(1); }
```

| Instead of `...` | dampf | Rust |
|---|---|---|
| `v;` | Exception: no MIR type for struct s | compiles |
| `a;` | Exception: no MIR type for uint8_t[3] | compiles |
| `"abc";` | Exception: no MIR type for int8_t[4] | compiles |
| `(void)v;` | Exception: no MIR type for struct s | compiles |
| `v = (w = v);` | Exception: not an lvalue: Assign | "not supported yet: the value of a struct assignment" |
| `u = (w = v).x;` | Exception: not an lvalue: Assign | "'.' needs a struct that is a variable or an element" |
| `unreachable();` | Exception: the code of the last block falls through | "unreachable() cannot be the end of a function's code" |
| `if (x) unreachable();` | Exception: the code of the last block falls through | "unreachable() cannot be the end of a function's code" |
| `struct open *p = 0; *p = *p;` | Exception: MIR is broken | "the size of struct open is unknown" |
| `struct open o = { }; (void)&o;` | Exception: MIR is broken | "the size of 'o' is unknown" |
| `uint8_t e[] = { }; e[0] = 1;` | Exception: MIR is broken | "the size of 'e' is unknown" |

`Lower` asks for the MIR type of every expression used as a statement, and a struct or an array has none
(`Lower` 843). The value of a struct assignment is accepted by `assignConvert` and as the base of `.`, but
`Lower` has no code for it (820). An `unreachable()` at the end makes no code, and the code generator
finds that the last block runs on. Rust compiles `v;`, `a;`, `"abc";` and `(void)v;`, which are correct C
without effect, and has an error for the others. A local object of size 0 is copied from a template of 0
bytes, which the check of the MIR refuses.

### e) `sizeof` of an array type

```c
#include <stdint.h>
uint8_t u;
void test_main(void) { u = sizeof(uint8_t[3]); }
```
```text
a.c:3:35: error: 'uint8_t' is not declared
```

The grammar (`CParser.g4`) takes `sizeof (name)` for an expression in parentheses, and `sizeofTypedef`
puts only the plain name right, not `name[3]`. It is then an element of a variable `uint8_t`.

### f) An unnamed parameter loses its `volatile`

```c
#include <stdint.h>
void f(volatile uint8_t *);
void f(volatile uint8_t *p) { *p = 1; }
void test_main(void) { }
```
```text
a.c:3:6: error: conflicting types for 'f' (first declared at a.c:2:6)
```

`parameters` builds the pointer of an unnamed parameter with `new Type.Pointer(t)`, without the `volatile`
of the specifiers, which the branch for named ones and `typeName` keep.

### g) `_Alignof u` is the value of `u`

```c
#include <stdint.h>
uint8_t u = 7, v;
void test_main(void) { v = _Alignof u; }
```
```text
(compiles)
```

In `unary`, `_Alignof` before an expression without parentheses around a type falls to `return
unary(u.unaryExpression())`, which was written for `sizeof`. The operator is dropped. **Wrong code without
a message**: `v` gets 7 here, and 1 on the PC. `_Alignof(uint8_t)` is refused. Rust refuses both with "not
supported yet: '_Alignof'". This is the only program known that dampf accepts and Rust refuses.

### h) An array of an incomplete struct takes all memory

```c
struct open;
struct open x[] = { 1 };
```

dampf does not end until the memory is full. `aggregate` (1145) makes elements of an open array while
there are values left, and an element without fields takes none. Rust says "too many initializers", as
dampf does for `struct open x[2]`. It has no case in the gate, because dampf would not end;
`rust/tests/refused.rs` has it.

### i) An incomplete type passes with an empty initializer

```c
#include <stdint.h>
struct open;
struct open x = { };
struct open x[2] = { };
struct open x[] = { };
uint8_t x[] = { };
void f(void) { static struct open x = { }; }
```
```text
(compiles, each alone)
```

`globalVariable` and the static locals ask for the size only where there is no initializer (1012, 1576).
gcc refuses all but `uint8_t x[] = { };`. The object has no bytes, so `uint8_t x[] = { }; x[0] = 1;`
writes into its neighbour. Ask behind the initializer as well.

### j) A number of 8 or 16 bits as an address

```c
#include <stdint.h>
uint8_t u; uint16_t w = 0x1234;
void test_main(void) { u = *(uint8_t *)w; }
```
```text
Exception: the frame places of _test_main are wrong: _test_main: lda [dampf_frame+0],y reads byte 2 of %0 = load i16 @_w ...
```

The code generator lets the pointer keep the frame place of the number, but a pointer has a bank byte that
nobody writes there. `MirCodeGen` finds that itself (1387), so no wrong code comes out, but the message
says nothing to a user. `*(uint8_t *)0x1234` and an address of 32 bits work. Rust has the same code and
stops as well, with the place of the function.

## Every error and warning of dampf

One row for each place in Java. "Before" and "Now" say whether Rust gives the same text in the cases
that reach it; "partly": in some of them. "-": no program was found that reaches the place.

| Place in Java | Message | Before | Now | Cases |
|---|---|---|---|---|
| `AstBuilder.java:105` | not supported yet: inline assembly | no | yes | 1 |
| `AstBuilder.java:111` | sizeof … is … in dampf but … on the PC: … | partly | yes | 16 |
| `AstBuilder.java:165` | function '…' is called but never defined | yes | yes | 4 |
| `AstBuilder.java:170` | '…' is declared extern but never defined | yes | yes | 6 |
| `AstBuilder.java:173` | the size of '…' is unknown | partly | yes | 11 |
| `AstBuilder.java:237` | not supported yet: '…' | partly | yes | 22 |
| `AstBuilder.java:240` | more than one storage class | yes | yes | 3 |
| `AstBuilder.java:248` | not supported yet: '…' | partly | yes | 22 |
| `AstBuilder.java:255` | unknown type '…' | - | - | 0 |
| `AstBuilder.java:269` | not supported yet: '…' | partly | yes | 22 |
| `AstBuilder.java:273` | not supported yet: '…' | partly | yes | 22 |
| `AstBuilder.java:278` | '…' cannot be combined with a type name | no | yes | 2 |
| `AstBuilder.java:298` | 'long' is not supported: use int32_t or uint32_t (long is 64 bit on the PC) | partly | yes | 10 |
| `AstBuilder.java:300` | '…' is not supported: dampf has no floating point | no | yes | 5 |
| `AstBuilder.java:301` | '…' cannot be combined with another type: write plain '…' | no | yes | 2 |
| `AstBuilder.java:303` | not supported yet: type '…' | no | yes | 3 |
| `AstBuilder.java:307` | missing type (C99 has no implicit int) | no | yes | 4 |
| `AstBuilder.java:319` | '…' is not allowed: use … (plain C integer types differ between the PC and the SNES) | no | yes | 35 |
| `AstBuilder.java:357` | an enum's underlying type must be an integer type, not … | yes | yes | 3 |
| `AstBuilder.java:364` | unknown enum '…' | partly | yes | 4 |
| `AstBuilder.java:378` | the value of '…' must be an integer constant | yes | yes | 2 |
| `AstBuilder.java:383` | the value of '…' does not fit in an int | yes | yes | 2 |
| `AstBuilder.java:386` | the value of '…' does not fit in the enum's underlying type … | yes | yes | 3 |
| `AstBuilder.java:389` | '…' is already declared | partly | yes | 10 |
| `AstBuilder.java:413` | unions are not supported | yes | yes | 4 |
| `AstBuilder.java:423` | redefinition of struct … | yes | yes | 2 |
| `AstBuilder.java:430` | not supported yet: this kind of struct member | no | yes | 1 |
| `AstBuilder.java:439` | an anonymous member must be a complete struct | yes | yes | 3 |
| `AstBuilder.java:444` | duplicate field '…' (from anonymous struct) | no | yes | 1 |
| `AstBuilder.java:454` | bit fields are not supported | partly | yes | 3 |
| `AstBuilder.java:458` | field '…' has an incomplete type | yes | yes | 16 |
| `AstBuilder.java:462` | duplicate field '…' | yes | yes | 3 |
| `AstBuilder.java:508` | not supported yet: '…' on a pointer itself | partly | yes | 3 |
| `AstBuilder.java:513` | not supported yet: this kind of pointer | no | yes | 1 |
| `AstBuilder.java:518` | not supported yet: attributes and extensions in declarators | no | yes | 2 |
| `AstBuilder.java:530` | not supported yet: volatile variables (only pointers to volatile memory) | yes | yes | 5 |
| `AstBuilder.java:541` | not supported yet: this kind of declarator (function pointers, bit fields) | yes | yes | 4 |
| `AstBuilder.java:545` | not supported yet: this kind of array declarator | no | yes | 4 |
| `AstBuilder.java:549` | an array size must be a positive integer constant | yes | yes | 7 |
| `AstBuilder.java:565` | not supported yet: this kind of declarator (function pointers, bit fields) | yes | yes | 4 |
| `AstBuilder.java:574` | not supported yet: functions returning arrays | no | yes | 1 |
| `AstBuilder.java:580` | an array size must be a positive integer constant | yes | yes | 7 |
| `AstBuilder.java:585` | only the first dimension of an array may be left out | yes | yes | 3 |
| `AstBuilder.java:589` | not supported yet: this kind of array declarator | no | yes | 4 |
| `AstBuilder.java:593` | not supported yet: this kind of function declarator | no | yes | 2 |
| `AstBuilder.java:689` | DAMPF_BUDGET needs a number of master cycles | no | yes | 3 |
| `AstBuilder.java:696` | DAMPF_INTERRUPT needs 'nmi' or 'irq' | yes | yes | 4 |
| `AstBuilder.java:702` | DAMPF_ASM needs one string, the assembly file: DAMPF_ASM("asm/f.s") | yes | yes | 3 |
| `AstBuilder.java:708` | DAMPF_ASM: … | - | - | 0 |
| `AstBuilder.java:711` | DAMPF_ASM needs the name of the assembly file | yes | yes | 2 |
| `AstBuilder.java:714` | a function has at most one DAMPF_ASM | yes | yes | 1 |
| `AstBuilder.java:718` | not supported yet: attribute 'dampf::…' | no | yes | 2 |
| `AstBuilder.java:724` | not supported yet: attribute '…' | no | yes | 7 |
| `AstBuilder.java:745` | DAMPF_BUDGET belongs in front of a function definition | no | yes | 6 |
| `AstBuilder.java:746` | DAMPF_INTERRUPT belongs in front of a function definition | partly | yes | 9 |
| `AstBuilder.java:747` | DAMPF_ASM belongs on a function's definition after the parameter list | yes | yes | 5 |
| `AstBuilder.java:770` | the result of '…' is marked \[[nodiscard]] and must not be discarded | no | yes | 3 |
| `AstBuilder.java:817` | not supported yet: this kind of type name | yes | yes | 2 |
| `AstBuilder.java:827` | not supported yet: volatile values (only pointers to volatile memory) | yes | yes | 1 |
| `AstBuilder.java:834` | variadic functions are not supported | yes | yes | 2 |
| `AstBuilder.java:840` | missing parameter type | no | yes | 3 |
| `AstBuilder.java:847` | storage class on a parameter | yes | yes | 1 |
| `AstBuilder.java:853` | not supported yet: this kind of parameter | no | yes | 3 |
| `AstBuilder.java:866` | 'void' must be the only parameter | no | yes | 2 |
| `AstBuilder.java:876` | not supported yet: function pointers | yes | yes | 8 |
| `AstBuilder.java:886` | structs passed by value are not supported: pass a pointer | yes | yes | 2 |
| `AstBuilder.java:889` | a parameter cannot have type void | yes | yes | 1 |
| `AstBuilder.java:902` | not supported yet: this kind of declaration | no | yes | 1 |
| `AstBuilder.java:915` | not supported yet: this kind of typedef | yes | yes | 2 |
| `AstBuilder.java:923` | a function cannot have an initializer | no | yes | 1 |
| `AstBuilder.java:940` | conflicting types for '…' (first declared at …) | yes | yes | 11 |
| `AstBuilder.java:946` | '…' is already declared as a variable | yes | yes | 2 |
| `AstBuilder.java:960` | variable '…' has type void | yes | yes | 2 |
| `AstBuilder.java:965` | a constexpr object needs an initializer | yes | yes | 4 |
| `AstBuilder.java:968` | constexpr is only supported for scalar integer types | yes | yes | 6 |
| `AstBuilder.java:979` | '…' is already declared as a function | partly | yes | 4 |
| `AstBuilder.java:994` | redefinition of '…' (first defined at …); declare it extern in all files but one | yes | yes | 3 |
| `AstBuilder.java:1002` | an extern declaration cannot have an initializer | yes | yes | 1 |
| `AstBuilder.java:1005` | '…' is initialised twice | yes | yes | 1 |
| `AstBuilder.java:1013` | the size of '…' is unknown | partly | yes | 11 |
| `AstBuilder.java:1025` | the initializer of a constexpr object must be a constant | - | - | 0 |
| `AstBuilder.java:1053` | conflicting types for '…' (first declared at …) | yes | yes | 11 |
| `AstBuilder.java:1094` | string literal does not fit | yes | yes | 2 |
| `AstBuilder.java:1102` | an array or struct needs a brace initializer | yes | yes | 5 |
| `AstBuilder.java:1111` | not supported yet: designated initializers | yes | yes | 2 |
| `AstBuilder.java:1120` | a scalar needs exactly one initializer | yes | yes | 3 |
| `AstBuilder.java:1127` | too many initializers | yes | yes | 11 |
| `AstBuilder.java:1154` | only the outermost array may leave its size out | - | - | 0 |
| `AstBuilder.java:1193` | the initializer of a static object must be a constant | yes | yes | 9 |
| `AstBuilder.java:1199` | the initializer of a static pointer must be a constant address | yes | yes | 4 |
| `AstBuilder.java:1330` | not supported yet: old-style (K&R) parameter declarations | no | yes | 1 |
| `AstBuilder.java:1333` | missing return type (C99 has no implicit int) | no | yes | 1 |
| `AstBuilder.java:1340` | DAMPF_ASM belongs on a function's definition after the parameter list | yes | yes | 5 |
| `AstBuilder.java:1344` | a function definition cannot be a typedef | no | yes | 1 |
| `AstBuilder.java:1355` | expected a function | no | yes | 1 |
| `AstBuilder.java:1358` | structs returned by value are not supported | yes | yes | 1 |
| `AstBuilder.java:1362` | redefinition of '…' (first defined at …) | yes | yes | 5 |
| `AstBuilder.java:1369` | an interrupt handler must be 'void …(void)' (DAMPF_INTERRUPT) | yes | yes | 5 |
| `AstBuilder.java:1386` | parameter name missing in a function definition | no | yes | 1 |
| `AstBuilder.java:1390` | duplicate parameter '…' | yes | yes | 1 |
| `AstBuilder.java:1419` | … '…' is assigned but never read… | no | yes | 13 |
| `AstBuilder.java:1422` | unused … '…'… | partly | yes | 57 |
| `AstBuilder.java:1444` | attribute '…' belongs in front of the function, not after the parameter list | no | yes | 2 |
| `AstBuilder.java:1446` | DAMPF_BUDGET belongs in front of a function definition | no | yes | 6 |
| `AstBuilder.java:1447` | DAMPF_INTERRUPT belongs in front of a function definition | partly | yes | 9 |
| `AstBuilder.java:1449` | a function has at most one DAMPF_ASM | yes | yes | 1 |
| `AstBuilder.java:1497` | '\[[…]];' has no meaning as a declaration on its own | no | yes | 2 |
| `AstBuilder.java:1499` | not supported yet: this kind of declaration | no | yes | 1 |
| `AstBuilder.java:1515` | static_assert needs a compile-time constant condition | yes | yes | 2 |
| `AstBuilder.java:1519` | static assertion failed… | yes | yes | 7 |
| `AstBuilder.java:1527` | not supported yet: 'extern' inside a function | yes | yes | 1 |
| `AstBuilder.java:1535` | not supported yet: function declarations inside a function | yes | yes | 1 |
| `AstBuilder.java:1539` | not supported yet: typedef inside a function | yes | yes | 1 |
| `AstBuilder.java:1542` | variable '…' has type void | yes | yes | 2 |
| `AstBuilder.java:1545` | redeclaration of '…' | yes | yes | 1 |
| `AstBuilder.java:1551` | a constexpr object needs an initializer | yes | yes | 4 |
| `AstBuilder.java:1554` | constexpr is only supported for scalar integer types | yes | yes | 6 |
| `AstBuilder.java:1569` | the size of '…' is unknown | partly | yes | 11 |
| `AstBuilder.java:1577` | the size of '…' is unknown | partly | yes | 11 |
| `AstBuilder.java:1636` | 'break' outside a loop or switch | yes | yes | 1 |
| `AstBuilder.java:1642` | 'continue' outside a loop | partly | yes | 3 |
| `AstBuilder.java:1647` | not supported yet: '…' | partly | yes | 22 |
| `AstBuilder.java:1652` | 'return' without a value in a function returning … | yes | yes | 1 |
| `AstBuilder.java:1657` | 'return' with a value in a void function | yes | yes | 3 |
| `AstBuilder.java:1679` | not supported yet: '…' labels that are not directly in the switch body | yes | yes | 4 |
| `AstBuilder.java:1681` | not supported yet: labels and goto | partly | yes | 4 |
| `AstBuilder.java:1683` | not supported yet: this statement | no | yes | 1 |
| `AstBuilder.java:1791` | not supported yet: the comma operator | no | yes | 11 |
| `AstBuilder.java:1828` | not supported yet: a switch body that is not a block | no | yes | 2 |
| `AstBuilder.java:1865` | implicit fallthrough into …: terminate the case with 'break', 'return', 'unreachable()' or mark it \[[fallth... | no | yes | 6 |
| `AstBuilder.java:1902` | a case label must be an integer constant | yes | yes | 1 |
| `AstBuilder.java:1905` | case … on a plain char: …; only case values from 0 to 127 are allowed, or switch on (uint8_t) | no | yes | 2 |
| `AstBuilder.java:1910` | more than one default label | yes | yes | 1 |
| `AstBuilder.java:1910` | duplicate case value … | yes | yes | 3 |
| `AstBuilder.java:1928` | not supported yet: the comma operator | no | yes | 11 |
| `AstBuilder.java:1950` | not supported yet: compound assignment to an lvalue with side effects | yes | yes | 1 |
| `AstBuilder.java:1958` | the left side of an assignment must be a variable or an element | partly | yes | 8 |
| `AstBuilder.java:1961` | arrays cannot be assigned | partly | yes | 7 |
| `AstBuilder.java:1985` | the branches of ?: must both be numbers or pointers | yes | yes | 5 |
| `AstBuilder.java:2039` | operator '…' is not supported yet | no | yes | 2 |
| `AstBuilder.java:2122` | operator '…' does not work on pointers | yes | yes | 5 |
| `AstBuilder.java:2128` | a pointer can only be compared with a pointer or 0 | yes | yes | 2 |
| `AstBuilder.java:2136` | arithmetic on a pointer to an incomplete type | yes | yes | 6 |
| `AstBuilder.java:2164` | cannot cast to … | yes | yes | 1 |
| `AstBuilder.java:2179` | a cast to … needs a value of that type or a constant that is one of its enumerators, not … (enum objects ho... | no | yes | 5 |
| `AstBuilder.java:2204` | not supported yet: '…' | partly | yes | 22 |
| `AstBuilder.java:2208` | sizeof of an incomplete type | yes | yes | 3 |
| `AstBuilder.java:2217` | sizeof of an incomplete type | yes | yes | 3 |
| `AstBuilder.java:2235` | not supported yet: this expression | no | yes | 4 |
| `AstBuilder.java:2243` | sizeof of an incomplete type | yes | yes | 3 |
| `AstBuilder.java:2256` | '…' needs a number or a pointer | yes | yes | 1 |
| `AstBuilder.java:2275` | '&' needs a variable or an element | yes | yes | 4 |
| `AstBuilder.java:2282` | '*' needs a pointer | yes | yes | 2 |
| `AstBuilder.java:2285` | cannot dereference a void pointer | yes | yes | 2 |
| `AstBuilder.java:2309` | operator '…' is not supported yet | no | yes | 2 |
| `AstBuilder.java:2333` | unreachable() takes no arguments | yes | yes | 2 |
| `AstBuilder.java:2338` | unknown hint '…' | no | yes | 2 |
| `AstBuilder.java:2341` | DAMPF_RANGE needs three arguments: a variable, the lowest and the highest value | yes | yes | 2 |
| `AstBuilder.java:2347` | DAMPF_RANGE needs a local variable or parameter of an integer type | yes | yes | 5 |
| `AstBuilder.java:2353` | the bounds of DAMPF_RANGE must be constants | yes | yes | 3 |
| `AstBuilder.java:2356` | DAMPF_RANGE: … is outside the range of … | yes | yes | 3 |
| `AstBuilder.java:2361` | DAMPF_RANGE: the lowest value is above the highest | yes | yes | 2 |
| `AstBuilder.java:2373` | SDEVKIT_IRQ_HDMA needs two arguments: the channels (SDEVKIT_HDMA_CHANNELn or'ed) and the bytes they write o... | no | yes | 1 |
| `AstBuilder.java:2377` | SDEVKIT_IRQ_HDMA belongs in the IRQ handler (DAMPF_INTERRUPT(irq) void game_irq(void)) | no | yes | 1 |
| `AstBuilder.java:2383` | SDEVKIT_IRQ_HDMA: the … must be a constant from 0 to 255 | no | yes | 4 |
| `AstBuilder.java:2409` | not supported yet: compound literals | yes | yes | 2 |
| `AstBuilder.java:2430` | not supported yet: calls through expressions | no | yes | 2 |
| `AstBuilder.java:2450` | '->' needs a pointer to a struct | partly | yes | 3 |
| `AstBuilder.java:2458` | '…' needs a struct | yes | yes | 2 |
| `AstBuilder.java:2462` | struct … has no field '…' | yes | yes | 4 |
| `AstBuilder.java:2473` | '…' needs a number or a pointer | yes | yes | 1 |
| `AstBuilder.java:2485` | not supported yet: calling the result of an expression | yes | yes | 2 |
| `AstBuilder.java:2486` | not supported yet: postfix '…' | - | - | 0 |
| `AstBuilder.java:2512` | '[]' needs an array or a pointer | yes | yes | 1 |
| `AstBuilder.java:2515` | indexing an array of incomplete type | yes | yes | 4 |
| `AstBuilder.java:2527` | … takes one argument (a condition) | no | yes | 2 |
| `AstBuilder.java:2531` | …'s condition must be a scalar | yes | yes | 2 |
| `AstBuilder.java:2537` | implicit declaration of function '…' | partly | yes | 9 |
| `AstBuilder.java:2540` | '…' is not a function | partly | yes | 3 |
| `AstBuilder.java:2543` | calls to functions that return a struct by value are not supported | yes | yes | 3 |
| `AstBuilder.java:2546` | '…' takes … argument(s), not … | yes | yes | 3 |
| `AstBuilder.java:2575` | not supported yet: function pointers | yes | yes | 8 |
| `AstBuilder.java:2577` | '…' is not declared | partly | yes | 10 |
| `AstBuilder.java:2600` | not supported yet: this predefined constant | - | - | 0 |
| `AstBuilder.java:2602` | not supported yet: this constant | no | yes | 5 |
| `AstBuilder.java:2613` | not supported yet: this expression | no | yes | 4 |
| `AstBuilder.java:2634` | _Generic has two associations for type … | no | yes | 3 |
| `AstBuilder.java:2640` | _Generic has more than one default | no | yes | 3 |
| `AstBuilder.java:2647` | _Generic has no association for type … and no default | yes | yes | 3 |
| `AstBuilder.java:2668` | _Generic has two associations for type … | no | yes | 3 |
| `AstBuilder.java:2674` | _Generic has more than one default | no | yes | 3 |
| `AstBuilder.java:2681` | _Generic has no association for type … and no default | yes | yes | 3 |
| `AstBuilder.java:2687` | not supported yet: _Generic branch in a call position must be a plain function name | no | yes | 3 |
| `AstBuilder.java:2691` | '…' is not a function | partly | yes | 3 |
| `AstBuilder.java:2704` | (a string with an escape dampf does not have) | no | yes | 3 |
| `AstBuilder.java:2746` | the 'l' suffix is not supported: on the PC it makes a 64-bit long | yes | yes | 5 |
| `AstBuilder.java:2768` | integer constant '…' is too large | no | yes | 4 |
| `AstBuilder.java:2776` | integer constant '…' does not fit in 32 bits (on the PC it would be a 64-bit long) | no | yes | 6 |
| `AstBuilder.java:2784` | wide character constants are not supported | no | yes | 1 |
| `AstBuilder.java:2803` | character constant … is not supported | no | yes | 2 |
| `AstBuilder.java:2807` | multi-character constants are not supported | no | yes | 1 |
| `AstBuilder.java:2810` | character constants above 127 are not supported (their value depends on the signedness of char) | no | yes | 3 |
| `AstBuilder.java:2846` | … from '…' to '…' changes value from '…' to '…' [-Woverflow] | partly | yes | 56 |
| `AstBuilder.java:2880` | 'nullptr' can only be converted to a pointer or to 'bool', not to … | no | yes | 6 |
| `AstBuilder.java:2885` | a pointer cannot be assigned to an integer without a cast | yes | yes | 11 |
| `AstBuilder.java:2888` | an object of type … takes only its enumerators and values of …, not … (dampf keeps enum objects in fewer by... | no | yes | 20 |
| `AstBuilder.java:2901` | an integer cannot be assigned to a pointer (only the constant 0) | yes | yes | 7 |
| `AstBuilder.java:2907` | incompatible struct types | partly | yes | 3 |
| `AstBuilder.java:2911` | cannot assign a value of type … to … | - | - | 0 |
| `AstBuilder.java:2948` | '…' cannot be used on an object of type …: it takes only its enumerators and values of … (ADR-6FKZFDJ3) | no | yes | 4 |
| `AstBuilder.java:2963` | a pointer to … cannot become a pointer to …: enum objects take only their enumerators (ADR-6FKZFDJ3) | no | yes | 6 |
| `AstBuilder.java:2984` | a void value is used | yes | yes | 9 |
| `AstBuilder.java:2984` | a number is needed here, not … | partly | yes | 19 |
| `AstBuilder.java:2993` | a number or a pointer is needed here, not … | yes | yes | 13 |
| `AstBuilder.java:3014` | a void value is used | yes | yes | 9 |
| `AstBuilder.java:3014` | a number is needed here, not … | partly | yes | 19 |
| `AstBuilder.java:3046` | …: use uint8_t or int8_t for a number, or cast the char: (uint8_t)… | no | yes | 43 |
| `AstBuilder.java:3052` | a cast of a plain char to … depends on whether char is signed, which differs between PCs: cast to uint8_t o... | no | yes | 4 |
| `CallGraph.java:71` | recursion is not supported: … | yes | yes | 4 |
| `CallGraph.java:91` | the entry function '…' cannot be an interrupt handler (DAMPF_INTERRUPT) | yes | yes | 2 |
| `CallGraph.java:101` | '…' is a second … handler; the first is '…' at … | yes | yes | 2 |
| `CallGraph.java:108` | '…' is … (DAMPF_INTERRUPT): the hardware calls it, C code cannot | yes | yes | 2 |
| `MirCodeGen.java:204` | '…' is … bytes; objects can be at most 32 KB (docs/memory-map.md) | without a place | yes | 2 |
| `VariableBanks.java:74` | the variables need … bytes, more than RAM holds: … | no | yes | 2 |
| `Compiler.java:228` | entry function '…' is not defined | yes | yes | 3 |
| `Compiler.java:364` | the variables need … bytes, more than RAM holds: … | no | yes | 2 |
| `Compiler.java:465` | '…' is written in assembly (…) and reached from … '…': an assembly function assumes the direct page 0 and t... | yes | yes | 1 |
| `NaiveCodeGen.java:249` | the entry function '…' must be 'void …(void)' (or 'int main(void)', whose result is ignored) | yes | yes | 3 |

These belong to other parts of the port:

| Place in Java | What | Where |
|---|---|---|
| `frontend.pp` | the preprocessor's errors | in Rust since #243, compared by `rustPreprocessDiff` |
| `Parser.java:58` | ANTLR's syntax errors | here; line and exit code |
| `Main.java`, `ConfigFile` | wrong arguments | in Rust since #245 (`rust-driver.md`) |
| `Compiler.java:439`, `447`; `asm.AsmFunction`, `asm.AsmFunctions` | functions in assembly, and their check against C | `rust-asm-check` |
| `Compiler.java:494` to `506` | the time of an IRQ handler | `rust-timing-report` |
| `Compiler.java:540` to `557` | `DAMPF_BUDGET` | `rust-timing-report` |
