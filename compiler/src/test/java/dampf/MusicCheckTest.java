package dampf;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

import dampf.emu.Apu;
import dampf.emu.ExampleCheck;
import dampf.emu.Snes;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.concurrent.TimeUnit;
import org.junit.jupiter.api.Test;

/**
 * SNES music (ADR-6G3HKN6P): dev/music_check plays a song of Krautrecker's on its driver, and two
 * sound effects through it, with a stop, the same song again and a track the SNES does not play.
 * It plays its check.txt as {@link ExamplesTest} plays an example, in dampf's emulator, on the
 * desktop and the web, with the same checksums and the same sound.txt, which records what the CPU
 * sends (ADR-6G3E49C5); where Mesen is, its sound.txt is the desktop's too. And the driver runs in
 * dampf's emulator: the song plays, and an effect reaches the DSP with the song's directory.
 */
class MusicCheckTest {
    private static final Path CHECK = Path.of("dev/music_check");

    @Test
    void theSnesTheDesktopAndTheWebSendTheSame() throws Exception {
        boolean desktop = ExamplesTest.desktop(), web = ExamplesTest.web();
        ExamplesTest.playsTheSameOnBoth(CHECK, desktop, web);
        List<String> sound = Files.readAllLines(CHECK.resolve("build/emu-check/sound.txt"));
        List<String> commands = sound.stream().filter(l -> !l.matches(".* [0-9a-f]{2} [0-9a-f]{2}")).toList();
        assertEquals(9, commands.size(), "the song loaded and played, loaded again with the effects and played, the uploads, "
                + "stop, play, stop (the chase), play:\n" + String.join("\n", commands));
        assertTrue(commands.get(0).startsWith("init load 0800 ") && commands.get(2).startsWith("init load 0800 "), commands.toString());
        assertEquals(List.of("init play", "init play", "119 stop", "199 play", "239 stop", "279 play"),
                List.of(commands.get(1), commands.get(3), commands.get(5), commands.get(6), commands.get(7), commands.get(8)));
        String mesen = System.getProperty("dampf.mesen");
        if (mesen == null || !desktop) {
            return;
        }
        run(List.of("env", "MESEN=" + Path.of(mesen).toAbsolutePath(), "sh", "dev/compare_example.sh", CHECK.toString()), 0);
    }

    /** The driver plays in dampf's emulator: after tick 31, the song's voices and the gem on voice 6. */
    @Test
    void theDriverPlaysTheSongAndTheEffects() throws Exception {
        Path rom = CHECK.resolve("build/music_check_driver.sfc");
        Compiler.Result r = ExamplesTest.compile(CHECK, rom);
        Snes snes = new Snes(Files.readAllBytes(r.rom().rom()));
        int[] ticks = { -1 };
        snes.onPortWrite((port, value, clock) -> {
            if (port == 0x21FD && ++ticks[0] == 32) {
                snes.stop();
            }
        });
        snes.run(2000 * ExampleCheck.FRAME);
        assertEquals(32, ticks[0], "the ticks played");
        Apu apu = snes.apu();
        assertEquals(0x2E, apu.dsp(0x5D), "DIR: the song's directory page, which PLAY set");
        assertTrue(apu.dsp(0x02) != 0 || apu.dsp(0x03) != 0, "voice 0 has a pitch: the song plays");
        assertEquals(0x0D, apu.dsp(0x64), "voice 6's sample: the gem, the effects' first entry after the song's 13");
        assertEquals(0x40, apu.dsp(0x4C), "KON: voice 6, the gem of tick 29, passed on by the driver");
        int entry = (apu.dsp(0x5D) << 8) + 0x0D * 4;
        byte[] aram = apu.aram();
        int start = (aram[entry] & 0xFF) | (aram[entry + 1] & 0xFF) << 8;
        assertEquals(0x66F8, start, "the gem's samples where the song leaves the audio RAM free");
    }

    private static String run(List<String> cmd, int status) throws IOException, InterruptedException {
        Process p = new ProcessBuilder(cmd).redirectErrorStream(true).start();
        String out = new String(p.getInputStream().readAllBytes(), StandardCharsets.UTF_8);
        if (!p.waitFor(900, TimeUnit.SECONDS)) {
            p.destroyForcibly();
        }
        assertEquals(status, p.exitValue(), String.join(" ", cmd) + "\n" + out);
        return out;
    }
}
