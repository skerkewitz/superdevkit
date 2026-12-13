package dampf.backend;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;

import dampf.lir.LFunction;
import dampf.lir.LParser;
import dampf.lir.LSourceLine;
import dampf.lir.LUnit;
import dampf.mir.CountedLoops;
import dampf.mir.MFunction;
import dampf.mir.MirParser;
import dampf.mir.Ranges;
import dampf.target.MasterCycles;
import org.junit.jupiter.api.Test;

class TimingTest {
    @Test
    void aLoopLongerThanTheWideningLimitIsBounded() {
        String loop = """
                global @_a : 1536

                func @_clear() -> void {
                b0_entry:
                    jump b1_for
                b1_for:
                    %0 = phi i16 [b0_entry, 0], [b2_body, %4]
                    %1 = cmp ult i16 %0, 768
                    br %1, b2_body, b3_end
                b2_body:
                    %2 = shl i16 %0, 1
                    %3 = ptradd @_a, i16 %2
                    store i16 %3, 0
                    %4 = add i16 %0, 1
                    jump b1_for
                b3_end:
                    ret
                }
                """;
        MFunction f = MirParser.parse(loop).function("_clear");
        assertEquals(769, Timing.headRuns(CountedLoops.find(f).getFirst(), new Ranges(f)));
    }

    @Test
    void aBranchLineGetsBestNotTakenAndWorstTaken() {
        // if (x) return; — the beq's target is on the next C line, so the branch line's span has
        // no label inside it and the cost is well-defined.
        LUnit u = LParser.parse(""
                + ".proc f\n"
                + "; a.c:3   if (x) return;\n"
                + "        lda     z:_x\n"
                + "        beq     cont\n"
                + "        rtl\n"
                + "; a.c:4   y++;\n"
                + "cont:\n"
                + "        inc     z:_y\n"
                + "        rtl\n"
                + ".endproc\n");
        LFunction f = u.functions().getFirst();
        Timing.lineCosts(f, MasterCycles.Code.FAST);
        LSourceLine header = (LSourceLine) f.blocks().get(0).items().stream()
                .filter(i -> i instanceof LSourceLine).findFirst().orElseThrow();
        MasterCycles.Range r = header.cycles();
        // A conditional branch costs 12 mc not taken and 18 taken, so the branch line's best
        // case is 6 mc cheaper than its worst case; whatever the other instructions add.
        assertEquals(r.best() + 6, r.worst(), () -> "best=" + r.best() + " worst=" + r.worst());
    }

    @Test
    void aLineWithALabelGetsNoCost() {
        LUnit u = LParser.parse(""
                + ".proc f\n"
                + "; a.c:3   do { y++; } while (--x);\n"
                + ":\n"
                + "        inc     z:_y\n"
                + "        dec     z:_x\n"
                + "        bne     :-\n"
                + "        rtl\n"
                + ".endproc\n");
        LFunction f = u.functions().getFirst();
        Timing.lineCosts(f, MasterCycles.Code.FAST);
        LSourceLine header = (LSourceLine) f.blocks().get(0).items().stream()
                .filter(i -> i instanceof LSourceLine).findFirst().orElseThrow();
        assertNull(header.cycles());
    }

    /** The cycles of the only C line of this code, or null. */
    private static MasterCycles.Range line(String code) {
        LFunction f = LParser.parse(".proc f\n; a.c:3   b = a;\n" + code + "        rtl\n.endproc\n").functions().getFirst();
        Timing.lineCosts(f, MasterCycles.Code.FAST);
        return ((LSourceLine) f.blocks().getFirst().items().stream().filter(i -> i instanceof LSourceLine).findFirst().orElseThrow()).cycles();
    }

    @Test
    void aBlockMoveCostsItsCyclesForEveryByte() {
        int rest = line("        lda #$0027\n").worst();
        assertEquals(MasterCycles.Range.of(rest + 40 * 46), line("        lda #$0027\n        mvn #$7E,#$7E\n"));
        // out of constant data in FastROM one of the two accesses is faster
        assertEquals(MasterCycles.Range.of(rest + 40 * 44), line("        lda #$0027\n        mvn #^_table,#$7E\n"));
    }

    @Test
    void aBlockMoveOfUnknownLengthHasNoWorstCase() {
        assertNull(line("        lda _n\n        mvn #$7E,#$7E\n"));
    }
}
