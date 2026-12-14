package dampf.exec;

import dampf.Compiler;

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;

/**
 * The Java side of {@code dev/dampfr_speed.sh}: {@code gen dir n} writes the first n programs of each random
 * generator into dir, {@code compile dir n out} compiles them one after another in this one (so warm) process
 * and prints the seconds of each generator.
 */
public final class SpeedBench {
    private static final String[] GENERATORS = {"random", "loop", "counting", "copy"};

    private SpeedBench() {
    }

    private static String program(String generator, long seed) {
        return switch (generator) {
            case "loop" -> new RandomLoopProgram(20_000_000L + seed).generate();
            case "counting" -> new RandomCountingProgram(seed).generate();
            case "copy" -> new RandomCopyProgram(seed).generate();
            default -> new RandomProgram(seed).generate(10, 30);
        };
    }

    public static void main(String[] args) throws Exception {
        Path dir = Path.of(args[1]);
        int n = Integer.parseInt(args[2]);
        if (args[0].equals("gen")) {
            for (String g : GENERATORS) {
                for (int s = 1; s <= n; s++) {
                    Files.writeString(dir.resolve(g + s + ".c"), program(g, s));
                }
            }
            return;
        }
        Path out = Files.createDirectories(Path.of(args[3]));
        for (String g : GENERATORS) {
            long start = System.nanoTime();
            for (int s = 1; s <= n; s++) {
                Compiler.compile(new Compiler.Options(List.of(dir.resolve(g + s + ".c")), List.of(), List.of(), "test_main",
                        out.resolve(g + s + ".sfc")).withBackend(Compiler.Backend.MIR));
            }
            System.out.printf("  java  %-9s %7.2f s%n", g, (System.nanoTime() - start) / 1e9);
        }
    }
}
