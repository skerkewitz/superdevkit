package dampf.exec;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Comparator;
import java.util.stream.Stream;

/**
 * One share of {@code dev/random_soak.sh}: the random programs of one generator with the seeds
 * FIRST to FIRST + COUNT - 1, checked as {@link RandomProgramTest} checks them, one after another
 * in this process (the script starts several of them at once). Prints a line per failure (its
 * seed and the message, which names the command that runs it again) and a count at the end;
 * exits with 1 if one failed. The known access outside an object ({@link HoistedLoad}) gets a
 * line of its own and is counted apart, if everything else about the program is right.
 *
 * <pre>
 *   java -cp ... dampf.exec.RandomSoak loop|counting|copy|random FIRST COUNT WORKDIR
 *   java -cp ... dampf.exec.RandomSoak first loop|counting|copy|random      the first seed when none is given
 * </pre>
 */
public final class RandomSoak {
    private RandomSoak() {
    }

    public static void main(String[] args) throws IOException {
        if (args.length == 2 && args[0].equals("first")) {
            System.out.println(RandomProgramTest.firstSeed(factory(args[1])));
            return;
        }
        if (args.length != 4 || factory(args[0]) == null) {
            System.err.println("usage: RandomSoak loop|counting|copy|random FIRST COUNT WORKDIR");
            System.exit(2);
        }
        String factory = factory(args[0]);
        long first = Long.parseLong(args[1]);
        long count = Long.parseLong(args[2]);
        Path work = Files.createDirectories(Path.of(args[3]));
        RandomReference reference = RandomProgramTest.reference(factory, first, count, work);
        int failed = 0;
        int known = 0;
        for (long seed = first; seed < first + count; seed++) {
            try {
                // set before the checks end: a program that also fails another one is a failure
                String[] hoisted = new String[1];
                RandomProgramTest.check(seed, factory, reference, (e, explain) -> {
                    String pass = explain.get();
                    if (pass == null) {
                        throw e;
                    }
                    hoisted[0] = pass + ": " + e.getMessage();
                });
                if (hoisted[0] != null) {
                    known++;
                    System.out.println(args[0] + " seed " + seed + " KNOWN: a load hoisted out of a loop that does not run, its value unused; "
                            + hoisted[0]);
                }
            } catch (Throwable t) {
                failed++;
                System.out.println(args[0] + " seed " + seed + " FAILED: " + t.getMessage());
                System.out.flush();
            }
            delete(work.resolve("seed" + seed));
        }
        System.out.println(args[0] + " " + first + ".." + (first + count - 1) + ": " + count + " programs, " + known + " known, " + failed + " failed");
        System.exit(failed == 0 ? 0 : 1);
    }

    /** The test of a generator by its name here, or null. */
    private static String factory(String generator) {
        return switch (generator) {
            case "loop" -> RandomProgramTest.LOOP;
            case "counting" -> RandomProgramTest.COUNTING;
            case "copy" -> RandomProgramTest.COPY;
            case "random" -> RandomProgramTest.RANDOM;
            default -> null;
        };
    }

    private static void delete(Path dir) throws IOException {
        if (!Files.exists(dir)) {
            return;
        }
        try (Stream<Path> all = Files.walk(dir)) {
            for (Path p : all.sorted(Comparator.reverseOrder()).toList()) {
                Files.delete(p);
            }
        }
    }
}
