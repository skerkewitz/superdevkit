package dampf.frontend;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import dampf.Compiler;
import dampf.ast.Program;
import dampf.ast.Type;
import dampf.ast.Variable;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.HexFormat;
import java.util.List;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

class AstBuilderTest {
    @TempDir
    Path tmp;

    private Program build(String code) throws IOException, CompileError {
        Path f = tmp.resolve("t.c");
        Files.writeString(f, code);
        return Compiler.frontEnd(new Compiler.Options(List.of(f), List.of(), List.of(), "test_main", tmp.resolve("t.sfc")));
    }

    private CompileError fails(String code) {
        return assertThrows(CompileError.class, () -> build(code));
    }

    private Program buildFiles(String... codes) throws IOException, CompileError {
        List<Path> files = new java.util.ArrayList<>();
        for (int i = 0; i < codes.length; i++) {
            Path f = tmp.resolve("f" + i + ".c");
            Files.writeString(f, codes[i]);
            files.add(f);
        }
        return Compiler.frontEnd(new Compiler.Options(files, List.of(tmp), List.of(), "test_main", tmp.resolve("t.sfc")));
    }

    @Test
    void rangeHintsAreCheckedWhenTheyAreRead() {
        String head = "#include <stdint.h>\n#include <dampf.h>\nuint8_t g;\n";
        assertTrue(fails(head + "void f(void) { DAMPF_RANGE(g, 0, 3); }\n").diagnostics().getFirst().message()
                .contains("DAMPF_RANGE needs a local variable or parameter of an integer type"));
        assertTrue(fails(head + "void f(uint8_t a) { DAMPF_RANGE(a, 0, g); }\n").diagnostics().getFirst().message()
                .contains("the bounds of DAMPF_RANGE must be constants"));
        assertTrue(fails(head + "void f(uint8_t a) { DAMPF_RANGE(a, 5, 3); }\n").diagnostics().getFirst().message()
                .contains("the lowest value is above the highest"));
        assertTrue(fails(head + "void f(uint8_t a) { DAMPF_RANGE(a, 0, 300); }\n").diagnostics().getFirst().message()
                .contains("300 is outside the range of uint8_t"));
    }

    @Test
    void typedefMayHaveTheNameOfItsStructTag() throws Exception {
        Program p = build("""
                #include <stdint.h>
                typedef struct Bubble { int16_t x; } Bubble;
                typedef struct Pair Pair;
                struct Pair { Bubble a, b; };
                Bubble one; Pair two; struct Bubble three;
                """);
        assertEquals(3, p.globals().size());
    }

    @Test
    void aGlobalDefinedInTwoFilesIsAnError() throws Exception {
        CompileError e = assertThrows(CompileError.class, () -> buildFiles(
                "#include <stdint.h>\nuint8_t phase;\n", "#include <stdint.h>\nuint8_t phase;\n"));
        String msg = e.diagnostics().getFirst().message();
        assertTrue(msg.contains("redefinition of 'phase' (first defined at"), msg);
        // the same through a header both files include
        Files.writeString(tmp.resolve("g.h"), "#include <stdint.h>\nuint8_t shared;\n");
        assertThrows(CompileError.class, () -> buildFiles("#include \"g.h\"\n", "#include \"g.h\"\n"));
        // fine: repeated in one file, extern in the other, static in both
        buildFiles("#include <stdint.h>\nuint8_t a; uint8_t a = 1; static uint8_t s;\n",
                "#include <stdint.h>\nextern uint8_t a; static uint8_t s;\n");
    }

    @Test
    void stdintTypesMeanWhatTheyMeanOnThePc() throws Exception {
        Program p = build("""
                #include <stdint.h>
                int8_t a; uint8_t b; int16_t c; uint16_t d;
                """);
        assertEquals(List.of(Type.I8, Type.U8, Type.I16, Type.U16), p.globals().stream().map(Variable::type).toList());
    }

    @Test
    void rejectsPlainIntWithTheFixedWidthReplacement() {
        CompileError e = fails("unsigned short x;\n");
        String msg = e.diagnostics().getFirst().message();
        assertTrue(msg.contains("'unsigned short' is not allowed: use uint16_t"), msg);
        assertEquals(1, e.diagnostics().getFirst().pos().line());
    }

    @Test
    void rejectsLong() {
        assertTrue(fails("long x;\n").getMessage().contains("64 bit on the PC"));
    }

    @Test
    void rejectsLargeDecimalConstantsThatAreLongOnThePc() {
        assertTrue(fails("#include <stdint.h>\nuint16_t x = 3000000000;\n").getMessage().contains("64-bit long"));
    }

    @Test
    void namesTheCycleOfARecursion() {
        CompileError e = fails("""
                #include <stdint.h>
                static void pop_chain(void);
                static void update_bubble(void) { pop_chain(); }
                static void pop_chain(void) { update_bubble(); }
                void test_main(void) { update_bubble(); }
                """);
        assertTrue(e.getMessage().contains("recursion is not supported: pop_chain → update_bubble → pop_chain"), e.getMessage());
    }

    @Test
    void reportsCallsToFunctionsThatAreNeverDefined() {
        CompileError e = fails("""
                void missing(void);
                void test_main(void) { missing(); }
                """);
        assertTrue(e.getMessage().contains("'missing' is called but never defined"), e.getMessage());
        assertEquals(2, e.diagnostics().getFirst().pos().line());
    }

    @Test
    void constantsGetTheirCTypes() throws Exception {
        // 0xFFFFFFFF is unsigned int, 2147483647 is int, -1 converted to uint16_t is 65535
        Program p = build("""
                #include <stdint.h>
                uint16_t a = 0xFFFFFFFF;
                uint16_t b = -1;
                int8_t c = 200;
                uint8_t d = 'A';
                """);
        assertEquals(65535L, p.initialScalar(p.global("a")));
        assertEquals(65535L, p.initialScalar(p.global("b")));
        assertEquals(-56L, p.initialScalar(p.global("c")));
        assertEquals(65L, p.initialScalar(p.global("d")));
    }

    private static String unescape(String literal) {
        return AstBuilder.unescape(literal, new ByteArrayOutputStream());
    }

    @Test
    void adjacentStringLiteralsAreJoined() {
        // the lexer makes one token of adjacent literals; the pieces must be joined, not kept with quotes
        assertEquals("VERSION 1.4.0", unescape("\"VERSION \" \"1.4.0\""));
        assertEquals("A\"B\n", unescape("\"A\\\"\"\n   \"B\\n\""));
        assertEquals("\u0041", unescape("\"\\x41\""));
    }

    @Test
    void anOctalEscapeHasUpToThreeDigits() {
        assertEquals("\0", unescape("\"\\0\""));
        assertEquals("\0" + "8", unescape("\"\\08\""));
        assertEquals("\1" + "2", unescape("\"\\0012\""));
        assertEquals("\nx", unescape("\"\\012x\""));
        assertEquals("A1", unescape("\"\\1011\""));
        assertEquals("\0" + "12", unescape("\"\\0\" \"12\""));
        assertEquals("\u00ff\u00ff", unescape("\"\\377\\x00ff\""));
    }

    @Test
    void aCharacterIsItsUtf8BytesAndAnEscapeIsOne() throws Exception {
        ByteArrayOutputStream bytes = new ByteArrayOutputStream();
        assertEquals("a\u00e4\u20ac\ud83d\ude00\u00e4", AstBuilder.unescape("\"a\u00e4\u20ac\ud83d\ude00\\xe4\"", bytes));
        assertEquals("61c3a4e282acf09f9880e4", HexFormat.of().formatHex(bytes.toByteArray()));
        for (String code : List.of("const char s[] = \"\uFFFD\";", "const char *s = \"\uFFFD\";")) {
            assertTrue(fails(code + "\n").getMessage().contains("a character of the string is not UTF-8"), code);
        }
    }

    @Test
    void anEscapeThatIsNoByteIsAnErrorAtItsPlace() {
        for (String escape : List.of("\\400", "\\x141", "\\x1234567890")) {
            for (String code : List.of("const char s[] = \"%s\";", "const char *s = \"%s\";", "const char s[1][2] = { \"%s\" };",
                    "static_assert(1, \"%s\");")) {
                CompileError e = assertThrows(CompileError.class, () -> build(code.formatted(escape) + "\n"), code);
                assertTrue(e.getMessage().contains("escape " + escape + " does not fit in a byte"), e.getMessage());
            }
        }
    }

    @Test
    void unsupportedConstructsSaySo() {
        assertTrue(fails("#include <stdint.h>\nunion u { uint8_t a; };\n").getMessage().contains("unions are not supported"));
        assertTrue(fails("#include <stdint.h>\nvoid f(uint8_t x) { again: goto again; }\n").getMessage().contains("not supported yet: labels and goto"));
    }

    // sizeof must give the PC's value (gcc on x86-64): pointers are 8 bytes there, structs padded

    @Test
    void sizeofOfAPointerIsRejected() {
        CompileError e = fails("""
                #include <stdint.h>
                uint32_t s;
                void test_main(void) { s = sizeof(uint8_t *); }
                """);
        String msg = e.diagnostics().getFirst().message();
        assertTrue(msg.contains("is 4 in dampf but 8 on the PC"), msg);
        assertEquals(3, e.diagnostics().getFirst().pos().line());
    }

    @Test
    void sizeofOfAPaddedStructIsRejected() {
        CompileError e = fails("""
                #include <stdint.h>
                typedef struct { uint8_t a; int16_t b; } Pair;
                Pair p;
                uint32_t s;
                void test_main(void) { s = sizeof p; }
                """);
        assertTrue(e.diagnostics().getFirst().message().contains("is 3 in dampf but 4 on the PC"), e.toString());
    }

    @Test
    void theElementCountOfPointersAndPaddedStructsIsAllowed() throws Exception {
        Program p = build("""
                #include <stdint.h>
                typedef struct { uint8_t a; int16_t b; } Pair;
                Pair pairs[5];
                const char *names[3] = { "a", "b", "c" };
                uint32_t n1;
                uint32_t n2;
                void test_main(void) { n1 = sizeof names / sizeof names[0]; n2 = sizeof(pairs) / sizeof(Pair); }
                """);
        assertTrue(p.function("test_main").isDefined());
        // anything else with such a sizeof is still rejected
        assertEquals(4, fails("""
                #include <stdint.h>
                const char *names[3] = { "a", "b", "c" };
                uint32_t n;
                void test_main(void) { n = sizeof names / 2; }
                """).diagnostics().getFirst().pos().line());
    }

    @Test
    void sizeofOfAStructWithoutPaddingIsAllowed() throws Exception {
        build("""
                #include <stdint.h>
                typedef struct { uint8_t a; uint8_t b; int16_t c; } Quad;
                uint32_t s;
                void test_main(void) { s = sizeof(Quad); }
                """);
    }

    // enum objects take the width that holds their enumerators (ADR-6FKZFDJ3)

    private static final String ENUMS = """
            #include <stdint.h>
            typedef enum { M_IDLE, M_WALK, M_JUMP } Mode;
            enum Turn { T_LEFT = -1, T_NONE, T_RIGHT };
            enum Other { O_A, O_B };
            Mode mode;
            enum Turn turn;
            uint8_t u;
            """;

    @Test
    void enumObjectsTakeTheWidthOfTheirEnumerators() throws Exception {
        Program p = build("""
                #include <stdint.h>
                enum Small { S_A, S_B = 255 } small;
                enum Word { W_A, W_B = 256 } word;
                enum Negative { N_A = -128, N_B = 127 } negative;
                enum NegativeWord { NW_A = -129, NW_B } negativeWord;
                enum Long { L_A, L_B = 65536 } wide;
                enum NegativeLong { NL_A = -40000, NL_B } negativeWide;
                typedef struct { uint8_t a; enum Small s; enum Word w; } Packed;
                Packed packed;
                enum Small list[3];
                """);
        assertEquals(List.of("8u", "16u", "8s", "16s", "32u", "32s"), p.globals().stream().limit(6)
                .map(v -> ((Type.Int) v.type()).bits() + (((Type.Int) v.type()).signed() ? "s" : "u")).toList());
        assertEquals(4, p.global("packed").type().size());
        assertEquals(3, p.global("list").type().size());
        // the value is still the PC's: unsigned int, or int with a negative enumerator
        assertEquals(Type.U32, Type.promote((Type.Int) p.global("small").type()));
        assertEquals(Type.I32, Type.promote((Type.Int) p.global("negative").type()));
    }

    @Test
    void enumObjectsTakeEnumeratorsAndValuesOfTheirEnum() throws Exception {
        build(ENUMS + """
                static Mode next(Mode m) { return m == M_IDLE ? M_WALK : M_IDLE; }
                static void set(enum Turn *t, enum Turn v) { *t = v; }
                typedef struct { Mode mode; enum Turn turn; } Actor;
                Actor actors[2] = { { M_WALK, T_LEFT }, { M_JUMP, T_RIGHT } };
                const Mode table[2] = { M_JUMP, M_IDLE };
                void test_main(void) {
                    Mode m = M_JUMP;
                    mode = m;
                    mode = next(mode);
                    mode = u ? M_WALK : mode;
                    mode = table[u & 1];
                    mode = actors[1].mode;
                    actors[0] = actors[1];
                    actors[0].turn = turn = T_RIGHT;
                    set(&turn, T_NONE);
                    turn = (enum Turn)-1;
                    turn = (enum Turn)turn;
                    u = mode;
                    u = (uint8_t)(turn + 1);
                    switch (mode) { case M_IDLE: u = 1; break; default: break; }
                }
                """);
    }

    private String enumError(String body) {
        CompileError e = fails(ENUMS + "void test_main(void) {\n" + body + "\n}\n");
        assertEquals(9, e.diagnostics().getFirst().pos().line(), e.toString());
        return e.diagnostics().getFirst().message();
    }

    @Test
    void enumObjectsRejectOtherValues() {
        String msg = enumError("mode = 1;");
        assertTrue(msg.contains("an object of type Mode takes only its enumerators and values of Mode, not the constant 1"), msg);
        msg = enumError("turn = O_B;");
        assertTrue(msg.contains("not a value of enum Other"), msg);
        msg = enumError("mode = u;");
        assertTrue(msg.contains("not a value of type uint8_t"), msg);
        assertTrue(enumError("mode = M_IDLE + 1;").contains("not the constant 1"));
        assertTrue(enumError("mode = mode + 1;").contains("not a value of type uint32_t"));
        assertTrue(enumError("mode += 1;").contains("takes only its enumerators"));
        assertTrue(enumError("mode = u ? M_WALK : 2;").contains("takes only its enumerators"));
        assertTrue(enumError("mode = (uint8_t)mode;").contains("not a value of type uint8_t"));
        assertTrue(enumError("mode++;").contains("'++' cannot be used on an object of type Mode"));
        assertTrue(enumError("--turn;").contains("'--' cannot be used on an object of type enum Turn"));
        // a cast only from a value of the enum or a constant that is one of its enumerators
        assertTrue(enumError("mode = (Mode)u;").contains("a cast to Mode needs a value of that type or a constant"));
        assertTrue(enumError("turn = (enum Turn)2;").contains("not the constant 2"));
        assertTrue(enumError("turn = (enum Turn)mode;").contains("not a value of Mode"));
        // a pointer to an enum object only to the same enum, or void
        assertTrue(enumError("uint8_t *p = (uint8_t *)&mode; *p = 7;").contains("a pointer to Mode cannot become a pointer to uint8_t"));
        assertTrue(enumError("Mode *p = &u;").contains("a pointer to uint8_t cannot become a pointer to Mode"));
    }

    @Test
    void enumParametersInitializersAndReturnsAreChecked() {
        assertEquals(8, fails(ENUMS + "Mode bad = 2;\n").diagnostics().getFirst().pos().line());
        assertTrue(fails(ENUMS + "Mode f(void) { return 0; }\n").getMessage().contains("not the constant 0"));
        assertTrue(fails(ENUMS + "void f(Mode m) { (void)m; }\nvoid test_main(void) { f(u); }\n").getMessage()
                .contains("not a value of type uint8_t"));
        assertTrue(fails(ENUMS + "typedef struct { Mode m; } S;\nS s = { 5 };\n").getMessage().contains("not the constant 5"));
    }

    @Test
    void sizeofOfAnEnumObjectIsRejectedButItsElementCountIsNot() throws Exception {
        String msg = fails(ENUMS + "uint32_t s;\nvoid test_main(void) { s = sizeof mode; }\n").diagnostics().getFirst().message();
        assertTrue(msg.contains("sizeof Mode is 1 in dampf but 4 on the PC"), msg);
        build(ENUMS + "Mode list[6];\nuint32_t s;\nvoid test_main(void) { s = sizeof list / sizeof list[0]; }\n");
    }

    @Test
    void theSameEnumFromAHeaderIsOneTypeInEveryFile() throws Exception {
        Files.writeString(tmp.resolve("e.h"), "typedef enum { A, B } State;\nextern State state;\nState get(void);\n");
        buildFiles("#include \"e.h\"\nState state = B;\nState get(void) { return state; }\n",
                "#include \"e.h\"\nvoid test_main(void) { state = get(); }\n");
    }

    @Test
    void staticAssertFailsWithTheGivenMessage() {
        String msg = fails("#include <stdint.h>\nstatic_assert(sizeof(uint8_t) == 2, \"byte should be 1\");\n")
                .diagnostics().getFirst().message();
        assertTrue(msg.contains("static assertion failed: byte should be 1"), msg);
    }

    @Test
    void staticAssertFailsWithoutAMessageInC23() {
        String msg = fails("#include <stdint.h>\nstatic_assert(1 == 0);\n").diagnostics().getFirst().message();
        assertTrue(msg.contains("static assertion failed") && !msg.contains(": "), msg);
    }

    @Test
    void c11StaticAssertSpellingStillWorks() throws Exception {
        build("#include <stdint.h>\n_Static_assert(sizeof(uint8_t) == 1, \"ok\");\nvoid test_main(void) { }\n");
    }

    @Test
    void staticAssertInsideAFunctionBodyBothSpellings() throws Exception {
        build("""
                #include <stdint.h>
                void test_main(void) {
                    static_assert(sizeof(uint16_t) == 2, "u16");
                    _Static_assert(sizeof(int32_t) == 4);
                    static_assert(1 + 1 == 2);
                }
                """);
    }

    @Test
    void staticAssertNeedsAConstantCondition() {
        String msg = fails("#include <stdint.h>\nuint8_t v = 3;\nstatic_assert(v == 3, \"v is 3\");\n")
                .diagnostics().getFirst().message();
        assertTrue(msg.contains("compile-time constant"), msg);
    }

    @Test
    void genericWithNoMatchingTypeAndNoDefaultFails() {
        String msg = fails("""
                #include <stdint.h>
                uint8_t r;
                void test_main(void) {
                    int32_t x = 0;
                    r = _Generic((x), uint8_t: (uint8_t)1, uint16_t: (uint8_t)2);
                }
                """).diagnostics().getFirst().message();
        assertTrue(msg.contains("no association for type") && msg.contains("int32_t"), msg);
    }

    @Test
    void genericWithTwoAssociationsForTheSameTypeFails() {
        String msg = fails("""
                #include <stdint.h>
                uint8_t r;
                void test_main(void) {
                    uint8_t x = 0;
                    r = _Generic((x), uint8_t: (uint8_t)1, uint8_t: (uint8_t)2);
                }
                """).diagnostics().getFirst().message();
        assertTrue(msg.contains("two associations for type"), msg);
    }

    @Test
    void genericWithTwoDefaultsFails() {
        String msg = fails("""
                #include <stdint.h>
                uint8_t r;
                void test_main(void) {
                    uint8_t x = 0;
                    r = _Generic((x), default: (uint8_t)1, default: (uint8_t)2);
                }
                """).diagnostics().getFirst().message();
        assertTrue(msg.contains("more than one default"), msg);
    }

    @Test
    void genericInACallPositionResolvesToTheChosenFunction() throws Exception {
        // _Generic(x, T: f_T)(x) picks the matching function at compile time; dampf makes a
        // direct call to it without ever forming a function pointer.
        build("""
                #include <stdint.h>
                static uint8_t f8(uint8_t x) { return x; }
                static uint16_t f16(uint16_t x) { return x; }
                #define F(x) _Generic((x), uint8_t: f8, uint16_t: f16)(x)
                uint8_t  a; uint16_t b;
                void test_main(void) { a = F((uint8_t)1); b = F((uint16_t)2); }
                """);
    }

    @Test
    void genericBranchInACallPositionMustBeAFunctionName() {
        String msg = fails("""
                #include <stdint.h>
                uint8_t r;
                void test_main(void) {
                    uint8_t x = 0;
                    r = _Generic((x), uint8_t: 42)(x);
                }
                """).diagnostics().getFirst().message();
        assertTrue(msg.contains("_Generic branch in a call position must be a plain function name"), msg);
    }

    @Test
    void enumWithFixedUnderlyingTypeHasThatStorage() throws Exception {
        Program p = build("""
                #include <stdint.h>
                enum Wide : uint16_t { W_A = 1, W_B = 2 };
                enum Wide w;
                """);
        Type t = p.globals().getFirst().type();
        assertTrue(t instanceof Type.Int i && i.size() == 2 && !i.signed(),
                () -> "expected uint16 storage, got " + t);
    }

    @Test
    void enumRejectsValueOutsideFixedUnderlyingType() {
        String msg = fails("""
                #include <stdint.h>
                enum Narrow : uint8_t { OK = 100, OVERFLOW = 300 };
                """).diagnostics().getFirst().message();
        assertTrue(msg.contains("'OVERFLOW'") && msg.contains("uint8_t"), msg);
    }

    @Test
    void enumUnderlyingTypeMustBeAnIntegerType() {
        String msg = fails("""
                #include <stdint.h>
                enum Bad : void { X };
                """).diagnostics().getFirst().message();
        assertTrue(msg.contains("underlying type must be an integer type"), msg);
    }

    @Test
    void typeofOnAnExpressionGivesItsType() throws Exception {
        Program p = build("""
                #include <stdint.h>
                uint16_t ref;
                typeof(ref) copy;
                """);
        Type t = p.global("copy").type();
        assertTrue(t instanceof Type.Int i && i.size() == 2 && !i.signed(),
                () -> "expected uint16, got " + t);
    }

    @Test
    void typeofOnATypeNameGivesThatType() throws Exception {
        Program p = build("""
                #include <stdint.h>
                typeof(int16_t) copy;
                """);
        Type t = p.global("copy").type();
        assertTrue(t instanceof Type.Int i && i.size() == 2 && i.signed(),
                () -> "expected int16, got " + t);
    }

    @Test
    void typeofUnqualIsAlsoAccepted() throws Exception {
        Program p = build("""
                #include <stdint.h>
                uint16_t ref;
                typeof_unqual(uint16_t) a;
                typeof_unqual(ref) b;
                """);
        assertEquals(Type.U16, p.global("a").type());
        assertEquals(Type.U16, p.global("b").type());
    }

    @Test
    void emptyParenthesesMeansVoidInC23() throws Exception {
        // f() is the same as f(void) in C23: no parameters. The build should accept it.
        build("""
                #include <stdint.h>
                static uint8_t f() { return 7; }
                void test_main(void) { uint8_t x = f(); (void)x; }
                """);
    }

    @Test
    void emptyParenPrototypeMatchesEmptyParenDefinition() throws Exception {
        build("""
                #include <stdint.h>
                static uint8_t f();
                static uint8_t f() { return 11; }
                void test_main(void) { uint8_t x = f(); (void)x; }
                """);
    }

    @Test
    void digitSeparatorsAreIgnoredInIntegerConstants() throws Exception {
        Program p = build("""
                #include <stdint.h>
                uint32_t a = 1'000'000;
                uint32_t b = 0xFF'FF'FF'FF;
                uint8_t  c = 0b1010'1010;
                uint16_t d = 0'7'7'7;
                """);
        assertEquals(1_000_000L, p.initialScalar(p.global("a")));
        assertEquals(0xFFFF_FFFFL, p.initialScalar(p.global("b")));
        assertEquals(0b10101010L, p.initialScalar(p.global("c")));
        assertEquals(0777L, p.initialScalar(p.global("d")));
    }

    @Test
    void unreachableCompilesInsideAFunction() throws Exception {
        build("""
                #include <stdint.h>
                #include <dampf.h>
                static uint8_t pick(uint8_t k) {
                    switch (k) { case 0: return 1; case 1: return 2; }
                    unreachable();
                }
                void test_main(void) { uint8_t x = pick(0); (void)x; }
                """);
    }

    @Test
    void unreachableWithDirectBuiltinNameRejectsArguments() {
        // the macro takes 0 arguments (the preprocessor catches extras); the defensive check
        // in the AstBuilder guards direct calls to the underlying builtin name
        String msg = fails("""
                #include <stdint.h>
                void test_main(void) { __dampf_unreachable(1); }
                """).diagnostics().getFirst().message();
        assertTrue(msg.contains("unreachable() takes no arguments"), msg);
    }

    @Test
    void nodiscardRejectsDiscardedCall() {
        String msg = fails("""
                #include <stdint.h>
                [[nodiscard]] static uint8_t get(void) { return 1; }
                void test_main(void) { get(); }
                """).diagnostics().getFirst().message();
        assertTrue(msg.contains("marked [[nodiscard]]"), msg);
    }

    @Test
    void nodiscardAcceptsExplicitVoidCast() throws Exception {
        // (void)call() is the C-standard escape hatch for deliberately discarding
        // the result of a [[nodiscard]] function.
        build("""
                #include <stdint.h>
                [[nodiscard]] static uint8_t get(void) { return 1; }
                void test_main(void) { (void)get(); }
                """);
    }

    @Test
    void implicitFallthroughIsAnError() {
        String msg = fails("""
                #include <stdint.h>
                uint8_t r;
                void test_main(void) { uint8_t k = 1;
                    switch (k) { case 1: r = 1; case 2: r = 2; break; }
                }
                """).diagnostics().getFirst().message();
        assertTrue(msg.contains("implicit fallthrough into case 2"), msg);
    }

    @Test
    void fallthroughSilencesTheFallthroughError() throws Exception {
        build("""
                #include <stdint.h>
                uint8_t r;
                void test_main(void) { uint8_t k = 1;
                    switch (k) { case 1: r = 1; [[fallthrough]]; case 2: r = 2; break; }
                }
                """);
    }

    @Test
    void unusedParameterIsAnError() {
        String msg = fails("""
                #include <stdint.h>
                static uint8_t f(uint8_t x) { return 7; }
                void test_main(void) { uint8_t y = f(0); (void)y; }
                """).diagnostics().getFirst().message();
        assertTrue(msg.contains("unused parameter 'x'"), msg);
    }

    @Test
    void assignedButNeverReadIsAnError() {
        String msg = fails("""
                #include <stdint.h>
                void test_main(void) { uint8_t x; x = 5; }
                """).diagnostics().getFirst().message();
        assertTrue(msg.contains("variable 'x' is assigned but never read"), msg);
    }

    @Test
    void takingTheAddressCountsAsARead() throws Exception {
        build("""
                #include <stdint.h>
                static void in(uint8_t *p) { (void)p; }
                void test_main(void) { uint8_t x = 5; in(&x); }
                """);
    }

    @Test
    void maybeUnusedSilencesTheUnusedError() throws Exception {
        build("""
                #include <stdint.h>
                static uint8_t f([[maybe_unused]] uint8_t x) { return 7; }
                void test_main(void) {
                    [[maybe_unused]] uint8_t local = 3;
                    uint8_t y = f(0); (void)y;
                }
                """);
    }

    @Test
    void unknownC23AttributeIsAnError() {
        String msg = fails("""
                #include <stdint.h>
                [[nontheless]] static uint8_t f(void) { return 1; }
                void test_main(void) { (void)f(); }
                """).diagnostics().getFirst().message();
        assertTrue(msg.contains("'nontheless'"), msg);
    }

    @Test
    void anonymousStructMembersAreFlattened() throws Exception {
        Program p = build("""
                #include <stdint.h>
                struct R {
                    uint8_t tag;
                    struct { uint16_t x; uint16_t y; };
                    uint8_t flags;
                };
                struct R r;
                """);
        Type t = p.global("r").type();
        assertTrue(t instanceof Type.Struct, () -> "expected struct, got " + t);
        List<Type.Field> fields = ((Type.Struct) t).def().fields();
        assertEquals(4, fields.size());
        assertEquals("tag", fields.get(0).name());
        assertEquals("x", fields.get(1).name());
        assertEquals(1, fields.get(1).offset());
        assertEquals("y", fields.get(2).name());
        assertEquals(3, fields.get(2).offset());
        assertEquals("flags", fields.get(3).name());
        assertEquals(5, fields.get(3).offset());
    }

    @Test
    void duplicateNameFromAnonymousStructIsAnError() {
        String msg = fails("""
                #include <stdint.h>
                struct B {
                    uint8_t x;
                    struct { uint8_t x; };
                };
                """).diagnostics().getFirst().message();
        assertTrue(msg.contains("duplicate field 'x'"), msg);
    }

    @Test
    void anonymousUnionIsStillRejected() {
        String msg = fails("""
                #include <stdint.h>
                struct B { uint8_t t; union { uint16_t a; uint16_t b; }; };
                """).diagnostics().getFirst().message();
        assertTrue(msg.contains("unions are not supported"), msg);
    }

    @Test
    void nullptrCannotBeAssignedToAnInteger() {
        // C23: nullptr is nullptr_t; converting to an integer (other than bool) is ill-formed.
        String msg = fails("""
                #include <stdint.h>
                uint16_t x = nullptr;
                """).diagnostics().getFirst().message();
        assertTrue(msg.contains("'nullptr' can only be converted to a pointer"), msg);
    }

    @Test
    void nullptrCanBeAssignedToAPointer() throws Exception {
        build("""
                #include <stdint.h>
                uint8_t *p = nullptr;
                void test_main(void) { if (p == nullptr) { p = nullptr; } }
                """);
    }
}

