/* Java-side driver for the dampfrExamplesDiff harness: every example (examples/) built by dampf and by
 * `dampfr build` from the same argument file, the one `superdevkit build snes` writes, and the
 * two results compared.
 *
 * usage: ExampleDiff <out folder> <dampfr> <dampf's header folder> <list of the identical ones> <jobs>
 *
 * - The ROMs are the same: then so must be the files beside them, the timing report, the assembly, the
 *   labels (in any order: dampf's is that of a hash table) and the debug file (but for the time of the
 *   assembly).
 * - The ROMs differ: whether only the code of functions does, and the example's check.txt is played
 *   with both in dampf's emulator. The checksum of the game's state after every tick and what the
 *   sound driver got must be the same: a difference is wrong code and fails, listed or not.
 * - dampfr refuses the program, because a part of dampf is not ported (exit 3).
 *
 * Both compilers run as a process of their own, and the seconds each took are printed; they mean
 * something with one job only (-PexampleJobs=1).
 *
 * Exit 1 if an example of the list is not identical, one is computed wrongly, differs in more than
 * the functions' code, or is not compiled for any other reason than a part that is not ported.
 */

package superdevkit.project;

import dampf.Compiler;
import dampf.emu.ExampleCheck;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.PrintStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.List;
import java.util.Locale;
import java.util.concurrent.Executors;
import java.util.concurrent.Future;
import java.util.stream.Stream;

public final class ExampleDiff {
    private static final int NOT_PORTED = 3;
    private static final int HEADER = 0x7FC0;
    /** The endings of the files beside the ROM. */
    private static final String[] BESIDE = {".s", ".lbl", ".dbg", ".timing.txt"};

    private enum Kind { SAME, CODE, NOT_PORTED, WRONG }

    /** What came out for an example; {@code detail}: what to know beside the kind. */
    private record Outcome(String name, Kind kind, String detail, double dampfSeconds, double dampfrSeconds) {}

    private record Built(int exit, String output, double seconds) {}

    private final Path out;
    private final String dampfr;
    private final String headers;
    /** The JVM's options for dampf. */
    private final List<String> options;

    private ExampleDiff(Path out, String dampfr, String headers, boolean severalAtOnce) {
        this.out = out;
        this.dampfr = dampfr;
        this.headers = headers;
        // one JVM uses several processors for its compilers and its garbage collector: of many at once each
        // gets only the simple ones. One at a time is for the times, so there dampf runs as a user runs it.
        options = severalAtOnce ? List.of("-XX:TieredStopAtLevel=1", "-XX:+UseSerialGC") : List.of();
    }

    public static void main(String[] args) throws Exception {
        int jobs = Integer.parseInt(args[4]);
        ExampleDiff diff = new ExampleDiff(Path.of(args[0]).toAbsolutePath(), args[1], args[2], jobs > 1);
        List<String> known = Files.readAllLines(Path.of(args[3])).stream().map(String::strip)
                .filter(l -> !l.isEmpty() && !l.startsWith("#")).toList();
        List<Path> examples;
        try (Stream<Path> s = Files.list(Path.of("examples"))) {
            examples = s.filter(d -> Files.isRegularFile(d.resolve(Project.FILE))).sorted().toList();
        }
        List<Outcome> outcomes = new ArrayList<>();
        try (var pool = Executors.newFixedThreadPool(jobs)) {
            List<Future<Outcome>> running = examples.stream().map(e -> pool.submit(() -> diff.example(e))).toList();
            for (Future<Outcome> r : running) {
                outcomes.add(r.get());
            }
        }
        System.exit(report(outcomes, known) ? 0 : 1);
    }

    private static boolean report(List<Outcome> outcomes, List<String> known) {
        List<String> same = outcomes.stream().filter(o -> o.kind() == Kind.SAME).map(Outcome::name).toList();
        System.out.printf("%ndampfrExamplesDiff: %d examples, %d with the same ROM byte for byte.%n", outcomes.size(), same.size());
        System.out.printf(Locale.ROOT, "  %-24s %8s %8s%n", "", "dampf", "dampfr");
        for (Outcome o : outcomes) {
            System.out.printf(Locale.ROOT, "  %-24s %7.1fs %7.1fs  %s%n", o.name(), o.dampfSeconds(), o.dampfrSeconds(), switch (o.kind()) {
                case SAME -> "identical" + (known.contains(o.name()) ? "" : " (add it to examples-known-passing.txt)");
                case CODE -> "only the code of functions differs; " + o.detail();
                case NOT_PORTED -> "not compiled: " + o.detail();
                case WRONG -> "WRONG: " + o.detail();
            });
        }
        List<String> lost = known.stream().filter(k -> !same.contains(k)).toList();
        if (!lost.isEmpty()) {
            System.out.println("  REGRESSED, the ROM was identical before: " + String.join(", ", lost));
        }
        return lost.isEmpty() && outcomes.stream().noneMatch(o -> o.kind() == Kind.WRONG);
    }

    private Outcome example(Path example) throws Exception {
        Project p = Project.read(example.toAbsolutePath().normalize());
        String name = p.name();
        PrintStream log = new PrintStream(new ByteArrayOutputStream());
        if (Build.run(Build.assets(p), false, false, false, log, log) != 0) {
            throw new IllegalStateException("the assets of " + name + " were not converted");
        }
        // (folders of the same depth: the debug information has the way to the sources in it)
        Path dampfDir = Files.createDirectories(out.resolve(name).resolve("dampf"));
        Path dampfrDir = Files.createDirectories(out.resolve(name).resolve("dampfr"));
        String arguments = "@" + arguments(p, out.resolve(name).resolve(name + ".args"));
        String rom = name + ".sfc";
        List<String> dampf = new ArrayList<>(List.of(Path.of(System.getProperty("java.home"), "bin", "java").toString()));
        dampf.addAll(options);
        dampf.addAll(List.of("-Ddampf.include=" + headers, "-cp", System.getProperty("java.class.path"), "dampf.Main", "build",
                arguments, "-o", dampfDir.resolve(rom).toString()));
        Built d = run(dampfDir, dampf.toArray(String[]::new));
        if (d.exit() != 0) {
            throw new IllegalStateException("dampf does not compile " + name + ": " + d.output());
        }
        Built r = run(dampfrDir, dampfr, "build", arguments, "--headers-dir", headers, "-o", dampfrDir.resolve(rom).toString());
        Kind kind;
        String detail;
        if (r.exit() != 0) {
            kind = r.exit() == NOT_PORTED ? Kind.NOT_PORTED : Kind.WRONG;
            detail = (kind == Kind.WRONG ? "exit " + r.exit() + ": " : "") + r.output().lines().reduce((a, b) -> b).orElse("");
        } else {
            byte[] dampfRom = Files.readAllBytes(dampfDir.resolve(rom));
            byte[] dampfrRom = Files.readAllBytes(dampfrDir.resolve(rom));
            boolean same = Arrays.equals(dampfRom, dampfrRom);
            String fault = same ? otherFiles(dampfDir, dampfrDir) : besidesCode(dampfDir, dampfrDir, dampfRom, dampfrRom);
            String played = same || fault != null ? null : play(example.resolve("check.txt"), dampfRom, dampfrRom);
            kind = fault != null || played != null && played.startsWith("tick") ? Kind.WRONG : same ? Kind.SAME : Kind.CODE;
            detail = fault != null ? fault : played;
        }
        return new Outcome(name, kind, detail, d.seconds(), r.seconds());
    }

    /** The argument file of the example's SNES build, as {@code superdevkit build snes} writes it. */
    private static Path arguments(Project p, Path file) throws Exception {
        Compiler.Options o = Build.dampfOptions(p, Kit.of(p), file);
        List<String> lines = new ArrayList<>();
        o.includeDirs().forEach(i -> lines.add("-I " + i.toAbsolutePath().normalize()));
        o.defines().forEach(d -> lines.add("-D " + d));
        lines.add("--entry " + o.entry());
        if (o.sram() > 0) {
            lines.add("--sram " + o.sram());
        }
        o.sources().forEach(f -> lines.add((o.library().contains(f) ? "--lib " : "") + f.toAbsolutePath().normalize()));
        return Files.write(file, lines);
    }

    private static Built run(Path folder, String... command) throws IOException, InterruptedException {
        Path output = folder.resolve("output.txt");
        long start = System.nanoTime();
        int exit = new ProcessBuilder(command).redirectErrorStream(true).redirectOutput(output.toFile()).start().waitFor();
        return new Built(exit, Files.readString(output).strip(), (System.nanoTime() - start) / 1e9);
    }

    // ---------------------------------------------------------------- the files

    /** With the same ROM: the first of the files beside it that differs, or null. */
    private static String otherFiles(Path dampf, Path dampfr) throws IOException {
        List<String> names = names(dampf, BESIDE);
        if (!names.equals(names(dampfr, BESIDE))) {
            return "the ROM is the same, the files beside it are " + names(dampfr, BESIDE) + ", not " + names;
        }
        for (String name : names) {
            List<String> d = comparable(dampf.resolve(name));
            List<String> r = comparable(dampfr.resolve(name));
            int line = firstDifference(d, r);
            if (line >= 0) {
                return "the ROM is the same, " + name + " is not: dampf '" + at(d, line) + "', dampfr '" + at(r, line) + "'";
            }
        }
        return null;
    }

    private static List<String> names(Path folder, String... endings) throws IOException {
        try (Stream<Path> s = Files.list(folder)) {
            return s.map(f -> f.getFileName().toString()).filter(n -> Stream.of(endings).anyMatch(n::endsWith)).sorted().toList();
        }
    }

    private static List<String> comparable(Path file) throws IOException {
        List<String> lines = new ArrayList<>(Files.readAllLines(file));
        if (file.toString().endsWith(".lbl")) {
            Collections.sort(lines);
        } else if (file.toString().endsWith(".dbg")) {
            lines.replaceAll(l -> l.startsWith("file") ? l.replaceFirst(",mtime=0x[0-9A-F]+", "") : l);
        }
        return lines;
    }

    /** The first difference in the header or in the assembly without the functions' code, or null. */
    private static String besidesCode(Path dampf, Path dampfr, byte[] dampfRom, byte[] dampfrRom) throws IOException {
        // up to the checksum, which depends on the code
        if (!Arrays.equals(dampfRom, HEADER, HEADER + 0x1C, dampfrRom, HEADER, HEADER + 0x1C)) {
            return "the header differs";
        }
        List<String> d = withoutCode(dampf);
        List<String> r = withoutCode(dampfr);
        int line = firstDifference(d, r);
        return line < 0 ? null : "besides code: dampf '" + at(d, line) + "', dampfr '" + at(r, line) + "'";
    }

    /** The modules' lines without comments, debug information and what is between .proc and .endproc. */
    private static List<String> withoutCode(Path folder) throws IOException {
        List<String> out = new ArrayList<>();
        for (String module : names(folder, ".s")) {
            boolean code = false;
            for (String raw : Files.readAllLines(folder.resolve(module))) {
                String line = raw.replaceFirst("^((?:[^\";]|\"[^\"]*\")*);.*", "$1").strip().replaceAll("\\s+", " ");
                code &= !line.equals(".endproc");
                if (!code && !line.isEmpty() && !line.startsWith(".dbg ")) {
                    out.add(line);
                }
                code |= line.startsWith(".proc ");
            }
        }
        return out;
    }

    private static int firstDifference(List<String> a, List<String> b) {
        int n = Math.max(a.size(), b.size());
        for (int i = 0; i < n; i++) {
            if (!at(a, i).equals(at(b, i))) {
                return i;
            }
        }
        return -1;
    }

    private static String at(List<String> lines, int i) {
        return i < lines.size() ? lines.get(i) : "(the end)";
    }

    // ---------------------------------------------------------------- the check

    /** Plays the check with both ROMs; the text starts with "tick" where they compute something else. */
    private static String play(Path check, byte[] dampfRom, byte[] dampfrRom) throws IOException {
        ExampleCheck.Input input = ExampleCheck.parse(check);
        ExampleCheck.Result d = ExampleCheck.run(dampfRom, input, 40 * input.ticks() + 2000);
        ExampleCheck.Result r;
        try {
            r = ExampleCheck.run(dampfrRom, input, 40 * input.ticks() + 2000);
        } catch (RuntimeException e) {
            return "tick 0 or later: dampfr's ROM stops the emulator: " + e;
        }
        int tick = firstDifference(d.lines(), r.lines());
        if (tick >= 0) {
            return "tick " + tick + " of " + input.ticks() + " differs: dampf " + at(d.lines(), tick) + ", dampfr " + at(r.lines(), tick);
        }
        int sound = firstDifference(d.sound(), r.sound());
        if (sound >= 0) {
            return "tick ?: the sound differs: dampf '" + at(d.sound(), sound) + "', dampfr '" + at(r.sound(), sound) + "'";
        }
        return String.format(Locale.ROOT, "%d ticks play the same; frames per tick: dampf %.3f, dampfr %.3f",
                d.hashes().size(), d.framesPerTick(), r.framesPerTick());
    }
}
