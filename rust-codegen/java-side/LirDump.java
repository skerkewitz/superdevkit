/* Java-side driver for the rustLirDiff harness.
 *
 * Reads one .c file, runs it through dampf's frontend + MIR + MirCodeGen, and prints the LIR of
 * every function (its post-selection LFunction) through `dampf.lir.LPrinter.print(unit, code)`
 * — the same bytes a Rust `rust-codegen lir-dump <file>` is expected to produce.
 *
 * Mirrors the shape of TimingDump: lives in `dampf.backend` so it can read `MirCodeGen.written`
 * (package-private) and so Gradle can compile it against the compiled Java classes without
 * touching any file under compiler/src/main/java.
 *
 * Exit codes:
 *   0   success, LIR text on stdout
 *   2   skip (program uses features outside this slice, e.g. interrupt handler or no test_main)
 *   1   hard failure (compile error from the frontend)
 */

package dampf.backend;

import dampf.Compiler;
import dampf.ast.Function;
import dampf.ast.Program;
import dampf.frontend.CompileError;
import dampf.lir.LUnit;
import dampf.mir.Lower;
import dampf.mir.MFunction;
import dampf.mir.MModule;
import dampf.target.MasterCycles;

import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;

public final class LirDump {
    public static void main(String[] args) {
        if (args.length < 1) {
            System.err.println("usage: LirDump <file.c> [include-dir ...]");
            System.exit(2);
            return;
        }
        Path source = Path.of(args[0]);
        List<Path> includes = new ArrayList<>();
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
        LUnit unit = new LUnit();
        for (MFunction f : mir.functions()) {
            MirCodeGen.Written w = gen.written.get(f);
            if (w == null) {
                continue;   // function has no code (inlined, asm, or check-only)
            }
            // Timing.lineCosts sets the per-line cycles on LSourceLine headers; MirCodeGen's own
            // text() path does this when it writes the module text, but here we go straight to
            // LPrinter on the function's LFunction so we need to invoke it ourselves (idempotent).
            Timing.lineCosts(w.code(), code);
            unit.add(w.code());
        }
        System.out.print(dampf.lir.LPrinter.print(unit, code));
    }
}
