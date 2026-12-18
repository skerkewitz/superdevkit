import java.lang.reflect.Constructor;
import java.lang.reflect.Method;
import java.nio.charset.StandardCharsets;

/**
 * Prints the fixture that holds dampfr's generators of random programs to dampf's (ADR-6HH0NE0Y): for each of the
 * four generators and the seeds 1 to 50, the FNV-1a (64 bits) of the program's text as RandomProgramTest makes it.
 * Run once while dampf exists, from the repository's top folder, after ./gradlew :dampf:testClasses:
 *
 *   java -cp compiler/dampf/build/classes/java/test:compiler/dampf/build/classes/java/main \
 *       compiler/dampfr/codegen/java-side/RandomHashes.java > compiler/dampfr/codegen/tests/random-programs.txt
 *
 * The generators are package-private in dampf.exec; reflection reaches them from here.
 */
public class RandomHashes {
    public static void main(String[] args) throws Exception {
        StringBuilder out = new StringBuilder("""
                # The programs of dampf's generators of random programs (RandomProgramTest), as dampfr's must make them
                # (ADR-6HH0NE0Y): generator, seed, and the FNV-1a (64 bits) of the program's UTF-8 text with LF line ends.
                # Written once from dampf by codegen/java-side/RandomHashes.java; never edit it by hand.
                """);
        for (String generator : new String[] {"RandomProgram", "RandomLoopProgram", "RandomCountingProgram", "RandomCopyProgram"}) {
            Class<?> c = Class.forName("dampf.exec." + generator);
            Constructor<?> make = c.getDeclaredConstructor(long.class);
            make.setAccessible(true);
            boolean sized = generator.equals("RandomProgram");
            Method generate = sized ? c.getDeclaredMethod("generate", int.class, int.class) : c.getDeclaredMethod("generate");
            generate.setAccessible(true);
            for (long seed = 1; seed <= 50; seed++) {
                Object g = make.newInstance(seed);
                String text = (String) (sized ? generate.invoke(g, 10, 30) : generate.invoke(g));
                out.append(generator).append(' ').append(seed).append(' ').append(String.format("%016x", fnv(text))).append('\n');
            }
        }
        System.out.print(out);
    }

    static long fnv(String text) {
        long h = 0xCBF29CE484222325L;
        for (byte b : text.getBytes(StandardCharsets.UTF_8)) {
            h = (h ^ (b & 0xFF)) * 0x100000001B3L;
        }
        return h;
    }
}
