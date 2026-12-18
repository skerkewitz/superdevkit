package dampf.exec;

import dampf.Compiler;

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;

/**
 * The Java side of {@code dev/dampfr_speed.sh}: {@code compile dir n out} compiles the first n programs of each
 * random generator, which dampfr's tests wrote into dir ({@code write_programs} in codegen/tests/random.rs), one
 * after another in this one (so warm) process and prints the seconds of each generator.
 */
public final class SpeedBench {
    private static final String[] GENERATORS = {"random", "loop", "counting", "copy"};

    private SpeedBench() {
    }

    public static void main(String[] args) throws Exception {
        Path dir = Path.of(args[1]);
        int n = Integer.parseInt(args[2]);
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
