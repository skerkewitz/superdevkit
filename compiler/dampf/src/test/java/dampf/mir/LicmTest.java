package dampf.mir;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.util.List;
import org.junit.jupiter.api.Test;

/** Loop-invariant code moves before the loop; conditional, expensive and varying code stays. */
class LicmTest {
    private static final String PROGRAM = """
            func @_main(i16 %a, i16 %b) -> i16 {
            b0_entry:
                jump b1_head
            b1_head:
                %0 = phi i16 [b0_entry, 0], [b4_latch, %9]
                %1 = phi i16 [b0_entry, 0], [b4_latch, %8]
                %2 = add i16 %a, %b
                %3 = shl i16 %2, 2
                %4 = udiv i16 %a, 3
                %5 = cmp ult i16 %0, 10
                br %5, b2_body, b5_end
            b2_body:
                %6 = cmp eq i16 %0, 7
                br %6, b3_rare, b4_latch
            b3_rare:
                %7 = xor i16 %a, 255
                jump b4_latch
            b4_latch:
                %10 = phi i16 [b2_body, 0], [b3_rare, %7]
                %11 = add i16 %3, %4
                %12 = add i16 %1, %11
                %8 = add i16 %12, %10
                %9 = add i16 %0, 1
                jump b1_head
            b5_end:
                ret i16 %1
            }
            """;

    @Test
    void invariantCodeMovesBeforeTheLoop() {
        MModule plain = MirParser.parse(PROGRAM);
        MModule m = MirParser.parse(PROGRAM);
        MFunction f = m.function("_main");
        assertTrue(Licm.run(f));
        Verifier.verify(m);
        Block entry = f.entry();
        String moved = entry.instrs().stream().map(Printer::instr).toList().toString();
        assertTrue(moved.contains("add i16 %a, %b") && moved.contains("shl i16"), moved);
        assertTrue(!moved.contains("udiv") && !moved.contains("xor"), moved);   // expensive, and conditional
        for (long a : new long[] {0, 5, 1000, 65535}) {
            for (long b : new long[] {0, 3, 40000}) {
                assertEquals(new Interpreter(plain, 10_000).call("_main", List.of(a, b)),
                        new Interpreter(m, 10_000).call("_main", List.of(a, b)));
            }
        }
    }

    @Test
    void aLikelyBranchLetsInvariantHoistFromTheRareSuccessor() {
        // The same program, but the `br %6, b3_rare, b4_latch` is tagged TRUE: DAMPF_LIKELY on the
        // condition, so b3_rare is on the hot path. Licm hoists the xor it was keeping out.
        MModule plain = MirParser.parse(PROGRAM);
        MModule m = MirParser.parse(PROGRAM);
        MFunction f = m.function("_main");
        for (Block b : f.blocks()) {
            if (b.terminator() instanceof Instr.Branch br && br.ifTrue.name().equals("b3_rare")) {
                br.hint = Instr.Hint.TRUE;
            }
        }
        assertTrue(Licm.run(f));
        Verifier.verify(m);
        Block entry = f.entry();
        String moved = entry.instrs().stream().map(Printer::instr).toList().toString();
        assertTrue(moved.contains("xor"), "expected xor hoisted when the rare branch is LIKELY: " + moved);
        for (long a : new long[] {0, 5, 1000, 65535}) {
            for (long b : new long[] {0, 3, 40000}) {
                assertEquals(new Interpreter(plain, 10_000).call("_main", List.of(a, b)),
                        new Interpreter(m, 10_000).call("_main", List.of(a, b)));
            }
        }
    }
    @Test
    void aLoadNothingInTheLoopWritesMovesOut() {
        // the bound in a global moves; the one the loop stores to stays; a call of a function that
        // writes memory keeps every load in its loop
        String text = """
                global @_n : 2
                global @_m : 2
                global @_t : 64

                func @_w() -> void {
                b0_entry:
                    store i16 @_t, 1
                    ret
                }

                func @_main() -> i16 {
                b0_entry:
                    jump b1_head
                b1_head:
                    %0 = phi i16 [b0_entry, 0], [b2_body, %5]
                    %1 = load i16 @_n
                    %2 = load i16 @_m
                    %4 = cmp ult i16 %0, %1
                    br %4, b2_body, b3_end
                b2_body:
                    %6 = ptradd @_t, i16 %0
                    store i8 %6, 1
                    store i16 @_m, %0
                    %5 = add i16 %0, 1
                    jump b1_head
                b3_end:
                    ret i16 %2
                }

                func @_calls() -> i16 {
                b0_entry:
                    jump b1_head
                b1_head:
                    %0 = phi i16 [b0_entry, 0], [b2_body, %5]
                    %1 = load i16 @_n
                    %4 = cmp ult i16 %0, %1
                    br %4, b2_body, b3_end
                b2_body:
                    call void @_w()
                    %5 = add i16 %0, 1
                    jump b1_head
                b3_end:
                    ret i16 %0
                }
                """;
        MModule m = MirParser.parse(text);
        MFunction f = m.function("_main");
        assertTrue(Licm.run(m, f, Gvn.writesMemory(m)));
        assertTrue(!Licm.run(m, m.function("_calls"), Gvn.writesMemory(m)));
        Verifier.verify(m);
        String printed = Printer.print(f);
        String entry = printed.substring(0, printed.indexOf("b1_head:"));
        assertTrue(entry.contains("load i16 @_n") && !entry.contains("load i16 @_m"), printed);
        Interpreter want = new Interpreter(MirParser.parse(text), 100_000);
        Interpreter got = new Interpreter(m, 100_000);
        want.call("_main", List.of());
        got.call("_main", List.of());
        for (int a = 0; a < 2; a++) {
            assertEquals(want.load(want.addressOf("_m") + a, 1), got.load(got.addressOf("_m") + a, 1));
        }
    }

    /**
     * One function per case: a loop whose load either moves before the loop or stays. The same
     * module is in dampfr's mir tests (licm_load_cases).
     */
    private static final String LOAD_CASES = """
            global @_g : 2
            global @_t : 8

            func @_writes() -> void {
            b0_entry:
                store i16 @_g, 1
                ret
            }

            func @_reads() -> i16 {
            b0_entry:
                %0 = load i16 @_g
                ret i16 %0
            }

            func @_call_head(i8 %n) -> i16 {
            b0_entry:
                jump b1_head
            b1_head:
                %0 = phi i8 [b0_entry, 0], [b2_body, %4]
                %1 = phi i16 [b0_entry, 0], [b2_body, %3]
                %2 = load i16 @_g
                %5 = cmp ult i8 %0, %n
                br %5, b2_body, b3_end
            b2_body:
                call void @_writes()
                %3 = add i16 %1, %2
                %4 = add i8 %0, 1
                jump b1_head
            b3_end:
                ret i16 %1
            }

            func @_call_body(i8 %n) -> i16 {
            b0_entry:
                jump b1_head
            b1_head:
                %0 = phi i8 [b0_entry, 0], [b2_body, %4]
                %1 = phi i16 [b0_entry, 0], [b2_body, %3]
                %5 = cmp ult i8 %0, %n
                br %5, b2_body, b3_end
            b2_body:
                %2 = load i16 @_g
                call void @_writes()
                %3 = add i16 %1, %2
                %4 = add i8 %0, 1
                jump b1_head
            b3_end:
                ret i16 %1
            }

            func @_call_of_reader(i8 %n) -> i16 {
            b0_entry:
                jump b1_head
            b1_head:
                %0 = phi i8 [b0_entry, 0], [b2_body, %4]
                %1 = phi i16 [b0_entry, 0], [b2_body, %3]
                %5 = cmp ult i8 %0, %n
                br %5, b2_body, b3_end
            b2_body:
                %2 = load i16 @_g
                %6 = call i16 @_reads()
                %3 = add i16 %1, %2
                %4 = add i8 %0, 1
                jump b1_head
            b3_end:
                ret i16 %1
            }

            func @_pointer_head(ptr %p, i8 %n) -> i16 {
            b0_entry:
                jump b1_head
            b1_head:
                %0 = phi i8 [b0_entry, 0], [b2_body, %4]
                %1 = phi i16 [b0_entry, 0], [b2_body, %3]
                %2 = load i16 %p
                %5 = cmp ult i8 %0, %n
                br %5, b2_body, b3_end
            b2_body:
                %3 = add i16 %1, %2
                %4 = add i8 %0, 1
                jump b1_head
            b3_end:
                ret i16 %1
            }

            func @_pointer_body(ptr %p, i8 %n) -> i16 {
            b0_entry:
                jump b1_head
            b1_head:
                %0 = phi i8 [b0_entry, 0], [b2_body, %4]
                %1 = phi i16 [b0_entry, 0], [b2_body, %3]
                %5 = cmp ult i8 %0, %n
                br %5, b2_body, b3_end
            b2_body:
                %2 = load i16 %p
                %3 = add i16 %1, %2
                %4 = add i8 %0, 1
                jump b1_head
            b3_end:
                ret i16 %1
            }

            func @_pointer_known_offset_body(ptr %p, i8 %n) -> i16 {
            b0_entry:
                %6 = ptradd %p, i16 6
                jump b1_head
            b1_head:
                %0 = phi i8 [b0_entry, 0], [b2_body, %4]
                %1 = phi i16 [b0_entry, 0], [b2_body, %3]
                %5 = cmp ult i8 %0, %n
                br %5, b2_body, b3_end
            b2_body:
                %7 = load i8 %6
                %2 = zext i8 %7 to i16
                %3 = add i16 %1, %2
                %4 = add i8 %0, 1
                jump b1_head
            b3_end:
                ret i16 %1
            }

            func @_slot_unknown_place_body(i16 %k, i8 %n) -> i16 {
                slot $s : 8
            b0_entry:
                %6 = ptradd $s, i16 %k
                jump b1_head
            b1_head:
                %0 = phi i8 [b0_entry, 0], [b2_body, %4]
                %1 = phi i16 [b0_entry, 0], [b2_body, %3]
                %5 = cmp ult i8 %0, %n
                br %5, b2_body, b3_end
            b2_body:
                %7 = load i8 %6
                %2 = zext i8 %7 to i16
                %3 = add i16 %1, %2
                %4 = add i8 %0, 1
                jump b1_head
            b3_end:
                ret i16 %1
            }

            func @_global_unknown_place_body(i16 %k, i8 %n) -> i16 {
            b0_entry:
                %6 = ptradd @_t, i16 %k
                jump b1_head
            b1_head:
                %0 = phi i8 [b0_entry, 0], [b2_body, %4]
                %1 = phi i16 [b0_entry, 0], [b2_body, %3]
                %5 = cmp ult i8 %0, %n
                br %5, b2_body, b3_end
            b2_body:
                %7 = load i8 %6
                %2 = zext i8 %7 to i16
                %3 = add i16 %1, %2
                %4 = add i8 %0, 1
                jump b1_head
            b3_end:
                ret i16 %1
            }

            func @_slot_known_place_body(i8 %n) -> i16 {
                slot $s : 8
            b0_entry:
                %6 = ptradd $s, i16 2
                jump b1_head
            b1_head:
                %0 = phi i8 [b0_entry, 0], [b2_body, %4]
                %1 = phi i16 [b0_entry, 0], [b2_body, %3]
                %5 = cmp ult i8 %0, %n
                br %5, b2_body, b3_end
            b2_body:
                %7 = load i8 %6
                %2 = zext i8 %7 to i16
                %3 = add i16 %1, %2
                %4 = add i8 %0, 1
                jump b1_head
            b3_end:
                ret i16 %1
            }
            """;

    /** Whether a load is left in the loop of the function after Licm (anywhere but its entry). */
    private static boolean loadStaysInLoop(String name) {
        MModule m = MirParser.parse(LOAD_CASES);
        MFunction f = m.function(name);
        Licm.run(m, f, Gvn.writesMemory(m));
        Verifier.verify(m);
        return f.blocks().stream().filter(b -> b != f.entry())
                .flatMap(b -> b.instrs().stream()).anyMatch(i -> i instanceof Instr.Load);
    }

    @Test
    void aLoadMovesOnlyWhereNothingWritesItAndReadingItEarlyIsSafe() {
        // a call of a function that writes memory: the load stays, in the head as in the body; a
        // call of one that only reads lets it move
        assertTrue(loadStaysInLoop("_call_head"), "a call that writes @_g keeps the load in the head");
        assertTrue(loadStaysInLoop("_call_body"), "a call that writes @_g keeps the load in the body");
        assertFalse(loadStaysInLoop("_call_of_reader"), "a call that only reads lets the load move");
        // in the head the load runs whenever the loop is entered: it moves, through any pointer
        assertFalse(loadStaysInLoop("_pointer_head"), "a load in the head moves, even through a pointer");
        // outside the head the loop may not run, so the load moves only where reading changes
        // nothing: a global, or a known place of a frame slot (bank 0 has the hardware's registers)
        assertTrue(loadStaysInLoop("_pointer_body"), "outside the head a load through a pointer stays");
        assertTrue(loadStaysInLoop("_pointer_known_offset_body"), "a known offset from a pointer is no named place");
        assertTrue(loadStaysInLoop("_slot_unknown_place_body"), "an unknown place of a slot stays");
        assertFalse(loadStaysInLoop("_global_unknown_place_body"), "any place of a global moves");
        assertFalse(loadStaysInLoop("_slot_known_place_body"), "a known place of a slot moves");
    }
}
