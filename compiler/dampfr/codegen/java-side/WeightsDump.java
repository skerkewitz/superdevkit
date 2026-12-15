/* Java-side driver for the dampfrWeightsDiff harness.
 *
 * Reads one .c file, runs it through dampf's frontend + MIR lowering (no optimizer passes), and
 * prints the block weights for every function via `dampf.backend.Weights.of` (no profile). The
 * format matches `dampfr-dump weights <file.c>` byte-for-byte:
 *
 *     func <name>
 *       <block-name> <weight>
 *       ...
 *
 * Weights are printed as `%.6f` so Java's `Double.toString` quirks (1.0 vs 1) do not matter.
 *
 * The driver sits in the `dampf.backend` package so it can call `Weights.of` (package-private).
 *
 * Exit codes:
 *   0   success
 *   2   skip (program uses features outside the slice: interrupt handler, missing test_main)
 *   1   hard failure (compile error)
 */

package dampf.backend;

import dampf.Compiler;
import dampf.ast.Function;
import dampf.ast.Program;
import dampf.frontend.CompileError;
import dampf.mir.Block;
import dampf.mir.Lower;
import dampf.mir.MFunction;
import dampf.mir.MModule;

import java.nio.file.Path;
import java.util.List;
import java.util.Map;

public final class WeightsDump {
    public static void main(String[] args) {
        if (args.length < 1) {
            System.err.println("usage: WeightsDump <file.c> [include-dir ...]");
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
            Map<String, Double> w = Weights.of(f, null);
            for (Block b : f.blocks()) {
                double weight = w.getOrDefault(b.name(), 0.0);
                out.append("  ").append(b.name()).append(' ')
                        .append(String.format(java.util.Locale.ROOT, "%.6f", weight))
                        .append('\n');
            }
        }
        System.out.print(out);
    }
}
