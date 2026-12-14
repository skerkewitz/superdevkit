package dampf.exec;

import static org.junit.jupiter.api.Assertions.assertTimeoutPreemptively;

import dampf.Compiler;
import dampf.frontend.CompileError;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.function.LongFunction;

/**
 * The first half of the check of the random programs with the seeds first to first + count - 1:
 * dampf's naive ROM, whose program names the globals, and the PC's values of these. Both are made
 * for {@link #BATCH} programs at once when the first of them is asked for, since clang takes a
 * fraction of the time for one file with all of them ({@link PcReference#runAll}). The batch only
 * saves time: if anything goes wrong in it, or a program is not in it, the program is built alone,
 * and that says what is wrong with it.
 */
final class RandomReference {
    /** Programs in one build. More save little, and after a failure all of them run alone. */
    static final int BATCH = 25;

    /** A program's naive build, the globals to compare, and the PC's values, which fit the globals' types. */
    record Reference(Compiler.Result naive, List<Observed> globals, Map<String, Long> pc) {}

    private final LongFunction<String> program;
    private final long first;
    private final long count;
    private final Path tmp;
    private long batch = -1;
    private final Map<Long, Reference> ready = new HashMap<>();

    /** Each seed has its files in the folder seed(N) of tmp; program: the text of a seed's program, its entry function is test_main. */
    RandomReference(LongFunction<String> program, long first, long count, Path tmp) {
        this.program = program;
        this.first = first;
        this.count = count;
        this.tmp = tmp;
    }

    String program(long seed) {
        return program.apply(seed);
    }

    /** The seed's folder, made if it is not there. */
    Path folder(long seed) throws IOException {
        return Files.createDirectories(tmp.resolve("seed" + seed));
    }

    /** Writes the seed's program into its folder. */
    Path source(long seed) throws IOException {
        Path src = folder(seed).resolve("random" + seed + ".c");
        Files.writeString(src, program(seed));
        return src;
    }

    /** Builds the batch the seed is in, unless that was done. Never fails: {@link #get} does. */
    void prepare(long seed) {
        long wanted = (seed - first) / BATCH;
        if (wanted == batch) {
            return;
        }
        batch = wanted;
        ready.clear();
        long from = first + wanted * BATCH;
        long to = Math.min(from + BATCH, first + count);
        if (to - from < 2) {
            return;
        }
        try {
            // a program may hang dampf, too; clang and the programs have limits of their own
            ready.putAll(assertTimeoutPreemptively(Duration.ofMinutes(5), () -> build(from, to)));
        } catch (Throwable t) {
            System.out.println("seeds " + from + " to " + (to - 1) + ": not in one build for the PC, each alone; "
                    + String.valueOf(t.getMessage()).lines().limit(2).map(RandomReference::end).toList());
        }
    }

    /** The end of a long line: a message begins with the whole command. */
    private static String end(String line) {
        return line.length() <= 120 ? line : "..." + line.substring(line.length() - 120);
    }

    private Map<Long, Reference> build(long from, long to) throws IOException {
        Map<Long, Compiler.Result> naive = new LinkedHashMap<>();
        List<PcReference.Generated> programs = new ArrayList<>();
        for (long seed = from; seed < to; seed++) {
            try {
                Compiler.Result r = naive(seed);
                programs.add(new PcReference.Generated(program(seed), "test_main", Observed.of(r.program())));
                naive.put(seed, r);
            } catch (CompileError | RuntimeException e) {
                // left out of the batch: its own check meets the error again and reports it
            }
        }
        List<Map<String, Long>> raw = PcReference.runAll(programs, Files.createDirectories(tmp.resolve("batch")));
        Map<Long, Reference> out = new HashMap<>();
        int i = 0;
        for (Map.Entry<Long, Compiler.Result> e : naive.entrySet()) {
            List<Observed> globals = programs.get(i).globals();
            out.put(e.getKey(), new Reference(e.getValue(), globals, PcReference.wrap(raw.get(i), globals)));
            i++;
        }
        return out;
    }

    private Compiler.Result naive(long seed) throws CompileError, IOException {
        return Compiler.compile(new Compiler.Options(List.of(source(seed)), List.of(), List.of(), "test_main",
                folder(seed).resolve("random.sfc")));
    }

    /** True if the last batch has this seed. */
    boolean inBatch(long seed) {
        return ready.containsKey(seed);
    }

    /** The seed's reference, from the last batch or built alone. */
    Reference get(long seed) throws CompileError, IOException, InterruptedException {
        Reference done = ready.remove(seed);
        if (done != null) {
            return done;
        }
        Compiler.Result r = naive(seed);
        List<Observed> globals = Observed.of(r.program());
        return new Reference(r, globals, PcReference.wrap(PcReference.run(source(seed), "test_main", globals, folder(seed)), globals));
    }
}
