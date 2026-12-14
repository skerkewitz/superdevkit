package dampf.exec;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import dampf.Compiler;
import dampf.frontend.CompileError;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.Map;
import java.util.stream.IntStream;
import java.util.stream.Stream;
import org.junit.jupiter.api.DynamicTest;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.TestFactory;
import org.junit.jupiter.api.io.TempDir;

/**
 * The PC's side of the execution and random tests: undefined behaviour in a program fails it with
 * the sanitizer's message, alone and among the programs of a batch, and a batch has the values
 * each program has alone.
 */
class PcReferenceTest {
    @TempDir
    Path tmp;

    /** A statement with undefined behaviour, and what the sanitizer says. The operands are globals, so clang cannot see it. */
    private record Undefined(String name, String statement, String message) {}

    private static final List<Undefined> UNDEFINED = List.of(
            new Undefined("signed overflow", "out = big + one;", "signed integer overflow"),
            new Undefined("signed overflow in a product", "out = big * two;", "signed integer overflow"),
            new Undefined("index out of bounds", "out = a[four];", "index 4 out of bounds for type"),
            new Undefined("index below the array", "a[one - two] = 1;", "index -1 out of bounds for type"),
            new Undefined("shift too far", "out = one << (big & 63);", "shift exponent 63 is too large"),
            new Undefined("shift by a negative number", "out = one << (one - two);", "shift exponent -1 is negative"),
            new Undefined("division by zero", "out = one / (two - two);", "division by zero"),
            new Undefined("remainder by zero", "out = one % (two - two);", "division by zero"));

    /** Uninteresting but for its value, which depends on n, and the undefined statement. */
    private static String program(long n, String statement) {
        return """
                #include <stdint.h>
                typedef struct { uint8_t x; int16_t y[2]; } Pair;
                int32_t big = 2147483647, one = 1, two = 2, four = 4, out;
                int16_t a[4] = {-1, 2, -3, 4};
                Pair pairs[2][3];
                static int32_t twice(int32_t v) { return v * 2; }
                void test_main(void)
                {
                    out = twice(%d);
                    for (int16_t i = 0; i < 3; i++) {
                        pairs[1][i].x = (uint8_t)(i + 250);
                        pairs[i & 1][i].y[1] = (int16_t)(a[i] * %d);
                    }
                    %s
                }
                """.formatted(n, n, statement);
    }

    @TestFactory
    Stream<DynamicTest> undefinedBehaviourFailsAlone() {
        return UNDEFINED.stream().map(u -> DynamicTest.dynamicTest(u.name(), () -> {
            Path src = tmp.resolve("ub.c");
            Files.writeString(src, program(1, u.statement()));
            IOException e = assertThrows(IOException.class, () -> PcReference.run(src, "test_main", globals(src), tmp));
            assertTrue(e.getMessage().contains("runtime error: " + u.message()), e::getMessage);
        }));
    }

    /** The sanitized build of a batch must stop for each of them, or the batch would pass what a run alone does not. */
    @TestFactory
    Stream<DynamicTest> undefinedBehaviourStopsABatch() {
        return UNDEFINED.stream().map(u -> DynamicTest.dynamicTest(u.name(), () -> {
            Path src = tmp.resolve("ub.c");
            Files.writeString(src, program(1, u.statement()));
            List<Observed> globals = globals(src);
            List<PcReference.Generated> two = Stream.of("", u.statement())
                    .map(s -> new PcReference.Generated(program(1, s), "test_main", globals)).toList();
            IOException e = assertThrows(IOException.class, () -> PcReference.runAll(two, tmp));
            assertTrue(e.getMessage().contains("pc_batch_ub failed"), e::getMessage);
        }));
    }

    /** One bad program in a batch: the others keep their values, and it fails with its own name and message. */
    @Test
    void aBatchWithUndefinedBehaviourNamesTheProgram() throws Exception {
        RandomReference r = new RandomReference(n -> program(n, n == 12 ? "out = a[four];" : ""), 10, 4, tmp);
        for (long seed : new long[] {10, 11, 13}) {
            r.prepare(seed);
            assertFalse(r.inBatch(seed));
            assertEquals(2 * seed, r.get(seed).pc().get("out"));
        }
        r.prepare(12);
        IOException e = assertThrows(IOException.class, () -> r.get(12));
        assertTrue(e.getMessage().contains("random12.c") && e.getMessage().contains("index 4 out of bounds"), e::getMessage);
    }

    /** A program dampf refuses is left out; the batch has the others. */
    @Test
    void aProgramDampfRefusesFailsAlone() throws Exception {
        RandomReference r = new RandomReference(n -> program(n, n == 2 ? "out = none;" : ""), 1, 3, tmp);
        r.prepare(1);
        assertTrue(r.inBatch(1) && r.inBatch(3));
        assertFalse(r.inBatch(2));
        assertEquals(6L, r.get(3).pc().get("out"));
        assertThrows(CompileError.class, () -> r.get(2));
    }

    @Test
    void theValuesOfAllElements() throws Exception {
        Path src = tmp.resolve("values.c");
        Files.writeString(src, program(5, ""));
        List<Observed> globals = globals(src);
        Map<String, Long> pc = PcReference.wrap(PcReference.run(src, "test_main", globals, tmp), globals);
        assertEquals(globals.stream().map(Observed::path).toList(), List.copyOf(pc.keySet()));
        assertEquals(5 + 4 + 6 * 3, pc.size());
        assertEquals(List.of(0L, 10L, 251L, -5L, -15L, 252L),
                Stream.of("pairs[0][1].x", "pairs[1][1].y[1]", "pairs[1][1].x", "pairs[0][0].y[1]", "pairs[0][2].y[1]", "pairs[1][2].x")
                        .map(pc::get).toList());
        PcReference.Generated p = new PcReference.Generated(Files.readString(src), "test_main", globals);
        assertEquals(List.of(pc, pc), PcReference.runAll(List.of(p, p), tmp));
    }

    /** Every generator's programs run in a batch (or the tests are slow again) and have the values they have alone. */
    @TestFactory
    Stream<DynamicTest> generatedProgramsInABatch() {
        return Stream.of(RandomProgramTest.RANDOM, RandomProgramTest.LOOP, RandomProgramTest.COUNTING, RandomProgramTest.COPY)
                .map(g -> DynamicTest.dynamicTest(g, () -> {
                    RandomReference together = RandomProgramTest.reference(g, 1, 2, tmp.resolve("together"));
                    for (int seed : IntStream.rangeClosed(1, 2).toArray()) {
                        together.prepare(seed);
                        assertTrue(together.inBatch(seed));
                        assertEquals(RandomProgramTest.reference(g, seed, 1, tmp.resolve("alone")).get(seed).pc(), together.get(seed).pc());
                    }
                }));
    }

    @Test
    void onlyPlainGeneratedCIsNumbered() {
        assertEquals("#include <stdint.h>\nuint8_t a_p7[3]; /* x_p7 */ int f_p7(void) { return s_p7.v_p7 + 0x1Fu + 3u; }",
                PcReference.numbered("#include <stdint.h>\nuint8_t a[3]; /* x */ int f(void) { return s.v + 0x1Fu + 3u; }", "_p7"));
        assertThrows(IllegalArgumentException.class, () -> PcReference.numbered("#define A 1\n", "_p7"));
        assertThrows(IllegalArgumentException.class, () -> PcReference.numbered("char c = 'a';", "_p7"));
    }

    private static List<Observed> globals(Path src) throws CompileError, IOException {
        return Observed.of(Compiler.frontEnd(new Compiler.Options(List.of(src), List.of(), List.of(), "test_main", src.resolveSibling("x.sfc"))));
    }
}
