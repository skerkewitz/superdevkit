package superdevkit.project;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;
import static org.junit.jupiter.api.Assumptions.assumeTrue;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.PrintStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.stream.Stream;
import org.junit.jupiter.api.DynamicTest;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.TestFactory;
import org.junit.jupiter.api.io.TempDir;

/**
 * compiler = "dampfr" (ADR-6HB5FPXW): {@code superdevkit build snes} with dampfr writes what it
 * writes with dampf, for every example: the ROM, the debug file (but for the time the assembly beside
 * the ROM was written), the labels (in any order: dampf's are in that of a hash table), the assembly, the timing report and the argument file. And it says
 * what dampf says, warnings and errors. Without dampfr (no Cargo) the tests are skipped, but not in
 * CI.
 */
class DampfrBuildTest {
    private static final Path COPIES = Path.of("build/dampfr-build");

    @TempDir
    Path tmp;

    /** dampfr as a build finds it, or the test skipped where it is not built. */
    private static void needDampfr() {
        Kit repository = new Kit(Path.of("").toAbsolutePath());
        boolean there;
        try {
            repository.dampfr();
            there = true;
        } catch (Build.Failure e) {
            there = false;
        }
        assertTrue(there || System.getenv("CI") == null, "CI builds dampfr; no dampfr at compiler/dampfr/target/release");
        assumeTrue(there, "dampfr is not built (Cargo is not installed)");
    }

    private static String run(String... args) {
        ByteArrayOutputStream out = new ByteArrayOutputStream(), err = new ByteArrayOutputStream();
        int status = superdevkit.MainAccess.run(args, new PrintStream(out, true, StandardCharsets.UTF_8),
                new PrintStream(err, true, StandardCharsets.UTF_8));
        return status + "\n" + out.toString(StandardCharsets.UTF_8) + err.toString(StandardCharsets.UTF_8);
    }

    @TestFactory
    Stream<DynamicTest> everyExampleBuildsTheSameWithBoth() throws IOException {
        needDampfr();
        List<Path> examples;
        try (Stream<Path> s = Files.list(Path.of("examples"))) {
            examples = s.filter(d -> Files.isRegularFile(d.resolve(Project.FILE))).sorted().toList();
        }
        assertTrue(examples.size() >= 12, "examples: " + examples);
        return examples.stream().map(ex -> DynamicTest.dynamicTest(ex.getFileName().toString(), () -> buildsTheSame(ex)));
    }

    /**
     * The example copied into build/ with its kit named by the absolute path, built with dampf, its
     * build/snes put aside, then built with dampfr into the same folder: the debug file names the
     * sources relative to it.
     */
    private static void buildsTheSame(Path example) throws IOException {
        Path copy = COPIES.resolve(example.getFileName());
        delete(copy);
        try (Stream<Path> s = Files.walk(example)) {
            for (Path f : s.filter(f -> !example.relativize(f).toString().replace('\\', '/').matches("build(/.*)?")).toList()) {
                Path to = copy.resolve(example.relativize(f).toString());
                if (Files.isDirectory(f)) {
                    Files.createDirectories(to);
                } else {
                    Files.copy(f, to);
                }
            }
        }
        Path toml = copy.resolve(Project.FILE);
        String kit = "kit = \"" + Path.of("").toAbsolutePath().toString().replace("\\", "/") + "\"";
        Files.writeString(toml, Files.readString(toml).replaceFirst("(?m)^kit = \"\\.\\./\\.\\.\"", kit));
        String dampf = run("build", "snes", copy.toString());
        assertTrue(dampf.startsWith("0\n"), dampf);
        Path snes = copy.resolve("build/snes");
        Path withDampf = Files.move(snes, copy.resolve("build/snes-dampf"));
        Files.writeString(toml, "compiler = \"dampfr\"\n" + Files.readString(toml));
        String dampfr = run("build", "snes", copy.toString());
        assertEquals(dampf, dampfr, "what the build printed");
        List<String> names = names(withDampf);
        assertEquals(names, names(snes), "the files of build/snes");
        assertTrue(names.stream().anyMatch(n -> n.endsWith(".sfc")) && names.stream().anyMatch(n -> n.endsWith(".dbg")), "" + names);
        for (String n : names) {
            if (n.endsWith(".lbl") || n.endsWith(".dbg")) {
                assertEquals(lines(withDampf.resolve(n)), lines(snes.resolve(n)), n);
            } else {
                // byte for byte, line ends included (the timing report's are the system's, dampf's %n)
                assertTrue(java.util.Arrays.equals(Files.readAllBytes(withDampf.resolve(n)), Files.readAllBytes(snes.resolve(n))), n + " differs");
            }
        }
        delete(copy);
    }

    private static List<String> names(Path folder) throws IOException {
        try (Stream<Path> s = Files.list(folder)) {
            return s.map(f -> f.getFileName().toString()).sorted().toList();
        }
    }

    private static List<String> lines(Path file) throws IOException {
        List<String> lines = new ArrayList<>(Files.readAllLines(file));
        if (file.toString().endsWith(".lbl")) {
            Collections.sort(lines);
        } else if (file.toString().endsWith(".dbg")) {
            // the time of the assembly, which each build writes anew beside the ROM
            lines.replaceAll(l -> l.matches("file\tid=\\d+,name=\"[^\"/]*\".*") ? l.replaceFirst(",mtime=0x[0-9A-F]+", "") : l);
        }
        return lines;
    }

    private static void delete(Path folder) throws IOException {
        if (!Files.exists(folder)) {
            return;
        }
        try (Stream<Path> s = Files.walk(folder)) {
            for (Path f : s.sorted(Collections.reverseOrder()).toList()) {
                Files.delete(f);
            }
        }
    }

    /** A game with a warning, then with an error too: both compilers print the same, and fail the same. */
    @Test
    void warningsAndErrorsAreDampfs() throws Exception {
        needDampfr();
        Files.createDirectories(tmp.resolve("src"));
        String head = """
                name = "g"
                kit = "%s"
                sources = ["src"]
                """.formatted(Path.of("").toAbsolutePath().toString().replace("\\", "/"));
        String game = """
                #include "sdevkit/loop.h"
                uint8_t v;
                void game_init(uint16_t seed) { (void)seed; v = 300; }
                void game_tick(const uint16_t pad[SDEVKIT_PADS]) { (void)pad; }
                void game_vblank(void) { }
                """;
        Files.writeString(tmp.resolve("src/g.c"), game);
        List<String> outputs = new ArrayList<>();
        for (String compiler : List.of("", "compiler = \"dampfr\"\n")) {
            Files.writeString(tmp.resolve(Project.FILE), compiler + head);
            Files.writeString(tmp.resolve("src/g.c"), game);
            outputs.add(run("build", "snes", tmp.toString()));
            Files.writeString(tmp.resolve("src/g.c"), game.replace("v = 300;", "v = 300; w = 1; (void)u;"));
            outputs.add(run("build", "snes", tmp.toString()));
        }
        assertTrue(outputs.get(0).startsWith("0\n") && outputs.get(0).contains("warning: "), outputs.get(0));
        assertTrue(outputs.get(1).startsWith("1\n") && outputs.get(1).contains("error: dampf: ") && outputs.get(1).contains("'w'"),
                outputs.get(1));
        assertEquals(outputs.get(0), outputs.get(2), "the warning");
        assertEquals(outputs.get(1).replace("error: dampf: ", "error: dampfr: "), outputs.get(3), "the errors");
    }
}
