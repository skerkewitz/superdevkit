package dampf;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.io.IOException;
import java.nio.channels.FileChannel;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.concurrent.TimeUnit;

/**
 * The superdevkit command as a user has it: the program {@code ./gradlew installDist} writes,
 * build/install/superdevkit/bin/superdevkit ({@code superdevkit.bat} through cmd on Windows). The
 * kit's tests build their projects through it and never through the command's classes, so that the
 * program under them can change from Java to Rust while they stay as they are
 * (docs/command-in-rust.md, step 1). What it prints is both streams in one, as a user sees them,
 * with its exit status.
 *
 * <p>The test classes run in parallel JVMs (docs/testing.md), and several build the same example.
 * A call holds a lock on the project's {@code build/.kit-command.lock}, across the JVMs, for as
 * long as the program runs, so two builds of one project never write the same files at once. The
 * SNES build of a project ({@link #snes}) is made once per test run: the first class that needs it
 * builds it, and the others take its ROM, its argument file and what it printed. Gradle names
 * the run ({@code SUPERDEVKIT_TEST_RUN}); without it (a test started outside Gradle) each JVM
 * builds a project once.
 */
public final class KitCommand {
    private KitCommand() {}

    /** The installation the tests use: the repository's, which installDist writes before they run. */
    public static final Path HOME = Path.of("build/install/superdevkit").toAbsolutePath();

    private static final boolean WINDOWS = System.getProperty("os.name").toLowerCase(Locale.ROOT).startsWith("windows");

    /** The name of a program of the installation's bin/ on this system (NAME.exe on Windows). */
    public static Path program(String name) {
        return HOME.resolve("bin").resolve(WINDOWS ? name + ".exe" : name);
    }

    /** What the command printed on both streams, and its exit status. */
    public record Result(int exit, String out) {}

    /**
     * {@code superdevkit build TARGET FOLDER} for the project in {@code dir}.
     */
    public static synchronized Result build(Path dir, String target) throws IOException, InterruptedException {
        try (FileChannel _ = lock(dir)) {
            return call("build", target, dir.toAbsolutePath().normalize().toString());
        }
    }

    /**
     * The SNES build of a project, as {@code superdevkit build snes} made it: what it printed (the
     * compiler's warnings among it), the ROM, and the arguments of {@code build/snes/NAME.args}, the
     * argument file for dampf the build writes (ADR-6F3CJW9N), with its paths absolute.
     */
    public record Snes(String out, byte[] rom, List<String> args) {
        /**
         * The options of dampf the build compiled with, writing to {@code rom}: the game, then the
         * kit's lib/snes as the library, the include folders, the defines, the entry and the save RAM.
         */
        public Compiler.Options options(Path rom) throws IOException {
            List<Path> sources = new ArrayList<>(), includes = new ArrayList<>(), library = new ArrayList<>();
            List<String> defines = new ArrayList<>();
            String entry = "main";
            int sram = 0;
            for (int i = 0; i < args.size(); i++) {
                String a = args.get(i);
                switch (a) {
                    case "-I" -> includes.add(Path.of(args.get(++i)));
                    case "-D" -> defines.add(args.get(++i));
                    case "--entry" -> entry = args.get(++i);
                    case "--sram" -> sram = Integer.parseInt(args.get(++i));
                    case "--lib" -> {
                        List<Path> lib = ConfigFile.sources(Path.of(args.get(++i)));
                        sources.addAll(lib);
                        library.addAll(lib);
                    }
                    default -> {
                        assertTrue(!a.startsWith("-"), "an option of the argument file the tests do not know: " + a);
                        sources.addAll(ConfigFile.sources(Path.of(a)));
                    }
                }
            }
            return new Compiler.Options(sources, includes, defines, entry, rom).withBackend(Compiler.Backend.MIR)
                    .withSram(sram).withLibrary(library);
        }
    }

    /** The SNES builds this JVM made or took, by project folder. */
    private static final Map<Path, Snes> SNES = new HashMap<>();

    /** The test run Gradle names, or null. */
    private static final String RUN = System.getenv("SUPERDEVKIT_TEST_RUN");

    /**
     * {@code superdevkit build snes} of the project in {@code dir}, once per test run (the class
     * comment); the test fails if the build does.
     */
    public static synchronized Snes snes(Path dir) throws IOException, InterruptedException {
        Path project = dir.toAbsolutePath().normalize();
        Snes known = SNES.get(project);
        if (known != null) {
            return known;
        }
        Snes snes;
        try (FileChannel _ = lock(project)) {
            Path record = project.resolve("build/.kit-command-snes");
            String out = null;
            if (RUN != null && Files.isRegularFile(record)) {
                String text = Files.readString(record, StandardCharsets.UTF_8);
                if (text.startsWith(RUN + "\n")) {
                    out = text.substring(RUN.length() + 1);
                }
            }
            if (out == null) {
                Files.deleteIfExists(record);
                Result r = call("build", "snes", project.toString());
                assertEquals(0, r.exit(), project + ": superdevkit build snes\n" + r.out());
                out = r.out();
                if (RUN != null) {
                    Files.writeString(record, RUN + "\n" + out, StandardCharsets.UTF_8);
                }
            }
            String built = out.lines().filter(l -> l.startsWith("built ")).reduce((a, b) -> b).orElse(null);
            assertTrue(built != null, project + ": superdevkit build snes printed no 'built' line\n" + out);
            Path rom = project.resolve(built.substring("built ".length()));
            String file = rom.getFileName().toString();
            Path args = rom.resolveSibling(file.substring(0, file.length() - ".sfc".length()) + ".args");
            snes = new Snes(out, Files.readAllBytes(rom), List.copyOf(ConfigFile.read(args)));
        }
        SNES.put(project, snes);
        return snes;
    }

    /**
     * The lock of a project's builds across the test JVMs (the class comment), held until the
     * returned channel is closed.
     */
    private static FileChannel lock(Path dir) throws IOException {
        Path file = Files.createDirectories(dir.resolve("build")).resolve(".kit-command.lock");
        FileChannel channel = FileChannel.open(file, StandardOpenOption.CREATE, StandardOpenOption.WRITE);
        try {
            channel.lock();
        } catch (IOException | RuntimeException e) {
            channel.close();
            throw e;
        }
        return channel;
    }

    /** The installed superdevkit with the arguments, in the repository's top folder. */
    private static Result call(String... args) throws IOException, InterruptedException {
        Path launcher = HOME.resolve("bin").resolve(WINDOWS ? "superdevkit.bat" : "superdevkit");
        assertTrue(Files.isRegularFile(launcher), "no " + launcher + ": ./gradlew installDist writes it");
        List<String> cmd = new ArrayList<>(WINDOWS ? List.of("cmd", "/c", launcher.toString()) : List.of(launcher.toString()));
        cmd.addAll(List.of(args));
        Process p = new ProcessBuilder(cmd).redirectErrorStream(true).start();
        p.getOutputStream().close();
        String out = new String(p.getInputStream().readAllBytes(), StandardCharsets.UTF_8);
        if (!p.waitFor(600, TimeUnit.SECONDS)) {
            p.destroyForcibly();
            throw new AssertionError("superdevkit " + String.join(" ", args) + " did not end in 10 minutes\n" + out);
        }
        return new Result(p.exitValue(), out);
    }
}
