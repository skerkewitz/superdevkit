/* Java-side half of the dampfrLirRunDiff harness: does the code dampfr selects compute the right values?
 *
 * The LIR harnesses compare text, which shows that code differs, not that it is wrong. This one
 * runs it. For every exec test:
 *
 *   1. The expected values of the globals come from the PC, as ExecutionTest defines them
 *      (PcReference: clang on x86-64, the test's own undefined behaviour checked first).
 *   2. The control: every .proc of dampf's modules is replaced by the one LirDump prints, the ROM is
 *      linked again and runs in dampf's emulator (EmulatorRunner). It must give the PC's values. If
 *      it does not, the harness is broken, whatever dampfr's code does, and the run fails.
 *   3. The same exchange with the LIR of `dampfr-dump lir-dump`.
 *
 * The runtime, the data and the linker are dampf's in both, so only the functions' code is judged,
 * and where the frames of its interrupt contexts lie: their equates are exchanged with the code.
 * The files of functions written in assembly (DAMPF_ASM) are linked as they are; the LIR of their
 * C bodies is not in the ROM and not run.
 *
 * A program with interrupt handlers also runs under InterruptCheck, control and dampfr's code: an
 * interrupt may not touch what the main code holds. The programs of the fixtures' folder are there
 * for this: an interrupt comes before every instruction of their main code, and the values must
 * still be the PC's.
 *
 * Both sides must have the same functions: one that dampfr lacks would leave Java's code in the ROM.
 *
 * Usage: LirRun <dampfr binary> <exec dir> <interrupt fixtures dir> <output dir> <known-passing list>
 *        LirRun --raw-mir <dampfr binary> <exec dir> <interrupt fixtures dir> <output dir>
 *        (working directory: the repository's top folder)
 *
 * With --raw-mir (the dampfrLirRawMirRunDiff task) the MIR optimizer is off on both sides, code dampf
 * never generates. There is no list: dampfr's results are only reported.
 *
 * Exit codes: 0 all listed tests are right; 1 a listed test is not, or the control failed.
 */

package dampf.exec;

import dampf.Compiler;
import dampf.ast.Program;
import dampf.backend.LirDump;
import dampf.mir.Lower;
import dampf.snes.RomBuilder;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.TreeSet;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.Future;
import java.util.regex.Matcher;
import java.util.regex.Pattern;
import java.util.stream.Stream;

public final class LirRun {
    private static final Pattern PROC = Pattern.compile("(?ms)^\\.proc (\\S+)\\n.*?^\\.endproc$");
    /** Debug lines name files that only the module's own header declares; they make no code. */
    private static final Pattern DEBUG = Pattern.compile("(?m)^ *\\.dbg .*\\n");
    /** Where an interrupt context's frames and its direct page lie. */
    private static final Pattern CONTEXT = Pattern.compile("(?m)^(dampf_frame_[a-z]+|dampf_[a-z]+_dp) = \\$[0-9A-F]{4}");
    private static final int WRONG_SHOWN = 3;
    /** Unoptimised code runs six times as many instructions: an interrupt before every seventh one. */
    private static final int RAW_STRIDE = 7;

    private enum Verdict { RIGHT, WRONG, SKIPPED, BROKEN }

    /** {@code why}: the reason, for every verdict but RIGHT. */
    private record Outcome(Verdict verdict, String why) {}

    private final Path dampfr;
    private final Path fixtures;
    private final Path out;
    private final boolean raw;
    private final EmulatorRunner emulator = new EmulatorRunner();

    private LirRun(Path dampfr, Path fixtures, Path out, boolean raw) {
        this.dampfr = dampfr;
        this.fixtures = fixtures;
        this.out = out;
        this.raw = raw;
    }

    public static void main(String[] arguments) throws Exception {
        boolean raw = arguments[0].equals("--raw-mir");
        List<String> args = List.of(arguments).subList(raw ? 1 : 0, arguments.length);
        LirRun run = new LirRun(Path.of(args.get(0)), Path.of(args.get(2)), Path.of(args.get(3)), raw);
        List<Path> sources = new ArrayList<>();
        for (String dir : args.subList(1, 3)) {
            try (Stream<Path> s = Files.list(Path.of(dir))) {
                s.filter(p -> p.toString().endsWith(".c")).sorted().forEach(sources::add);
            }
        }
        Map<String, Future<Outcome>> started = new LinkedHashMap<>();
        try (ExecutorService pool = Executors.newFixedThreadPool(Runtime.getRuntime().availableProcessors())) {
            for (Path source : sources) {
                started.put(source.getFileName().toString().replaceFirst("\\.c$", ""), run.start(source, pool));
            }
        }
        Map<String, Outcome> outcomes = new LinkedHashMap<>();
        for (Map.Entry<String, Future<Outcome>> e : started.entrySet()) {
            outcomes.put(e.getKey(), e.getValue().get());
        }
        System.exit(report(raw, outcomes, raw ? null : Path.of(args.get(4))) ? 0 : 1);
    }

    /** Compiles here, since dampf's front end and back end have static state; the rest runs in the pool. */
    private Future<Outcome> start(Path source, ExecutorService pool) throws IOException {
        Path work = Files.createDirectories(out.resolve(source.getFileName().toString().replaceFirst("\\.c$", "")));
        Program program;
        LirDump.Code java;
        try {
            program = Compiler.frontEnd(new Compiler.Options(
                    List.of(source), List.of(PcReference.KIT_INCLUDE), List.of(), "test_main", work.resolve("unused.sfc")));
            java = LirDump.of(program, raw);
        } catch (LirDump.Skip e) {
            return CompletableFuture.completedFuture(new Outcome(Verdict.SKIPPED, "not run by the port yet: " + e.getMessage()));
        } catch (Exception e) {
            return CompletableFuture.completedFuture(new Outcome(Verdict.BROKEN, "dampf's front end: " + firstLine(e)));
        }
        List<Observed> globals = Observed.of(program);
        return pool.submit(() -> judge(source, work, java, globals));
    }

    private Outcome judge(Path source, Path work, LirDump.Code java, List<Observed> globals) throws Exception {
        Map<String, Long> expected;
        try {
            expected = PcReference.wrap(PcReference.run(source, "test_main", globals, work), globals);
        } catch (IOException e) {
            return new Outcome(Verdict.BROKEN, "no expected values from the PC: " + firstLine(e));
        }
        Map<String, Long> before = new LinkedHashMap<>();
        globals.forEach(g -> before.put(g.path(), g.initial()));
        if (expected.equals(before)) {
            return new Outcome(Verdict.SKIPPED, "proves nothing: no global the test compares changes");
        }
        if (raw) {
            // the optimizer also drops what nothing reaches and gives bank $7F its variables:
            // without it a program can be too large for a ROM, whichever code goes into it
            try {
                List<String> modules = new ArrayList<>(java.modules());
                modules.addAll(java.assembly());
                RomBuilder.buildNative(modules, work.resolve("dampf"), "rom", true, java.interrupts());
            } catch (Exception e) {
                return new Outcome(Verdict.SKIPPED, "dampf's own code from raw MIR does not link: " + firstLine(e));
            }
        }
        boolean anywhere = source.startsWith(fixtures);
        String control = run(java, java.lir(), work.resolve("java"), globals, expected, anywhere);
        if (control != null) {
            return new Outcome(Verdict.BROKEN, control);
        }

        List<String> command = new ArrayList<>(List.of(dampfr.toString(), "lir-dump", "-I", PcReference.KIT_INCLUDE.toString()));
        if (raw) {
            command.add("--raw-mir");
        }
        command.add(source.toString());
        Path lir = work.resolve("dampfr.txt");
        Path errors = work.resolve("dampfr.err.txt");
        int exit = new ProcessBuilder(command).redirectOutput(lir.toFile()).redirectError(errors.toFile()).start().waitFor();
        String message = Files.readString(errors).lines().filter(l -> !l.isBlank()).findFirst().orElse("no message");
        if (exit == 2) {
            return new Outcome(Verdict.SKIPPED, "dampfr: " + message);
        }
        if (exit != 0) {
            return new Outcome(Verdict.WRONG, "no code: dampfr exit " + exit + ": " + message);
        }
        String wrong = run(java, Files.readString(lir), work.resolve("dampfr"), globals, expected, anywhere);
        return wrong == null ? new Outcome(Verdict.RIGHT, "") : new Outcome(Verdict.WRONG, wrong);
    }

    /**
     * Runs dampf's ROM with the functions and the contexts' places of {@code lir} in it; what is
     * wrong, or null. {@code anywhere}: with an interrupt before every instruction as well.
     */
    private String run(LirDump.Code java, String lir, Path work, List<Observed> globals, Map<String, Long> expected, boolean anywhere) {
        Map<String, String> procs = new LinkedHashMap<>();
        Matcher m = PROC.matcher(lir);
        while (m.find()) {
            procs.put(m.group(1), m.group());
        }
        procs.keySet().removeIf(name -> name.startsWith(Lower.CHECK_PREFIX));
        Map<String, String> contexts = new LinkedHashMap<>();
        Matcher e = CONTEXT.matcher(lir);
        while (e.find()) {
            contexts.put(e.group(1), e.group());
        }
        TreeSet<String> missing = new TreeSet<>();
        TreeSet<String> extra = new TreeSet<>(procs.keySet());
        List<String> modules = new ArrayList<>();
        for (String module : java.modules()) {
            String exchanged = PROC.matcher(module).replaceAll(r -> {
                String proc = procs.get(r.group(1));
                extra.remove(r.group(1));
                if (proc == null) {
                    missing.add(r.group(1));
                    return "";
                }
                return Matcher.quoteReplacement(proc);
            });
            exchanged = CONTEXT.matcher(exchanged).replaceAll(r -> {
                String place = contexts.get(r.group(1));
                if (place == null) {
                    missing.add(r.group(1));
                    return "";
                }
                return Matcher.quoteReplacement(place);
            });
            modules.add(DEBUG.matcher(exchanged).replaceAll(""));
        }
        modules.addAll(java.assembly());
        if (!missing.isEmpty() || !extra.isEmpty()) {
            return "other functions than dampf's: missing " + missing + ", extra " + extra;
        }
        RomBuilder.Rom rom;
        try {
            rom = RomBuilder.buildNative(modules, work, "rom", true, java.interrupts());
        } catch (Exception x) {
            return "did not link: " + firstLine(x);
        }
        try {
            Map<String, Long> got;
            if (!anywhere) {   // (nothing in such a program switches interrupts on)
                got = emulator.run(rom, globals).values();
                String wrong = wrong(expected, got);
                if (wrong != null || java.interrupts().isEmpty()) {
                    return wrong;
                }
                return InterruptCheck.run(rom, InterruptCheck.Mode.HARDWARE, 1).wrong();
            }
            for (InterruptCheck.Mode mode : List.of(InterruptCheck.Mode.ANYWHERE_IRQ, InterruptCheck.Mode.ANYWHERE_NMI)) {
                InterruptCheck.Result r = InterruptCheck.run(rom, mode, raw ? RAW_STRIDE : 1);
                String wrong = r.wrong() != null ? r.wrong() : wrong(expected, values(r, globals));
                if (wrong != null) {
                    return mode + ": " + wrong;
                }
            }
            return null;
        } catch (IOException x) {   // the cycle limit
            return "did not end: " + firstLine(x);
        } catch (RuntimeException x) {
            return "crashed: " + firstLine(x);
        }
    }

    /** The globals in the memory a checked run leaves. */
    private static Map<String, Long> values(InterruptCheck.Result r, List<Observed> globals) {
        Map<String, Long> values = new LinkedHashMap<>();
        for (Observed v : globals) {
            Integer base = r.labels().get(v.label());
            if (base == null) {   // left out: no reachable code touches it
                values.put(v.path(), v.initial());
                continue;
            }
            long bits = 0;
            for (int i = 0; i < v.type().size(); i++) {
                bits |= (long) (r.wram()[dampf.target.SnesTarget.wramIndex(base) + v.offset() + i] & 0xFF) << (8 * i);
            }
            values.put(v.path(), v.type().wrap(bits));
        }
        return values;
    }

    /** The values that are not the expected ones, or null. */
    private static String wrong(Map<String, Long> expected, Map<String, Long> got) {
        List<String> wrong = new ArrayList<>();
        expected.forEach((path, value) -> {
            if (!value.equals(got.get(path))) {
                wrong.add(path + " expected " + value + " got " + got.get(path));
            }
        });
        if (wrong.isEmpty()) {
            return null;
        }
        return "wrong: " + String.join("; ", wrong.subList(0, Math.min(WRONG_SHOWN, wrong.size())))
                + (wrong.size() > WRONG_SHOWN ? "; ... (" + wrong.size() + " of " + expected.size() + " values)" : "");
    }

    /** Prints the results; whether they let the build pass. {@code list}: the gate, null without one. */
    private static boolean report(boolean raw, Map<String, Outcome> outcomes, Path list) throws IOException {
        Map<Verdict, Map<String, String>> by = new java.util.EnumMap<>(Verdict.class);
        for (Verdict v : Verdict.values()) {
            by.put(v, new LinkedHashMap<>());
        }
        outcomes.forEach((name, o) -> by.get(o.verdict()).put(name, o.why()));
        Map<String, String> right = by.get(Verdict.RIGHT);
        Map<String, String> broken = by.get(Verdict.BROKEN);
        int ran = right.size() + by.get(Verdict.WRONG).size();
        System.out.println();
        System.out.println((raw ? "dampfrLirRawMirRunDiff (RAW MIR, the optimizer off: not what dampf compiles; reported only): "
                : "dampfrLirRunDiff (optimised MIR, as dampf compiles): ") + outcomes.size() + " exec tests, " + ran + " run, "
                + right.size() + " right, " + by.get(Verdict.WRONG).size() + " wrong, " + by.get(Verdict.SKIPPED).size() + " skipped.");
        System.out.println("  control, Java's LIR in the same exchange: " + ran + " of " + (ran + broken.size()) + " right");
        print("skipped, not run", "-", by.get(Verdict.SKIPPED));
        Map<String, String> failed = new LinkedHashMap<>();
        Map<String, String> wrong = new LinkedHashMap<>(by.get(Verdict.WRONG));
        if (list != null) {
            TreeSet<String> known = new TreeSet<>();
            for (String line : Files.readAllLines(list)) {
                if (!line.isBlank() && !line.startsWith("#")) {
                    known.add(line.strip());
                }
            }
            System.out.println("  known right (must stay right): " + known.stream().filter(right::containsKey).count() + " of " + known.size());
            Map<String, String> candidates = new LinkedHashMap<>();
            right.keySet().stream().filter(n -> !known.contains(n)).forEach(n -> candidates.put(n, ""));
            print("newly right (candidates for " + list.getFileName() + ")", "+", candidates);
            for (String name : known) {
                Outcome o = outcomes.get(name);
                if (o == null) {
                    failed.put(name, "no such exec test");
                } else if (o.verdict() == Verdict.WRONG || o.verdict() == Verdict.SKIPPED) {
                    failed.put(name, (o.verdict() == Verdict.SKIPPED ? "skipped: " : "") + o.why());
                    wrong.remove(name);
                }
            }
        }
        print("dampfr's code is WRONG", "-", wrong);
        print("REGRESSED, dampfr's code was right before", "*", failed);
        print("CONTROL FAILED: the harness is broken, not dampfr's code", "!", broken);
        return failed.isEmpty() && broken.isEmpty();
    }

    private static void print(String title, String mark, Map<String, String> tests) {
        if (!tests.isEmpty()) {
            System.out.println("  " + title + " (" + tests.size() + "):");
            tests.forEach((name, why) -> System.out.println(("    " + mark + " " + name + "  " + why).stripTrailing()));
        }
    }

    private static String firstLine(Throwable e) {
        String message = e.getMessage() == null ? e.toString() : e.getMessage();
        return message.lines().findFirst().orElse(e.toString());
    }
}
