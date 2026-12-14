/* Java-side driver for the dampfrMirAnalysisDiff harness.
 *
 * Reads one .c file, runs dampf's frontend + MIR lowering, then Hints.strip (which runs
 * Ranges before removing hint branches) and CountedLoops.find, and prints the analysis result
 * as text. Format matches `dampfr-mir ranges <file.c>` byte-for-byte on the
 * analysis-known-passing subset.
 *
 * Exit codes:
 *   0   success, dump on stdout
 *   2   skip (program uses features outside the slice)
 *   1   hard failure
 *
 * Compiled once by the harness against compiler/dampf/build/classes/java/main and the antlr4-runtime
 * jar; invoked once per .c file.
 */

import dampf.Compiler;
import dampf.ast.Function;
import dampf.ast.Program;
import dampf.frontend.CompileError;
import dampf.mir.Block;
import dampf.mir.CountedLoops;
import dampf.mir.Hints;
import dampf.mir.Instr;
import dampf.mir.Lower;
import dampf.mir.MFunction;
import dampf.mir.MModule;
import dampf.mir.MType;
import dampf.mir.Ranges;

import java.nio.file.Path;
import java.util.HashMap;
import java.util.IdentityHashMap;
import java.util.List;
import java.util.Map;

public final class RangesDump {
    public static void main(String[] args) {
        if (args.length < 1) {
            System.err.println("usage: RangesDump <file.c> [include-dir ...]");
            System.exit(2);
        }
        Path source = Path.of(args[0]);
        java.util.List<Path> includes = new java.util.ArrayList<>();
        for (int i = 1; i < args.length; i++) includes.add(Path.of(args[i]));

        Program program;
        try {
            program = Compiler.frontEnd(new Compiler.Options(
                    List.of(source), includes, List.of(), "test_main", Path.of("unused.sfc")));
        } catch (CompileError e) {
            for (var d : e.diagnostics()) System.err.println(d);
            System.exit(1);
            return;
        } catch (Exception e) {
            System.err.println("compile error: " + e);
            System.exit(1);
            return;
        }

        Function entry = program.function("test_main");
        if (entry == null || !entry.isDefined()) {
            System.err.println("skip: no test_main");
            System.exit(2);
        }

        // Interrupt handlers get a per-context copy of every function main also reaches
        // (ADR-6FQ4NSHE). Done here, before Lower, to mirror dampf.Compiler's flow.
        try {
            program = dampf.check.ContextCopies.of(program, entry).program();
        } catch (CompileError e) {
            for (var d : e.diagnostics()) System.err.println(d);
            System.exit(1);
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

        Map<MFunction, Ranges> all;
        try {
            all = Hints.strip(m);
        } catch (Exception e) {
            System.err.println("skip: ranges: " + e);
            System.exit(2);
            return;
        }

        StringBuilder out = new StringBuilder();
        for (MFunction f : m.functions()) {
            out.append("func @").append(f.name()).append('\n');
            Map<Instr, Integer> ids = numberInstructions(f);
            Ranges r = all.get(f);
            for (Block b : f.blocks()) {
                out.append("  ").append(b.name()).append(":\n");
                for (Instr i : b.instrs()) {
                    if (!isInt(i.type())) continue;
                    Ranges.Range s = r.of(i);
                    Ranges.Range u = r.ofUnsigned(i);
                    int id = ids.getOrDefault(i, -1);
                    out.append("    %").append(id).append(' ').append(i.type()).append(": ");
                    if (s == null || u == null) {
                        out.append("unreached");
                    } else {
                        out.append("s=").append(s).append(" u=").append(u);
                    }
                    out.append('\n');
                }
            }

            // Counted loops. Match the Rust formatter in main.rs cmd_ranges.
            List<CountedLoops.Loop> loops = CountedLoops.find(f);
            if (!loops.isEmpty()) {
                out.append("  loops:\n");
                for (CountedLoops.Loop l : loops) {
                    out.append("    head=").append(l.head().name());
                    out.append(" counters=[");
                    int k = 0;
                    for (CountedLoops.Counter c : l.counters()) {
                        if (k++ != 0) out.append(',');
                        out.append('%').append(ids.getOrDefault(c.phi(), -1)).append(':').append(c.c());
                    }
                    out.append("] exits=[");
                    k = 0;
                    for (CountedLoops.Exit e : l.exits()) {
                        if (k++ != 0) out.append(',');
                        int cid = ids.getOrDefault(e.counter().phi(), -1);
                        out.append(e.block().name()).append(':').append(e.stay());
                        if (e.widened()) out.append("zext(%").append(cid).append(')');
                        else if (e.stepped()) out.append("step(%").append(cid).append(')');
                        else out.append('%').append(cid);
                        out.append("->").append(e.out().name());
                    }
                    out.append("]\n");
                }
            }
        }
        System.out.print(out);
    }

    private static boolean isInt(MType t) {
        return t == MType.I1 || t == MType.I8 || t == MType.I16 || t == MType.I32;
    }

    /** Mirrors `MFunction.number`: value-producing instructions get %0, %1, ... in block order. */
    private static Map<Instr, Integer> numberInstructions(MFunction f) {
        Map<Instr, Integer> ids = new IdentityHashMap<>();
        int n = 0;
        for (Block b : f.blocks()) {
            for (Instr i : b.instrs()) {
                if (i.type() == MType.VOID) {
                    ids.put(i, -1);
                } else {
                    ids.put(i, n++);
                }
            }
        }
        return ids;
    }
}
