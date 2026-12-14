/* Java-side driver for the dampfrTimingDiff harness.
 *
 * Reads one .c file, runs it through dampf's full backend (frontend + MIR + MirCodeGen), and
 * emits:
 *   1. stdout:  `func <name>\n  bound <best> <worst>` per function (Java's reference bounds).
 *   2. --bundle <path>:  everything dampfr needs to reproduce those bounds, split into sections:
 *        ===META===
 *        func <name>
 *          order <bname> <bname> ...
 *          loop <label> <rounds>
 *          ...
 *        ===MIR===
 *        <MIR text via dampf.mir.Printer.print(module)>
 *        ===LIR===
 *        <LIR text via dampf.lir.LPrinter.print(unit)>
 *
 * The driver sits in the `dampf.backend` package so it can read MirCodeGen's package-private
 * `written` map and call `Timing.of` directly with `callees -> Bound(0, 0)` (the convention
 * MirCodeGen's own worstOf() uses).
 *
 * Exit codes:
 *   0   success
 *   2   skip (program uses features outside the slice, e.g. interrupt handler, no test_main,
 *       or MirCodeGen fails for any reason this slice does not model)
 *   1   hard failure (compile error from the frontend)
 */

package dampf.backend;

import dampf.Compiler;
import dampf.ast.Function;
import dampf.ast.Interrupt;
import dampf.ast.Program;
import dampf.frontend.CompileError;
import dampf.lir.LFunction;
import dampf.lir.LUnit;
import dampf.mir.Block;
import dampf.mir.Lower;
import dampf.mir.MFunction;
import dampf.mir.MModule;
import dampf.target.MasterCycles;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;

public final class TimingDump {
    public static void main(String[] args) {
        if (args.length < 1) {
            System.err.println("usage: TimingDump <file.c> [--bundle <path>] [include-dir ...]");
            System.exit(2);
            return;
        }
        Path source = Path.of(args[0]);
        Path bundleOut = null;
        List<Path> includes = new ArrayList<>();
        for (int i = 1; i < args.length; i++) {
            if (args[i].equals("--bundle") && i + 1 < args.length) {
                bundleOut = Path.of(args[i + 1]);
                i++;
            } else {
                includes.add(Path.of(args[i]));
            }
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

        MModule mir;
        try {
            mir = Lower.lower(program);
        } catch (Exception e) {
            System.err.println("skip: lower failed: " + e);
            System.exit(2);
            return;
        }

        MirCodeGen gen;
        try {
            gen = new MirCodeGen(mir, entry.label(),
                    f -> f, (f, b) -> null, dampf.util.PassLimit.none())
                    .fastRom(true);
            gen.generate();
        } catch (Exception e) {
            System.err.println("skip: MirCodeGen failed: " + e);
            System.exit(2);
            return;
        }

        MasterCycles.Code code = MasterCycles.Code.FAST;

        // Compute bounds via Timing.of directly with callees → Bound(0, 0), matching MirCodeGen's
        // worstOf() convention.
        StringBuilder bounds = new StringBuilder();
        StringBuilder meta = new StringBuilder();
        LUnit unit = new LUnit();
        for (MFunction f : mir.functions()) {
            MirCodeGen.Written w = gen.written.get(f);
            if (w == null) {
                // function has no code (e.g. inlined everywhere, asm, or check-only)
                continue;
            }
            Timing.Bound b = Timing.of(f, w.code(), w.loopBounds(), w.order(), w.ranges(), code,
                    callee -> new Timing.Bound(0, 0));
            bounds.append("func ").append(f.name()).append('\n');
            bounds.append("  bound ").append(b.best()).append(' ').append(b.worst()).append('\n');

            meta.append("func ").append(f.name()).append('\n');
            meta.append("  order");
            for (Block bb : w.order()) {
                meta.append(' ').append(bb.name());
            }
            meta.append('\n');
            w.loopBounds().forEach((label, rounds) -> {
                meta.append("  loop ").append(label).append(' ').append(rounds).append('\n');
            });

            unit.add(w.code());
        }
        System.out.print(bounds);

        if (bundleOut != null) {
            StringBuilder bundle = new StringBuilder();
            bundle.append("===META===\n").append(meta);
            bundle.append("===MIR===\n").append(dampf.mir.Printer.print(mir));
            bundle.append("===LIR===\n").append(dampf.lir.LPrinter.print(unit, code));
            try {
                Files.writeString(bundleOut, bundle.toString());
            } catch (IOException e) {
                System.err.println("cannot write bundle " + bundleOut + ": " + e);
                System.exit(1);
            }
        }
    }
}
