package dampf;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;
import static org.junit.jupiter.api.Assertions.fail;

import dampf.emu.ExampleCheck;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.TimeUnit;
import java.util.stream.Stream;
import org.junit.jupiter.api.DynamicTest;
import org.junit.jupiter.api.TestFactory;

/**
 * Every example builds for the SNES and plays its {@code check.txt}, on the SNES and on the
 * desktop, with the same checksum after every tick:
 *
 * <ol>
 *   <li>the SNES: built as superdevkit build snes builds it (its superdevkit.toml: the assets
 *       converted, dampf from MIR with the kit's lib/snes), and dampf's emulator plays the ROM with the input of
 *       {@code check.txt} ({@link ExampleCheck}), the checksums into
 *       {@code build/emu-check/hashes.txt}, the frames per tick into {@code frames.txt} there (on average, and of the slowest 60 ticks in
 *       a row), and the master cycles from the end of each tick to the end of the next into
 *       {@code ticks.txt}; a {@code budget T1 T2} line of {@code check.txt} fails the test when a tick
 *       from T1 to T2 - 1 took more than a frame;</li>
 *   <li>the desktop (where raylib was fetched, by a superdevkit build linux before: the tests
 *       download nothing): built as superdevkit build linux builds it, then the same check without a window, without a byte
 *       the SNES would lose and without a register write Rachael does not draw, its checksums
 *       into {@code build/desktop-check/hashes.txt}, and the run's recording ({@code --record}:
 *       the format a session in the window is saved in with F11) must have the same buttons and
 *       the SNES's checksum for every tick;</li>
 *   <li>both lists the same: dampf's code and gcc's, lib/snes and Rachael computed the same game.
 *       The first tick that differs is named. And the same sound ({@code sound.txt} in both
 *       folders): what game_init uploaded into the audio RAM, and every DSP write the CPU sent
 *       the driver in the emulator is one Rachael's DSP got, in the same tick (ADR-6G3E49C5); the
 *       desktop's check plays nothing
 *       that Rachael's DSP does not model ({@code unheard 0}).</li>
 *   <li>the web (where raylib was fetched for the web, emcc runs and Playwright is installed in
 *       tools/web_check): built as superdevkit build web builds it, and the same check in headless
 *       Chromium (tools/web_check/web_check.js gives the page the file and runs its main with
 *       --check), into {@code build/web-check}, with the same comparisons as the desktop's: emcc's
 *       WebAssembly computed the same game as gcc and dampf.</li>
 * </ol>
 *
 * The picture is compared by dev/compare_example.sh (Mesen), which also compares Mesen's
 * checksums with the desktop's.
 */
public class ExamplesTest {

    @TestFactory
    Stream<DynamicTest> everyExampleBuildsAndPlaysTheSameOnBoth() throws IOException {
        List<Path> examples = examples();
        assertTrue(!examples.isEmpty(), "no examples with a superdevkit.toml");
        boolean desktop = desktop();
        boolean web = web();
        return examples.stream().map(ex -> DynamicTest.dynamicTest(ex.getFileName().toString(), () -> playsTheSameOnBoth(ex, desktop, web)));
    }

    /**
     * One project (an example, or a check of the kit's such as dev/publish_check) as the class
     * comment says: built for the SNES and played there, then on the desktop and the web where
     * they build, with the same checksum after every tick and the same sound.
     */
    static void playsTheSameOnBoth(Path ex, boolean desktop, boolean web) throws Exception {
        String name = ex.getFileName().toString();
        Compiler.Result r = compile(ex, ex.resolve("build/" + name + "_test.sfc"));
        assertTrue(Files.size(r.rom().rom()) >= 32 * 1024, "no ROM written");
        List<String> overflow = r.warnings().stream().filter(w -> w.contains("[-Woverflow]")).toList();
        assertTrue(overflow.isEmpty(), name + ": constants that do not fit their type\n" + String.join("\n", overflow));

        Path check = ex.resolve("check.txt");
        if (!Files.isRegularFile(check)) {
            return;
        }
        ExampleCheck.Input input = ExampleCheck.parse(check);
        ExampleCheck.Result snes = ExampleCheck.run(Files.readAllBytes(r.rom().rom()), input, 40 * input.ticks() + 2000);
        Path emu = Files.createDirectories(ex.resolve("build/emu-check"));
        Files.write(emu.resolve("hashes.txt"), snes.lines());
        Files.write(emu.resolve("sound.txt"), snes.sound());
        List<String> ticks = new ArrayList<>();
        for (int i = 0; i < snes.tickEnds().size(); i++) {
            ticks.add(i + " " + (snes.tickEnds().get(i) - (i == 0 ? snes.tickEnds().get(0) : snes.tickEnds().get(i - 1))));
        }
        Files.write(emu.resolve("ticks.txt"), ticks);
        long[] second = snes.slowestWindow(60);
        Files.writeString(emu.resolve("frames.txt"), String.format(
                "frames %d ticks %d frames per tick %.3f slowest tick %d frames slowest 60 ticks %.3f frames per tick from tick %d%n",
                snes.frames(), snes.hashes().size(), snes.framesPerTick(), (snes.slowestTick() + ExampleCheck.FRAME - 1) / ExampleCheck.FRAME,
                second[0] / 60.0 / ExampleCheck.FRAME, second[1]));
        for (ExampleCheck.Budget b : input.budgets()) {
            List<Long> over = snes.overBudget(b);
            assertTrue(over.isEmpty(), name + ": ticks " + over + " took more than a frame (budget " + b.from() + " to " + b.to()
                    + " in check.txt; build/emu-check/ticks.txt has the cycles of every tick)");
        }
        if (desktop) {
            buildTarget(ex, "linux");
            Path out = Files.createDirectories(ex.resolve("build/desktop-check"));
            Path recording = out.resolve("recording.txt");
            String result = run(ex.resolve("build/linux/" + name).toString(), "--check", check.toString(), "--out", out.toString(),
                    "--record", recording.toString());
            sameAsTheSnes(name, "the desktop", out, result, input, snes);
        }
        if (web) {
            buildTarget(ex, "web");
            Path out = Files.createDirectories(ex.resolve("build/web-check"));
            String result = run("node", WEB_CHECK.resolve("web_check.js").toString(), ex.resolve("build/web").toString(),
                    check.toString(), out.toString(), "--record", out.resolve("recording.txt").toString());
            sameAsTheSnes(name, "the web", out, result, input, snes);
        }
    }

    /** Whether the desktop's check runs here: raylib fetched by a superdevkit build linux before. */
    static boolean desktop() {
        return Files.isRegularFile(Path.of("build/raylib/linux/lib/libraylib.a"));
    }

    /**
     * The check of a frontend (the desktop's program, or the web's in headless Chromium) in
     * {@code out} against the SNES's: nothing lost, undrawn or unheard, the same checksum after
     * every tick, the same sound, and a recording with the same buttons and the SNES's checksums.
     */
    private static void sameAsTheSnes(String name, String where, Path out, String result, ExampleCheck.Input input,
            ExampleCheck.Result snes) throws IOException {
        String dir = "build/" + out.getFileName();
        assertTrue(result.contains(" lost 0"), where + ": " + result);
        assertTrue(result.contains(" undrawn 0"), where + ": " + result);
        assertTrue(result.contains(" unheard 0"), where + ": " + result);
        List<String> pc = Files.readAllLines(out.resolve("hashes.txt"));
        List<String> sn = snes.lines();
        for (int i = 0; i < Math.min(pc.size(), sn.size()); i++) {
            if (!pc.get(i).equals(sn.get(i))) {
                fail(name + ": the SNES and " + where + " differ first after tick " + i + " (SNES " + sn.get(i) + ", " + where + " "
                        + pc.get(i) + "; build/emu-check and " + dir + " have all)");
            }
        }
        assertEquals(pc.size(), sn.size(), name + ": ticks played on " + where);
        List<String> pcSound = Files.readAllLines(out.resolve("sound.txt"));
        List<String> snSound = snes.sound();
        for (int i = 0; i < Math.min(pcSound.size(), snSound.size()); i++) {
            if (!pcSound.get(i).equals(snSound.get(i))) {
                fail(name + ": the sound differs first in line " + (i + 1) + " of sound.txt (SNES " + snSound.get(i)
                        + ", " + where + " " + pcSound.get(i) + "; build/emu-check and " + dir + " have all)");
            }
        }
        assertEquals(pcSound.size(), snSound.size(), name + ": the lines of sound.txt on " + where);

        // the recording of the same run (lib/desktop, F11 in the window) is a check.txt of its
        // own: the same buttons every tick, and the SNES's checksums
        ExampleCheck.Input rec = ExampleCheck.parse(out.resolve("recording.txt"));
        assertEquals(input.ticks(), rec.ticks(), name + ": ticks recorded on " + where);
        for (long t = 0; t < input.ticks(); t++) {
            assertEquals(input.pad(t), rec.pad(t), name + ": the recorded buttons of tick " + t + " on " + where);
            assertEquals(snes.hashes().get((int) t), rec.recorded(t), name + ": the recorded checksum of tick " + t + " on " + where);
        }
    }

    /** tools/web_check, where Playwright plays a web build's check in headless Chromium. */
    private static final Path WEB_CHECK = Path.of("tools/web_check");

    /**
     * The web's check runs where the web builds (raylib fetched for the web, emcc) and Playwright is
     * installed in tools/web_check (its README.md).
     */
    static boolean web() {
        return DesktopIsolationTest.webBuilds() && Files.isDirectory(WEB_CHECK.resolve("node_modules/@playwright/test"));
    }

    /** The examples: the folders of examples/ with a superdevkit.toml. */
    public static List<Path> examples() throws IOException {
        try (Stream<Path> s = Files.list(Path.of("examples"))) {
            return s.filter(d -> Files.isRegularFile(d.resolve(superdevkit.project.Project.FILE))).sorted().toList();
        }
    }

    /** An example built as superdevkit build snes builds it: the assets converted, then dampf (MIR). */
    public static Compiler.Result compile(Path ex, Path out) throws Exception {
        return Compiler.compile(options(ex, out).withBackend(Compiler.Backend.MIR));
    }

    /** The dampf options of an example's SNES build (its superdevkit.toml), after its assets are converted. */
    public static Compiler.Options options(Path ex, Path out) throws Exception {
        superdevkit.project.Project p = superdevkit.project.Project.read(ex.toAbsolutePath().normalize());
        superdevkit.project.Kit kit = superdevkit.project.Kit.of(p);
        java.io.ByteArrayOutputStream log = new java.io.ByteArrayOutputStream();
        java.io.PrintStream ps = new java.io.PrintStream(log, true, StandardCharsets.UTF_8);
        assertEquals(0, superdevkit.project.Build.run(superdevkit.project.Build.assets(p), false, false, false, ps, ps),
                log.toString(StandardCharsets.UTF_8));
        return superdevkit.project.Build.dampfOptions(p, kit, out);
    }

    /** The desktop or web program of an example, as superdevkit build linux or web builds it. */
    static void buildTarget(Path ex, String target) throws Exception {
        superdevkit.project.Project p = superdevkit.project.Project.read(ex.toAbsolutePath().normalize());
        superdevkit.project.Kit kit = superdevkit.project.Kit.of(p);
        java.io.ByteArrayOutputStream log = new java.io.ByteArrayOutputStream();
        java.io.PrintStream ps = new java.io.PrintStream(log, true, StandardCharsets.UTF_8);
        assertEquals(0, superdevkit.project.Build.run(superdevkit.project.Build.plan(p, kit, target, false), false, false, false, ps, ps),
                log.toString(StandardCharsets.UTF_8));
    }

    private static String run(String... cmd) throws IOException, InterruptedException {
        Process p = new ProcessBuilder(cmd).redirectErrorStream(true).start();
        String out = new String(p.getInputStream().readAllBytes(), StandardCharsets.UTF_8);
        if (!p.waitFor(300, TimeUnit.SECONDS)) {
            p.destroyForcibly();
        }
        assertEquals(0, p.exitValue(), String.join(" ", cmd) + "\n" + out);
        return out;
    }
}
