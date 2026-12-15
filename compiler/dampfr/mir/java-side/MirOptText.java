/* Java-side driver for the dampfrMirOptDiff harness.
 *
 * Reads one .c file, runs it through dampf's frontend + MIR lowering + MIR Optimizer, and
 * prints the optimised MIR as text via `dampf.mir.Printer.print`. Format matches
 * `dampfr-mir mir-opt <file.c>` byte-for-byte on the opt-known-passing subset.
 *
 * Exit codes:
 *   0   success, MIR text on stdout
 *   2   skip (program uses features outside the slice: interrupt handler, missing test_main,
 *       … — matches MirText, MirGlobals and Rust's main.rs)
 *   1   hard failure (compile or optimizer error) — a bug
 *
 * Compiled once by the harness against compiler/dampf/build/classes/java/main and the antlr4-runtime
 * jar; invoked once per .c file.
 */

import dampf.Compiler;
import dampf.ast.Function;
import dampf.ast.Program;
import dampf.frontend.CompileError;
import dampf.mir.Lower;
import dampf.mir.MModule;
import dampf.mir.Optimizer;
import dampf.mir.Printer;

import java.nio.file.Path;
import java.util.List;

public final class MirOptText {
    public static void main(String[] args) {
        if (args.length < 1) {
            System.err.println("usage: MirOptText <file.c> [include-dir ...]");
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

        try {
            Optimizer.run(m);
        } catch (Exception e) {
            System.err.println("optimize error: " + e);
            System.exit(1);
            return;
        }

        System.out.print(Printer.print(m));
    }
}
