# The C that real programs use

The examples of the kit (`examples/`, 12 programs) are the first real programs the Rust compiler
was given. None of them compiled. This is what stopped them, and what the frontend looks like now.

## What was wrong

1. **An array sized by its initialiser could have size 0. Wrong code, without a message.**
   `static uint8_t a[] = { 0, 0, 0 };` in a function took no memory, so it lay on its neighbour.
   The size was filled in at file scope only, and there in one of several places. Now one function
   (`complete`) does it for global, static and automatic arrays, for strings, for arrays of
   structs and of arrays.
2. **A local whose address was taken under a cast was kept as a value.** `(const uint8_t *)&a`
   panicked in Lower. `collect_address_taken_expr` did not look into the nodes that carry a name
   and operands (casts of pointers, differences of pointers, branch hints). It does, and its match
   has no `_` arm any more: a new kind of expression does not compile until somebody decides.
3. **Constant expressions knew a few operators.** There were four evaluators, for array sizes,
   initialisers, enumerators and case labels, each with its own gaps (`? :`, comparisons, casts,
   `sizeof`, enumerators). There is one now, the checker's `fold`, and it computes in the types of
   C, as Java's `AstBuilder.fold` does.
4. **A parameter named like a function was taken for the function.** Functions had a table of
   their own that was asked first. Variables, enumerators and functions share C's one name space
   now, with a scope for each block.
5. **Declarators were patterns.** `(*stage)[COLS + 1]` was known as a parameter and nowhere else.
   `declarator` follows C's grammar, so it works wherever a declaration does.

After these five came smaller gaps of the same kind: types of expressions inside `sizeof`,
`typeof` and `_Generic`, `&s.member` in an initialiser, a declaration inside a `switch`,
initialisers without the inner braces, `++` through a pointer that is stepped.

## Why the parser was rewritten

The old parser built nodes without types, and the checker gave them theirs later. But C needs the
type of an expression while parsing (`sizeof`, array sizes, `_Generic`, `typeof`), so the parser
guessed, and each guess was a special case. Now the parser gives every node its C type when it
makes it, and the checker only adds conversions and folds. The parser asks the checker for the
value of a constant (`const_int`). That removed more code than it added.

Lower relies on what comes out: a program the frontend lets through has no void, struct or array
where a number is needed, no unknown size and no unknown name.

## Refusing instead of guessing

`rust/tests/refused.rs` has about 60 programs the frontend must refuse, with the message (Java's
where Java has one) and the line. Two wider comparisons with Java were run by hand: 184 wrong
programs, and 78 contexts times 92 operands (7176 programs, `u = @;`, `--@;`, `sv = @;` ...). They
found one panic, `--array;`, which is an error now. After that:

| 7176 programs | |
|---|---|
| refused by both | 4041 |
| accepted by both, same raw MIR | 2813 |
| accepted by both, another raw MIR | 31 |
| accepted by Rust only | 291 |
| panics | 0 |

- The 31: in 27 both branches of `?:` are the same constant and Java's raw MIR keeps the φ (it
  compares constants by identity); the optimised MIR was the same in the 11 looked at. In 4 a
  string literal is written to, which C leaves undefined; Java makes the literal twice.
- The 291 are rules Java has to keep a program the same on the PC, or warnings it treats as
  errors: unused variables, `sizeof` of a pointer, plain `char` as a number, other values in enum
  objects, `nullptr` to an integer, overflow in a constant. The Rust frontend does not have them
  yet. None changes the code of a program Java accepts. For 39 of them Java itself ends with an
  exception (`arr;` as a statement), and Rust evaluates nothing.

## Panics left in Lower

None is known to be reachable from C. They state what the frontend promises:

- `mtype_of` of an array or struct; `no MIR type for N-bit int`
- `convert from`, `to-enum from`: a number is refused earlier where there is none
- `not an lvalue`; `the address of SSA variable`
- `case label outside a switch body`; `break` and `continue` outside a loop
- `indirect Call`; `LvalueCompoundAssign` in an expression; `Unsupported Expr`
- the `expect("... value")` on operands: the operand is void
- `not a comparison`, `not a non-comparison binary`: the caller has looked

## For the code generation

`rustFrameLayoutDiff` does not match Java on `expression_types`: from `%90` on, some values of
`test_main` have other places in the dump. The finished code is the same, optimised and not, so
the test is in every list but that one. Not looked into here.

## A bug in dampf itself

The test of array sizes found that Java dampf copies a constant of 8 bytes or more from the wrong
bank: `copy = table[1];` with a `static const` table of structs, or an automatic array with an
initialiser. `MVN` is given bank $7E for a source in ROM. Rust has the same code and the same
bug. It is fixed in both on the branch `fix-rom-copy-bank`; `array_sizes.c` stays below 8 bytes.
