package dampf.backend;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

import dampf.mir.Hints;
import dampf.mir.Instr;
import dampf.mir.MFunction;
import dampf.mir.MModule;
import dampf.mir.MirParser;
import java.util.ArrayList;
import java.util.List;
import java.util.Set;
import org.junit.jupiter.api.Test;

/**
 * A variable counted by 1 in its memory ({@link FrameLayout#steps}): x + 1 or x - 1 of the value
 * a load read from a global or a frame slot (at a constant offset or at an index), stored right
 * back, is one INC or DEC of the variable,
 * and a comparison of the result with 0 at the branch right after takes the flags it set. The
 * rule's conditions, each with the program that just misses it, and the code it gives. The values
 * are checked against gcc by the execution test {@code exec/memory_steps.c}.
 */
class MemoryStepsTest {
    /** The timer's shape: tested for > 0 (as != 0), counted down, tested for 0. */
    private static final String TIMER = """
            global @_g : 1
            global @_w : 2
            global @_msg : 1
            global @_ptr : 4

            func @_main() -> void {
            b0_entry:
                %%0 = load i8 @_g
                %%1 = cmp ne i8 %%0, 0
                br %%1, b1_then, b2_endif
            b1_then:
            %s
                %%2 = add i8 %%0, %s
                store i8 @_g, %%2
                %%3 = cmp %s i8 %%2, 0
                br %%3, b3_then, b2_endif
            b2_endif:
                ret
            b3_then:
                store i8 @_msg, 1
                jump b2_endif
            }
            """;

    private static MModule timer(String between, String step, String pred) {
        return MirParser.parse(TIMER.formatted(between, step, pred));
    }

    private static FrameLayout layout(MModule m) {
        MFunction f = m.function("_main");
        return new FrameLayout(f, Hints.strip(m).get(f));
    }

    /** The instruction that writes value number n (%n) of _main. */
    private static Instr value(MModule m, int n) {
        m.function("_main").number();
        for (var b : m.function("_main").blocks()) {
            for (Instr i : b.instrs()) {
                if (("%" + n).equals(i.toString())) {
                    return i;
                }
            }
        }
        throw new AssertionError("no %" + n);
    }

    /** The instructions of the code, without comments, labels and directives ("dec _g"). */
    private static List<String> code(MModule m, Set<String> secondBank) throws Exception {
        MirCodeGen gen = new MirCodeGen(m, "_main", x -> x).secondBank(secondBank);
        List<String> out = new ArrayList<>();
        for (String line : String.join("\n", gen.generate()).lines().toList()) {
            String s = line.replaceFirst(";.*", "").trim();
            if (line.startsWith("        ") && !s.isEmpty() && !s.startsWith(".")) {
                out.add(s.replaceAll("\\s+", " "));
            }
        }
        return out;
    }

    @Test
    void aTimerCountedDownIsOneDecAndItsTestTakesTheFlags() throws Exception {
        MModule m = timer("", "-1", "eq");
        FrameLayout l = layout(m);
        assertEquals(Set.of(value(m, 2)), l.steps.keySet());
        assertTrue(l.stepStores.contains(l.steps.get(value(m, 2))));
        assertFalse(l.folded.contains(value(m, 0)), "the load is tested before the step, so it is done");
        List<String> code = code(m, Set.of());
        int dec = code.indexOf("dec _g");
        assertTrue(dec > 0, code.toString());
        assertEquals("sep #$20", code.get(dec - 1), "an i8 in 8 bits");
        assertEquals(List.of("rep #$20", "bne b2_endif"), code.subList(dec + 1, dec + 3), "Z of the DEC, no load");
        assertFalse(code.contains("sta _g"), code.toString());
    }

    @Test
    void aStepAloneIsOneIncAndItsLoadIsNotDone() throws Exception {
        MModule m = MirParser.parse("""
                global @_w : 2

                func @_main() -> void {
                b0_entry:
                    %0 = load i16 @_w
                    %1 = add i16 %0, 1
                    store i16 @_w, %1
                    ret
                }
                """);
        FrameLayout l = layout(m);
        assertEquals(Set.of(value(m, 1)), l.steps.keySet());
        assertTrue(l.folded.contains(value(m, 0)));
        assertEquals(List.of("inc _w", "rtl"), code(m, Set.of()));
    }

    @Test
    void theSignOfAByteIsNAfterTheDec() throws Exception {
        MModule m = timer("", "-1", "slt");
        assertEquals(Set.of(value(m, 2)), layout(m).steps.keySet());
        List<String> code = code(m, Set.of());
        int dec = code.indexOf("dec _g");
        assertEquals(List.of("rep #$20", "bpl b2_endif"), code.subList(dec + 1, dec + 3), code.toString());
    }

    @Test
    void aVariableReachedLongIsSteppedInA() throws Exception {
        List<String> code = code(timer("", "1", "ne"), Set.of("_g"));
        int inc = code.indexOf("inc a");
        assertTrue(inc > 0, code.toString());
        assertEquals(List.of("sep #$20", "lda f:_g"), code.subList(inc - 2, inc));
        assertEquals(List.of("sta f:_g", "rep #$20", "beq b2_endif"), code.subList(inc + 1, inc + 4));
    }

    @Test
    void aStoreToAnotherVariableOrAnotherByteMayComeBetween() {
        assertEquals(1, layout(timer("    store i16 @_w, 5", "-1", "eq")).steps.size());
        assertEquals(1, layout(timer("    %9 = ptradd @_w, i16 1\n    store i8 %9, 5", "-1", "eq")).steps.size());
    }

    @Test
    void whatMayWriteTheVariableBetweenTheLoadAndTheStepKeepsTheLoad() {
        assertTrue(layout(timer("    store i8 @_g, 5", "-1", "eq")).steps.isEmpty(), "a store to it");
        assertTrue(layout(timer("    %9 = load ptr @_ptr\n    store i8 %9, 5", "-1", "eq")).steps.isEmpty(), "through a pointer");
        assertTrue(layout(timer("    call void @_main()", "-1", "eq")).steps.isEmpty(), "a call");
    }

    @Test
    void onlyAStepBy1OfTheValueLoadedWithATestThatTheFlagsTell() {
        assertTrue(layout(timer("", "2", "eq")).steps.isEmpty(), "by 2");
        assertTrue(layout(timer("", "-1", "ult")).steps.isEmpty(), "unsigned order: the carry is not the step's");
        assertTrue(layout(MirParser.parse(TIMER.replace("cmp %s i8 %%2, 0", "cmp %s i8 %%2, 1").formatted("", "-1", "eq")))
                .steps.isEmpty(), "against 1");
        assertTrue(layout(MirParser.parse(TIMER.replace("load i8 @_g", "load volatile i8 @_g").formatted("", "-1", "eq")))
                .steps.isEmpty(), "a volatile load");
        assertTrue(layout(MirParser.parse(TIMER.replace("store i8 @_g, %%2", "store volatile i8 @_g, %%2").formatted("", "-1", "eq")))
                .steps.isEmpty(), "a volatile store");
        assertTrue(layout(MirParser.parse(TIMER.replace("store i8 @_msg, 1", "store i8 @_msg, %%2").formatted("", "-1", "eq")))
                .steps.isEmpty(), "the value read again");
    }

    @Test
    void aBlockWithTwoWaysInBetweenKeepsTheLoad() {
        MModule m = MirParser.parse("""
                global @_g : 1
                global @_msg : 1

                func @_main() -> void {
                b0_entry:
                    %0 = load i8 @_g
                    %1 = cmp ne i8 %0, 0
                    br %1, b1_then, b2_join
                b1_then:
                    store i8 @_msg, 1
                    jump b2_join
                b2_join:
                    %2 = add i8 %0, -1
                    store i8 @_g, %2
                    ret
                }
                """);
        assertTrue(layout(m).steps.isEmpty());
    }

    @Test
    void aPhiCopyBeforeTheBranchMakesItLoadTheVariableAgain() throws Exception {
        MModule m = MirParser.parse("""
                global @_g : 1
                global @_msg : 1

                func @_main() -> void {
                b0_entry:
                    %0 = load i8 @_msg
                    %1 = load i8 @_g
                    %2 = add i8 %1, -1
                    store i8 @_g, %2
                    %3 = cmp eq i8 %2, 0
                    br %3, b1_then, b2_join
                b1_then:
                    jump b2_join
                b2_join:
                    %4 = phi i8 [b0_entry, %0], [b1_then, 7]
                    store i8 @_msg, %4
                    ret
                }
                """);
        assertEquals(Set.of(value(m, 2)), layout(m).steps.keySet());
        List<String> code = code(m, Set.of());
        int dec = code.indexOf("dec _g");
        assertTrue(dec >= 0 && code.subList(dec + 1, code.size()).contains("lda _g"), code.toString());
    }

    /** An element of @_a at the index @_k holds, counted by step and tested with pred, then a store in between. */
    private static final String ELEMENT = """
            global @_k : 2
            global @_j : 2
            global @_a : 8
            global @_msg : 1

            func @_main() -> void {
            b0_entry:
                %%0 = load i16 @_k
                %%1 = ptradd @_a, i16 %%0
                %%2 = load i8 %%1
            %s
                %%3 = add i8 %%2, %s
                store i8 %s, %%3
                %%4 = cmp %s i8 %%3, 0
                br %%4, b1_then, b2_end
            b1_then:
                store i8 @_msg, 1
                jump b2_end
            b2_end:
                ret
            }
            """;

    private static MModule element(String between, String step, String to, String pred) {
        return MirParser.parse(ELEMENT.formatted(between, step, to, pred));
    }

    @Test
    void anElementAtAnIndexIsSteppedWithXAndItsTestTakesTheFlags() throws Exception {
        MModule m = element("", "-1", "%1", "eq");
        FrameLayout l = layout(m);
        assertEquals(Set.of(value(m, 3)), l.steps.keySet());
        assertTrue(l.folded.contains(value(m, 2)), "the element is not loaded");
        List<String> code = code(m, Set.of());
        int dec = code.indexOf("dec _a,x");
        assertTrue(dec > 0, code.toString());
        assertEquals("ldx _k", code.get(dec - 2));
        assertEquals("bne b2_end", code.get(dec + 1), "Z of the DEC");
        assertFalse(code.contains("lda _a,x"), code.toString());
    }

    @Test
    void anElementReachedLongIsSteppedInA() throws Exception {
        List<String> code = code(element("", "1", "%1", "ne"), Set.of("_a"));
        int inc = code.indexOf("inc a");
        assertTrue(inc > 0, code.toString());
        assertEquals(List.of("lda f:_a,x", "inc a", "sta f:_a,x"), code.subList(inc - 1, inc + 2));
    }

    @Test
    void aStoreToTheArrayOrAnotherIndexKeepsTheLoad() {
        assertEquals(1, layout(element("    store i8 @_msg, 5", "-1", "%1", "eq")).steps.size(), "another variable");
        assertTrue(layout(element("    store i8 @_a, 5", "-1", "%1", "eq")).steps.isEmpty(), "an element of the array");
        assertTrue(layout(element("    %5 = load i16 @_j\n    %6 = ptradd @_a, i16 %5", "-1", "%6", "eq"))
                .steps.isEmpty(), "stored at another index");
    }

    @Test
    void aPhiAfterTheTestOfAnElementKeepsTheLoad() {
        MModule m = MirParser.parse("""
                global @_k : 2
                global @_a : 8

                func @_main() -> i8 {
                b0_entry:
                    %0 = load i16 @_k
                    %1 = ptradd @_a, i16 %0
                    %2 = load i8 %1
                    %3 = add i8 %2, -1
                    store i8 %1, %3
                    %4 = cmp eq i8 %3, 0
                    br %4, b1_then, b2_end
                b1_then:
                    jump b2_end
                b2_end:
                    %5 = phi i8 [b0_entry, 3], [b1_then, 9]
                    ret i8 %5
                }
                """);
        assertTrue(layout(m).steps.isEmpty(), "the copies of the φ could load X, and the element is not loaded again");
    }
}
