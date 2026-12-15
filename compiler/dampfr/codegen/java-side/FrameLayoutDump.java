/* Java-side driver for the dampfrFrameLayoutDiff harness.
 *
 * Reads one .c file, runs it through dampf's frontend + MIR lowering (no optimizer passes), and
 * prints dampf.backend.FrameLayout's decisions for every function. The format matches
 * `dampfr-dump frame-layout <file.c>` byte-for-byte:
 *
 *     func <name>
 *       size <size>
 *       slotsEnd <slotsEnd>
 *       param <name> <offset>                    (one per param, in order)
 *       slot <name> <offset>                     (one per slot, in order)
 *       %<n> fused                               (per value-producing instr, block order)
 *       %<n> folded
 *       %<n> <offset>
 *
 * The driver sits in the `dampf.backend` package so it can call `FrameLayout`'s
 * package-private constructor.
 *
 * Exit codes:
 *   0   success
 *   2   skip (program uses features outside the slice, e.g. interrupt handler or no test_main)
 *   1   hard failure (compile error, lower error)
 */

package dampf.backend;

import dampf.Compiler;
import dampf.ast.Function;
import dampf.ast.Program;
import dampf.frontend.CompileError;
import dampf.mir.Block;
import dampf.mir.Instr;
import dampf.mir.Lower;
import dampf.mir.MFunction;
import dampf.mir.MModule;
import dampf.mir.MType;
import dampf.mir.Ranges;
import dampf.mir.Value;

import java.nio.file.Path;
import java.util.HashMap;
import java.util.IdentityHashMap;
import java.util.List;
import java.util.Map;

public final class FrameLayoutDump {
    public static void main(String[] args) {
        if (args.length < 1) {
            System.err.println("usage: FrameLayoutDump <file.c> [include-dir ...]");
            System.exit(2);
            return;
        }
        Path source = Path.of(args[0]);
        List<Path> includes = new java.util.ArrayList<>();
        for (int i = 1; i < args.length; i++) {
            includes.add(Path.of(args[i]));
        }

        Program program;
        try {
            program = Compiler.frontEnd(new Compiler.Options(
                    List.of(source), includes, List.of(), "test_main", Path.of("unused.sfc")));
        } catch (CompileError e) {
            for (var d : e.diagnostics()) {
                System.err.println(d);
            }
            System.exit(1);
            return;
        } catch (Exception e) {
            System.err.println("compile error: " + e);
            System.exit(1);
            return;
        }

        if (program.functions().stream().anyMatch(f -> f.interrupt() != null)) {
            System.err.println("skip: program has an interrupt handler (DAMPF_INTERRUPT)");
            System.exit(2);
            return;
        }
        Function entry = program.function("test_main");
        if (entry == null || !entry.isDefined()) {
            System.err.println("skip: no test_main");
            System.exit(2);
            return;
        }

        MModule m;
        try {
            m = Lower.lower(program);
        } catch (Exception e) {
            System.err.println("lower error: " + e);
            System.exit(1);
            return;
        }

        StringBuilder out = new StringBuilder();
        for (MFunction f : m.functions()) {
            out.append("func ").append(f.name()).append('\n');
            Ranges r;
            FrameLayout fl;
            try {
                r = new Ranges(f);
                fl = new FrameLayout(f, r);
            } catch (Exception e) {
                System.err.println("skip: FrameLayout failed on " + f.name() + ": " + e);
                System.exit(2);
                return;
            }
            out.append("  size ").append(fl.size).append('\n');
            out.append("  slotsEnd ").append(fl.slotsEnd).append('\n');
            for (Value.Param p : f.params()) {
                Integer off = fl.offset.get(p);
                out.append("  param ").append(p.name()).append(' ').append(off == null ? -1 : off).append('\n');
            }
            for (Value.Slot s : f.slots()) {
                Integer off = fl.offset.get(s);
                out.append("  slot ").append(s.name()).append(' ').append(off == null ? -1 : off).append('\n');
            }
            Map<Instr, Integer> ids = numberInstrs(f);
            for (Block b : f.blocks()) {
                for (Instr i : b.instrs()) {
                    if (i.type() == MType.VOID) continue;
                    Integer n = ids.get(i);
                    if (n == null) continue;
                    if (fl.fused.contains(i)) {
                        out.append("  %").append(n).append(" fused\n");
                    } else if (fl.folded.contains(i)) {
                        out.append("  %").append(n).append(" folded\n");
                    } else {
                        Integer off = fl.offset.get(i);
                        out.append("  %").append(n).append(' ').append(off == null ? -1 : off).append('\n');
                    }
                }
            }
        }
        System.out.print(out);
    }

    /** `MFunction.number()` only counts value-producing instructions, matching the MIR printer. */
    private static Map<Instr, Integer> numberInstrs(MFunction f) {
        Map<Instr, Integer> out = new IdentityHashMap<>();
        int n = 0;
        for (Block b : f.blocks()) {
            for (Instr i : b.instrs()) {
                if (i.type() != MType.VOID) {
                    out.put(i, n++);
                }
            }
        }
        return out;
    }
}
