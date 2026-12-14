/* Java-side driver for the dampfrMirDiff harness.
 *
 * Reads one .c file, runs it through dampf's frontend + MIR lowering + MIR interpreter, and
 * prints each scalar global's label and its bytes (little-endian hex) after test_main returns.
 * Format matches dampfr-mir's CLI exactly, so a plain string diff decides.
 *
 * Exit codes:
 *   0   success, globals printed on stdout
 *   2   skip (program uses features the Rust side cannot handle too: interrupt handler,
 *       non-scalar global, pointer global, assembly function, call to a prototype etc.)
 *   1   hard failure (compile error, interpreter error) — a bug
 *
 * Compiled once by the harness against compiler/dampf/build/classes/java/main and the antlr4-runtime
 * jar; invoked once per .c file.
 */

import dampf.Compiler;
import dampf.ast.Function;
import dampf.ast.Program;
import dampf.ast.Type;
import dampf.ast.Variable;
import dampf.frontend.CompileError;
import dampf.mir.Interpreter;
import dampf.mir.Lower;
import dampf.mir.MModule;

import java.nio.file.Path;
import java.util.List;
import java.util.Locale;

public final class MirGlobals {
    public static void main(String[] args) {
        if (args.length < 1) {
            System.err.println("usage: MirGlobals <file.c> [include-dir ...]");
            System.exit(2);
        }
        Path source = Path.of(args[0]);
        List<Path> includes = new java.util.ArrayList<>();
        for (int i = 1; i < args.length; i++) includes.add(Path.of(args[i]));

        Program program;
        try {
            program = Compiler.frontEnd(new Compiler.Options(
                    List.of(source), includes, List.of(), "test_main", Path.of("unused.sfc")));
        } catch (CompileError e) {
            // A compile error is the user's bug; it means both reference (clang) and dampf can't
            // build this file. Report as hard failure so the harness surfaces it.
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

        Interpreter in = new Interpreter(m, 200_000_000L);
        try {
            in.call(entry.label(), List.of());
        } catch (Exception e) {
            // A test that waits for a hardware interrupt (interrupts.c, context_copies.c)
            // trips the interpreter's step limit on both sides — treat it as a skip so the
            // Rust CLI's same skip lines up.
            if (e.getMessage() != null && e.getMessage().contains("endless loop?")) {
                System.err.println("skip: interpret: " + e.getMessage());
                System.exit(2);
                return;
            }
            System.err.println("interpret error: " + e);
            System.exit(1);
            return;
        }

        // Print each scalar global in declaration order, matching dampfr-mir's `<label> <hex>` format.
        StringBuilder out = new StringBuilder();
        for (Variable v : program.globals()) {
            // Only scalars; mirror what dampfr-mir prints (its frontend has no arrays/structs).
            if (!(v.type() instanceof Type.Int)) continue;
            if (v.readOnly()) continue; // dampf's const-in-ROM; Rust side has no such globals yet
            int size = v.type().size();
            long bits = in.load(in.addressOf(v.label()), size);
            StringBuilder hex = new StringBuilder();
            for (int i = 0; i < size; i++) {
                hex.append(String.format(Locale.ROOT, "%02x", (bits >> (8 * i)) & 0xFF));
            }
            out.append(v.label()).append(' ').append(hex).append('\n');
        }
        System.out.print(out);
    }
}
