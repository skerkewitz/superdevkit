/* Java-side driver for the dampfrLirDiff harness.
 *
 * Reads one .c file, runs it through dampf's frontend + MIR + MirCodeGen, and prints the LIR of
 * every function (its post-selection LFunction) through `dampf.lir.LPrinter.print(unit, code)`
 * — the same bytes `dampfr-dump lir-dump <file>` is expected to produce.
 *
 * A program with interrupt handlers (DAMPF_INTERRUPT) goes through ContextCopies before Lower, as in
 * dampf.Compiler. Its text begins with the equates of each context's frames and direct page.
 *
 * Between Lower and MirCodeGen it does what dampf.Compiler does: Reachable, Optimizer and
 * VariableBanks. With --raw-mir it does none of them: more shapes of MIR for the tests, but code
 * dampf never generates (the dampfrLirRawMirDiff harness).
 *
 * A function written in assembly (DAMPF_ASM) has no LIR. Its C body has: dampf compiles it for its
 * check of the assembly, as _dampf_check_<name>, and so it is printed, after the other functions.
 *
 * The dampfrLirRunDiff harness (LirRun) calls of() for the same text and the modules of the ROM it
 * belongs to.
 *
 * Mirrors the shape of TimingDump: lives in `dampf.backend` so it can read `MirCodeGen.written`
 * (package-private) and so Gradle can compile it against the compiled Java classes without
 * touching any file under compiler/dampf/src/main/java.
 *
 * Exit codes:
 *   0   success, LIR text on stdout
 *   2   skip (program uses features outside this slice, e.g. no test_main)
 *   1   hard failure (compile error from the frontend)
 */

package dampf.backend;

import dampf.AsmPrograms;
import dampf.Compiler;
import dampf.ast.Function;
import dampf.ast.Interrupt;
import dampf.ast.Program;
import dampf.check.ContextCopies;
import dampf.frontend.CompileError;
import dampf.lir.LUnit;
import dampf.mir.Lower;
import dampf.mir.MFunction;
import dampf.mir.MModule;
import dampf.mir.Optimizer;
import dampf.mir.Reachable;
import dampf.target.MasterCycles;
import dampf.target.SnesTarget;

import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.EnumMap;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;

public final class LirDump {
    public static void main(String[] arguments) {
        boolean raw = arguments.length > 0 && arguments[0].equals("--raw-mir");
        String[] args = raw ? Arrays.copyOfRange(arguments, 1, arguments.length) : arguments;
        if (args.length < 1) {
            System.err.println("usage: LirDump [--raw-mir] <file.c> [include-dir ...]");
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

        try {
            System.out.print(of(program, raw).lir());
        } catch (Skip e) {
            System.err.println("skip: " + e.getMessage());
            System.exit(2);
        } catch (CompileError e) {
            e.diagnostics().forEach(System.err::println);
            System.exit(1);
        }
    }

    /** Why a program is left out: it uses something outside the slices ported so far. */
    public static final class Skip extends Exception {
        private static final long serialVersionUID = 1;

        Skip(String why) {
            super(why);
        }
    }

    /**
     * dampf's code for a program: the LIR of every function as text, the modules of its ROM that
     * dampf generates, those written by hand (DAMPF_ASM), and the interrupts it handles.
     */
    public record Code(String lir, List<String> modules, List<String> assembly, Set<Interrupt> interrupts) {}

    public static Code of(Program source, boolean raw) throws Skip, CompileError {
        Program program = source;
        Function entry = program.function("test_main");
        if (entry == null || !entry.isDefined()) {
            throw new Skip("no test_main");
        }

        AsmPrograms asm;
        try {
            asm = AsmPrograms.of(program, entry);
        } catch (Exception e) {
            throw new Skip("the assembly functions: " + e);
        }
        ContextCopies.Result copies = ContextCopies.of(program, entry);
        program = copies.program();
        Map<String, Interrupt> contexts = new HashMap<>();
        copies.contexts().forEach((f, c) -> contexts.put(f.label(), c));
        Map<Interrupt, String> handlers = new EnumMap<>(Interrupt.class);
        program.functions().stream().filter(f -> f.interrupt() != null && f.isDefined())
                .forEach(f -> handlers.put(f.interrupt(), f.label()));

        MModule mir;
        try {
            mir = Lower.lower(program, asm.locals(), true);
        } catch (Exception e) {
            throw new Skip("lower failed: " + e);
        }

        MirCodeGen gen;
        List<String> modules;
        Set<String> secondBank = Set.of();
        try {
            if (!raw) {
                Reachable.run(mir, asm.roots(handlers.values()));
                Optimizer.run(mir, false, true, dampf.util.PassLimit.none());
                Set<String> named = asm.named();
                secondBank = VariableBanks.secondBank(mir.globals().stream().filter(g -> !g.readOnly())
                        .map(g -> new VariableBanks.Item(g.symbol(), Math.max(1, g.size()), named.contains(g.symbol()))).toList());
            }
            gen = new MirCodeGen(mir, entry.label(),
                    f -> f, null, dampf.util.PassLimit.none())   // null: no profile, as without --profile
                    .fastRom(true).secondBank(secondBank).interrupts(contexts, handlers);
            asm.tell(gen);
            modules = gen.generate();
        } catch (Exception e) {
            throw new Skip("MirCodeGen failed: " + e);
        }

        MasterCycles.Code code = new MasterCycles.Code(true, secondBank);
        LUnit unit = new LUnit();
        for (MFunction f : mir.functions()) {
            MirCodeGen.Written w = gen.written.get(f);
            if (w == null) {
                continue;   // function has no code (inlined, asm)
            }
            // Timing.lineCosts sets the per-line cycles on LSourceLine headers; MirCodeGen's own
            // text() path does this when it writes the module text, but here we go straight to
            // LPrinter on the function's LFunction so we need to invoke it ourselves (idempotent).
            Timing.lineCosts(w.code(), code);
            unit.add(w.code());
        }
        StringBuilder text = new StringBuilder();
        gen.directPage.forEach((c, page) -> text.append(
                String.format("%s_%s = $%04X%n", Selection.FRAME, c.key, page + SnesTarget.FRAME_START)));
        gen.directPage.forEach((c, page) -> text.append(String.format("dampf_%s_dp = $%04X%n", c.key, page)));
        return new Code(text + dampf.lir.LPrinter.print(unit, code), modules, asm.texts(), handlers.keySet());
    }
}
