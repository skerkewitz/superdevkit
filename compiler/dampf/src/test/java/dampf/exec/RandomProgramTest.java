package dampf.exec;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTimeoutPreemptively;

import dampf.Compiler;
import java.nio.file.Path;
import java.time.LocalDate;
import java.util.List;
import java.util.Map;
import java.util.stream.LongStream;
import java.util.stream.Stream;
import org.junit.jupiter.api.DynamicTest;
import org.junit.jupiter.api.TestFactory;
import org.junit.jupiter.api.io.TempDir;

/**
 * Random programs (test layer 3): each one runs on the PC (clang) and on the SNES (dampf, in
 * dampf's emulator), and all globals must match. A failure names its seed and the command that
 * runs that program again, and prints the program.
 *
 * <p>Four generators: {@link RandomProgram} (version 1: scalars, expressions, short loops) and
 * {@link RandomCountingProgram} (version 3: 24 counting loops a program, any start, step and test)
 * with the fixed seeds 1 to 50, the same programs in every build; {@link RandomCopyProgram}
 * (version 4: struct copies) with the fixed seeds 1 to 20; and {@link RandomLoopProgram}
 * (version 2: arrays, counted loops, helpers, pointers, the optimizer's loop passes) with 50 seeds
 * a day, from {@code LocalDate.now().toEpochDay() * 1000}, so every day tries new programs.
 * In the counting programs a load that {@link HoistedLoad} recognises is reported, not a failure.
 * {@code -Prandom=N} runs N programs of each, {@code -PrandomSeed=S} starts all at seed S;
 * {@code dev/random_soak.sh} runs thousands before a release, with dampfr's port of this test
 * ({@code compiler/dampfr/codegen/tests/random.rs}).
 */
class RandomProgramTest {
    @TempDir
    Path tmp;

    private static int count(int inEveryBuild) {
        return Integer.getInteger("dampf.random.count", inEveryBuild);
    }

    static final String RANDOM = "randomProgramsMatchGcc";
    static final String LOOP = "loopProgramsMatchGcc";
    static final String COUNTING = "countingProgramsMatchGcc";
    static final String COPY = "copyProgramsMatchGcc";

    @TestFactory
    Stream<DynamicTest> randomProgramsMatchGcc() {
        long first = Long.getLong("dampf.random.seed", firstSeed(RANDOM));
        RandomReference programs = reference(RANDOM, first, count(50), tmp);
        return LongStream.range(first, first + count(50)).mapToObj(seed -> DynamicTest.dynamicTest("seed " + seed,
                () -> check(seed, RANDOM, programs)));
    }

    @TestFactory
    Stream<DynamicTest> countingProgramsMatchGcc() {
        long first = Long.getLong("dampf.random.seed", firstSeed(COUNTING));
        RandomReference programs = reference(COUNTING, first, count(50), tmp);
        return LongStream.range(first, first + count(50)).mapToObj(seed -> DynamicTest.dynamicTest("seed " + seed,
                () -> check(seed, COUNTING, programs, (e, known) -> {
                    String pass = known.get();
                    if (pass == null) {
                        throw e;
                    }
                    System.out.println("seed " + seed + ": known, " + pass + ": " + e.getMessage());
                })));
    }

    @TestFactory
    Stream<DynamicTest> loopProgramsMatchGcc() {
        long first = Long.getLong("dampf.random.seed", firstSeed(LOOP));
        RandomReference programs = reference(LOOP, first, count(50), tmp);
        return LongStream.range(first, first + count(50)).mapToObj(seed -> DynamicTest.dynamicTest("seed " + seed,
                () -> check(seed, LOOP, programs)));
    }

    @TestFactory
    Stream<DynamicTest> copyProgramsMatchGcc() {
        long first = Long.getLong("dampf.random.seed", firstSeed(COPY));
        RandomReference programs = reference(COPY, first, count(20), tmp);
        return LongStream.range(first, first + count(20)).mapToObj(seed -> DynamicTest.dynamicTest("seed " + seed,
                () -> check(seed, COPY, programs)));
    }

    /** The programs of a generator with these seeds, for {@link #check}; each has a folder of its own under tmp. */
    static RandomReference reference(String factory, long first, long count, Path tmp) {
        return new RandomReference(seed -> program(seed, factory), first, count, tmp);
    }

    static String program(long seed, String factory) {
        return switch (factory) {
            case LOOP -> new RandomLoopProgram(seed).generate();
            case COUNTING -> new RandomCountingProgram(seed).generate();
            case COPY -> new RandomCopyProgram(seed).generate();
            default -> new RandomProgram(seed).generate(10, 30);
        };
    }

    /** The first seed of a generator when none is given: today's for the loop programs, else 1. */
    static long firstSeed(String factory) {
        return factory.equals(LOOP) ? LocalDate.now().toEpochDay() * 1000 : 1;
    }

    /**
     * Runs the program of a generator ({@link #RANDOM}, {@link #LOOP}, {@link #COUNTING} or
     * {@link #COPY}) with this seed on the PC ({@code reference}, for this generator) and on the
     * SNES; throws (an AssertionError) if they differ.
     */
    static void check(long seed, String factory, RandomReference reference) {
        check(seed, factory, reference, (e, known) -> {
            throw e;
        });
    }

    /** What to do with an access outside its object in the optimized MIR; known: what {@link HoistedLoad} says, or null. */
    @FunctionalInterface
    interface OutsideAccess {
        void found(IllegalStateException e, java.util.function.Supplier<String> known);
    }

    /** As {@link #check(long, String, RandomReference)}; if {@code outside} returns, the other checks go on. */
    static void check(long seed, String factory, RandomReference reference, OutsideAccess outside) {
        String program = reference.program(seed);
        String again = "seed " + seed + " (again: ./gradlew :dampf:test --tests 'dampf.exec.RandomProgramTest." + factory
                + "' -PrandomSeed=" + seed + " -Prandom=1)";
        reference.prepare(seed);
        assertTimeoutPreemptively(java.time.Duration.ofMinutes(2), () -> {
            // a random program is short by construction (RandomLoopProgram counts the rounds of its
            // loops), but its bodies may call helpers and divide 32-bit values: the naive code of
            // one in a few hundred needs more than the usual 600 frames (seed 16842). A program that
            // hangs still fails, after 2,000 frames (6,000 with a pass limit).
            EmulatorRunner runner = new EmulatorRunner((dampf.util.PassLimit.configured() >= 0 ? 6_000L : 2_000L) * 357_366);
            RandomReference.Reference ref = reference.get(seed);
            Compiler.Result r = ref.naive();
            List<Observed> globals = ref.globals();
            Map<String, Long> pc = ref.pc();
            assertEquals(pc, MirRunner.run(r.program(), "test_main", globals), () -> again + " differs (PC vs MIR); the program:\n" + program);
            Map<String, Long> optimized = pc;
            try {
                optimized = MirRunner.run(r.program(), "test_main", globals, true);
            } catch (IllegalStateException e) {
                outside.found(e, () -> HoistedLoad.explain(e, r.program(), "test_main", globals, pc));
            }
            assertEquals(pc, optimized, () -> again + " differs (PC vs optimized MIR); the program:\n" + program);
            Map<String, Long> snes = runner.run(r.rom(), globals).values();
            assertEquals(pc, snes, () -> again + " differs (PC vs SNES); the program:\n" + program);
            Compiler.Result m = Compiler.compile(new Compiler.Options(List.of(reference.source(seed)), List.of(), List.of(), "test_main",
                    reference.folder(seed).resolve("random_mir.sfc")).withBackend(Compiler.Backend.MIR));
            assertEquals(pc, runner.run(m.rom(), globals).values(), () -> again + " differs (PC vs SNES from MIR); the program:\n" + program);
            Timing.check(m, runner, again);
        }, () -> again + " took too long: hangs? The program:\n" + program);
    }
}
