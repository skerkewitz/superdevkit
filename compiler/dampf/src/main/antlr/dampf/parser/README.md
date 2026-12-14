# Vendored C grammar

`CLexer.g4` and `CParser.g4` come unchanged from
[antlr/grammars-v4](https://github.com/antlr/grammars-v4/tree/754339a6bf1e8e622fdce4e26dc846baee603ff4/c),
commit `754339a6bf1e8e622fdce4e26dc846baee603ff4`, under the BSD licence in their headers.
The support classes in `compiler/dampf/src/main/java/dampf/parser/` (`CLexerBase`, `CParserBase`, `Symbol`,
`SymbolTable`, `TypeClassification`) come from the same commit (`c/Java/`). They were written by Ken
Domino and the other contributors of grammars-v4 and carry no licence notice of their own there; the
BSD licence of the grammar files is Sam Harwell's and covers only those (see `NOTICE`). Changes:

- all support classes are in package `dampf.parser`;
- `CLexerBase` no longer runs a preprocessor: dampf runs its own and lexes its output;
- `CParserBase` no longer reads options from the `sun.java.command` system property;
- `CParserBase.EnterDeclaration` no longer declares struct and union tags as type names (C keeps
  tags in a namespace of their own; declaring them broke `typedef struct S {...} S;`);
- `SymbolTable` is `final`: its constructor calls `define`, which javac's `this-escape` check
  reports as long as a subclass could override it, and the build treats warnings as errors.
- `CLexer.g4`: the `Typeof_unqual` token's literals read `typeof_unqual` /
  `__typeof_unqual__` (upstream has `typeof_unequal` / `__typeof_unequal__`, a typo; the
  C23 keyword is `typeof_unqual`).
- `CLexer.g4`: the token for `nullptr` is named `Nullptr` (upstream has `Nulptr`, a typo).
- `CParser.g4`: `staticAssertDeclaration` accepts both the C11 spelling (`_Static_assert`)
  and the C23 spelling (`static_assert`); upstream has only the former.
- `CParserBase.IsStaticAssertDeclaration` routes both tokens to the declaration branch of
  `blockItem` (upstream recognises only the C23 spelling `static_assert` there).
- `CParser.g4`: `enumSpecifier`'s optional underlying type is written `: enumTypeSpecifier`,
  matching C23 (upstream drops the `:`, which makes `enum E : uint8_t { ... }` unparseable).
- `CParser.g4`: `typeofSpecifierArgument` lists `typeName` before `expression`, so
  ANTLR's prediction picks the type-name parse for `typeof(uint16_t)` and other typedef
  names; the expression branch still handles `typeof(var)`.
- `CParser.g4`: a function declarator's parameter list is optional
  (`'(' parameterTypeList? ')'`), so `f()` parses as `f(void)` in C23; upstream requires
  the parameter list, which rejects the C23 form.
- `CLexer.g4`: C23 digit separators — the integer-constant fragments accept an optional
  `'` between adjacent digits (`1'000`, `0xFF'FF`, `0b1010'1010`). Upstream has no
  separator.
- `CParser.g4`: `declaration` accepts a leading `attributeSpecifierSequence?` on the
  declaration-specifiers form, so `[[maybe_unused]] uint8_t x;` parses; upstream has
  leading attributes only on `functionDefinition`.
- `CParser.g4`: `attributeToken`'s vendor-prefixed form accepts `Asm` as the second
  component, so `[[dampf::asm("file.s")]]` parses (ANTLR lexes `asm` as the `Asm` token
  unconditionally, and C23 lets a vendor-prefixed attribute token be any
  identifier-shaped word, keyword or not).
- `CParser.g4`: `balancedToken`'s "any other token" alternative is spelled out as
  `~('(' | ')' | '[' | ']' | '{' | '}')`; upstream leaves it as a comment only, which
  rejected every attribute carrying a non-balanced token as an argument, such as
  `[[dampf::budget(1000)]]`.

The grammar parses C23 plus GNU extensions, which is far more than the dampf subset. That is on
purpose: the subset checker reports what is not supported, with a clear message, instead of a
parse error.
