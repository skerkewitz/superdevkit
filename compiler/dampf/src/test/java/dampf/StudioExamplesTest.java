package dampf;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;
import static org.junit.jupiter.api.Assumptions.assumeTrue;

import java.awt.image.BufferedImage;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;
import java.util.concurrent.TimeUnit;
import java.util.stream.Stream;
import javax.imageio.ImageIO;
import org.junit.jupiter.api.DynamicTest;
import org.junit.jupiter.api.TestFactory;

/**
 * The examples made with the studio's assets (examples/studio, docs/studio-catchme-slice.md): each plays
 * its check.txt as {@link ExamplesTest} plays an example, on the SNES, the desktop and the web, with the
 * asset compiler superdevkit-game in the build. Then it is the game of the plain example of the same
 * name: with the same input (its check.txt is the plain one's but for the save RAM, whose layout is
 * the asset files'), the desktop shows the same pictures, pixel for pixel. The plain one is played
 * from a copy in build/studio-examples, so that this class writes nothing ExamplesTest writes.
 * Without superdevkit-game (no Cargo) the tests are skipped, but not in CI.
 */
public class StudioExamplesTest {
    private static final Path STUDIO = Path.of("examples/studio");
    private static final Path COPIES = Path.of("build/studio-examples");

    @TestFactory
    Stream<DynamicTest> everyStudioExamplePlaysAsThePlainOne() throws IOException {
        List<Path> examples;
        try (Stream<Path> s = Files.list(STUDIO)) {
            examples = s.filter(d -> Files.isRegularFile(d.resolve(superdevkit.project.Project.FILE))).sorted().toList();
        }
        assertTrue(!examples.isEmpty(), "no studio examples with a superdevkit.toml");
        boolean desktop = ExamplesTest.desktop();
        boolean web = ExamplesTest.web();
        return examples.stream().map(ex -> DynamicTest.dynamicTest(ex.getFileName().toString(), () -> {
            needGame();
            ExamplesTest.playsTheSameOnBoth(ex, desktop, web);
            if (desktop) {
                showsThePlainOnesPictures(ex);
            }
        }));
    }

    /** superdevkit-game as the build finds it in the repository, or the test skipped where Cargo did not build it. */
    private static void needGame() {
        boolean there;
        try {
            new superdevkit.project.Kit(Path.of("").toAbsolutePath()).game();
            there = true;
        } catch (superdevkit.project.Build.Failure e) {
            there = false;
        }
        assertTrue(there || System.getenv("CI") == null, "CI builds superdevkit-game; none at server/target/release");
        assumeTrue(there, "superdevkit-game is not built (Cargo is not installed)");
    }

    /**
     * The pictures of the studio example's desktop check (build/desktop-check, which {@link
     * ExamplesTest#playsTheSameOnBoth} wrote) against the plain example's, played from a copy.
     */
    private static void showsThePlainOnesPictures(Path ex) throws Exception {
        String name = ex.getFileName().toString();
        Path plain = Path.of("examples", name);
        List<String> mine = withoutSaveRam(ex.resolve("check.txt"));
        assertEquals(withoutSaveRam(plain.resolve("check.txt")), mine,
                name + ": the check.txt of the studio example is the plain one's but for the save RAM (sram)");
        Path copy = COPIES.resolve(name);
        delete(copy);
        try (Stream<Path> s = Files.walk(plain)) {
            for (Path f : s.filter(f -> !plain.relativize(f).toString().replace('\\', '/').matches("build(/.*)?")).toList()) {
                Path to = copy.resolve(plain.relativize(f).toString());
                if (Files.isDirectory(f)) {
                    Files.createDirectories(to);
                } else {
                    Files.copy(f, to);
                }
            }
        }
        Path toml = copy.resolve(superdevkit.project.Project.FILE);
        String kit = "kit = \"" + Path.of("").toAbsolutePath().toString().replace("\\", "/") + "\"";
        Files.writeString(toml, Files.readString(toml).replaceFirst("(?m)^kit = \"\\.\\./\\.\\.\"", kit));
        ExamplesTest.buildTarget(copy, "linux");
        Path out = Files.createDirectories(copy.resolve("build/desktop-check"));
        Process p = new ProcessBuilder(copy.resolve("build/linux/" + name).toString(), "--check", copy.resolve("check.txt").toString(),
                "--out", out.toString()).redirectErrorStream(true).start();
        String log = new String(p.getInputStream().readAllBytes(), StandardCharsets.UTF_8);
        if (!p.waitFor(300, TimeUnit.SECONDS)) {
            p.destroyForcibly();
        }
        assertEquals(0, p.exitValue(), log);
        List<String> shots = shots(out);
        assertEquals(shots, shots(ex.resolve("build/desktop-check")), name + ": the pictures of the checks");
        assertTrue(!shots.isEmpty(), name + ": its check takes no picture (shot)");
        for (String shot : shots) {
            BufferedImage a = ImageIO.read(out.resolve(shot).toFile());
            BufferedImage b = ImageIO.read(ex.resolve("build/desktop-check").resolve(shot).toFile());
            assertEquals(a.getWidth() + "x" + a.getHeight(), b.getWidth() + "x" + b.getHeight(), name + " " + shot);
            int differ = 0;
            for (int y = 0; y < a.getHeight(); y++) {
                for (int x = 0; x < a.getWidth(); x++) {
                    if (a.getRGB(x, y) != b.getRGB(x, y)) {
                        differ++;
                    }
                }
            }
            assertEquals(0, differ, name + " " + shot + ": pixels that differ from the plain example's");
        }
        delete(copy);
    }

    private static List<String> withoutSaveRam(Path check) throws IOException {
        List<String> lines = new ArrayList<>();
        for (String l : Files.readAllLines(check)) {
            if (!l.isBlank() && !l.startsWith("#") && !l.startsWith("sram ")) {
                lines.add(l);
            }
        }
        return lines;
    }

    private static List<String> shots(Path folder) throws IOException {
        try (Stream<Path> s = Files.list(folder)) {
            return s.map(f -> f.getFileName().toString()).filter(n -> n.startsWith("example_shot_") && n.endsWith(".png")).sorted().toList();
        }
    }

    private static void delete(Path folder) throws IOException {
        if (!Files.exists(folder)) {
            return;
        }
        try (Stream<Path> s = Files.walk(folder)) {
            for (Path f : s.sorted(Comparator.reverseOrder()).toList()) {
                Files.delete(f);
            }
        }
    }
}
