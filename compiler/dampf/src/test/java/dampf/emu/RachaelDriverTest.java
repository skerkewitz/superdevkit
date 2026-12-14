package dampf.emu;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;
import static org.junit.jupiter.api.Assertions.fail;

import dampf.util.Processes;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.TimeUnit;
import java.util.regex.Matcher;
import java.util.regex.Pattern;
import java.util.zip.ZipFile;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

/**
 * Krautrecker's driver plays on Rachael as in Mesen (ADR-6G3QXFJ0, step 4): the song of
 * examples/music, started as a game starts it through the library (lib/rachael/sfx.c: the driver
 * uploaded, the song loaded with the driver's LOAD and played with PLAY, all through the ports to
 * her SPC700), makes the same DSP writes, each in the same tick of the driver, as the song's .spc
 * made in Mesen (rachael/sprite_run-mesen.txt, recorded by dev/record_mesen_dsp.sh): every write
 * to 40 ticks past the song's end, so the loop back is in it. Her DSP plays the writes as blargg's
 * does (RachaelDspTest), so the desktop sounds as the SNES.
 */
class RachaelDriverTest {
    private static final Path SONG = Path.of("examples/music/assets/music/sprite_run.zip");
    private static final Path MESEN = Path.of("compiler/dampf/src/test/resources/rachael/sprite_run-mesen.txt");
    private static final int TICKS = 3112;
    private static final String[] PARTS = { "driver", "song", "directory", "samples" };

    @TempDir
    Path tmp;

    @Test
    void playsTheSongAsMesen() throws IOException, InterruptedException {
        Path exe = tmp.resolve("driver_run");
        Processes.check(Path.of("."), Duration.ofMinutes(1), List.of("cc", "-std=c99", "-O2", "-Wall", "-Wextra", "-Werror",
                "-I", "lib/include", "-I", "lib/rachael", "compiler/dampf/src/test/resources/rachael/driver_run.c",
                "lib/rachael/sfx.c", "lib/rachael/music.c", "lib/rachael/apu.c", "lib/rachael/spc700.c", "lib/rachael/dsp.c",
                "-o", exe.toString()));
        Path[] file = new Path[PARTS.length];
        int[] address = new int[PARTS.length];
        try (ZipFile zip = new ZipFile(SONG.toFile())) {
            String manifest = new String(zip.getInputStream(zip.getEntry("manifest.json")).readAllBytes(), StandardCharsets.UTF_8);
            for (int i = 0; i < PARTS.length; i++) {
                Matcher m = Pattern.compile("\"" + PARTS[i] + "\"\\s*:\\s*\\{\\s*\"file\"\\s*:\\s*\"([^\"]+)\"\\s*,\\s*\"address\"\\s*:\\s*(\\d+)")
                        .matcher(manifest);
                assertTrue(m.find(), "the manifest's " + PARTS[i]);
                file[i] = tmp.resolve(PARTS[i] + ".bin");
                Files.write(file[i], zip.getInputStream(zip.getEntry(m.group(1))).readAllBytes());
                address[i] = Integer.parseInt(m.group(2));
            }
        }
        // driver_run TICKS DRIVER DIRECTORY ADDRESS=FILE ...: the song, its directory, its samples
        List<String> command = new ArrayList<>(List.of(exe.toString(), Integer.toString(TICKS), file[0].toString(),
                Integer.toHexString(address[2])));
        for (int i = 1; i < PARTS.length; i++) {
            command.add(Integer.toHexString(address[i]) + "=" + file[i]);
        }
        Path out = tmp.resolve("rachael.txt");
        Process p = new ProcessBuilder(command).redirectOutput(out.toFile()).redirectError(ProcessBuilder.Redirect.INHERIT).start();
        assertTrue(p.waitFor(2, TimeUnit.MINUTES), "the runner did not finish");
        assertEquals(0, p.exitValue(), "the runner's exit status");
        List<String> rachael = Files.readAllLines(out);
        List<String> mesen = Files.readAllLines(MESEN).stream().filter(l -> !l.startsWith("#")).toList();
        int i = 0;
        while (i < rachael.size() && i < mesen.size() && rachael.get(i).equals(mesen.get(i))) {
            i++;
        }
        if (i < rachael.size() || i < mesen.size()) {
            fail("Rachael's DSP writes differ from Mesen's at write " + i + " of " + mesen.size() + " (\"tick reg value\"): "
                    + (i < rachael.size() ? rachael.get(i) : "none") + " here, " + (i < mesen.size() ? mesen.get(i) : "none")
                    + " in Mesen");
        }
    }
}
