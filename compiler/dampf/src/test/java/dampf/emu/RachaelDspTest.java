package dampf.emu;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;
import static org.junit.jupiter.api.Assumptions.assumeTrue;

import dampf.util.Processes;
import java.io.IOException;
import java.io.InputStream;
import java.net.URI;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;
import java.util.ArrayList;
import java.util.HexFormat;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Random;
import java.util.concurrent.TimeUnit;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

/**
 * Rachael's S-DSP (lib/rachael/dsp.c, ADR-6G3QXFJ0), a port of ares's, plays as blargg's accurate
 * SPC_DSP (snes_spc 0.9.0, LGPL 2.1, fetched by the test and never part of the kit): random
 * scenarios, each with random audio RAM (BRR blocks with every filter, loop and end), random
 * registers for every voice and random writes at random steps afterwards (KON, KOF, PMON, NON, EON,
 * FLG, the echo's registers, ...), must give the same samples, every one. With {@code -PdspTests}
 * it runs 200 scenarios against blargg's (built here with the host's C++ compiler), and with
 * {@code -PdspTests=update} it then writes the outputs' hashes of the first ones to
 * {@code rachael/dsp-scenarios.txt}; every build checks Rachael's against those.
 *
 * <p>Both start from power on with every register 0 but FLG $E0; blargg's latches ESA and FLG's
 * echo bit from its own reset for the first sample, so a scenario keeps the echo from writing and
 * starts its random writes after 16 samples, when the two have settled.
 */
class RachaelDspTest {
    private static final Path HASHES = Path.of("compiler/dampf/src/test/resources/rachael/dsp-scenarios.txt");
    private static final Path CACHE = Path.of(System.getProperty("user.home"), ".cache", "dampf", "snes_spc");
    /** blarggs-audio-libraries/snes_spc, the commit of 0.9.0 as published. */
    private static final String SNES_SPC = "https://raw.githubusercontent.com/blarggs-audio-libraries/snes_spc/"
            + "ec8ee2bbe30451614c1d02a83f7af1c97d497d45/snes_spc/";
    private static final int SAMPLES = 3000;
    private static final int CHECKED = 20;

    @TempDir
    Path tmp;

    /** A scenario of dsp_run.c's format. */
    static String scenario(long seed) {
        Random r = new Random(seed);
        StringBuilder b = new StringBuilder();
        byte[] ram = new byte[0x10000];
        r.nextBytes(ram);
        b.append("ram 0 ").append(HexFormat.of().formatHex(ram)).append('\n');
        List<int[]> writes = new ArrayList<>();
        writes.add(new int[] { 0, 0x6C, 0x20 | r.nextInt(32) });     // the echo does not write yet
        writes.add(new int[] { 0, 0x0C, r.nextInt(256) });
        writes.add(new int[] { 0, 0x1C, r.nextInt(256) });
        writes.add(new int[] { 0, 0x5D, r.nextInt(256) });
        for (int v = 0; v < 8; v++) {
            for (int k = 0; k < 8; k++) {
                writes.add(new int[] { 0, v * 16 + k, r.nextInt(256) });
            }
        }
        int[] common = { 0x4C, 0x4C, 0x5C, 0x2D, 0x3D, 0x4D, 0x6C, 0x0D, 0x2C, 0x3C, 0x6D, 0x7D, 0x7C, 0x5D };
        for (int t = 32 * 16; ; ) {
            t += 1 + r.nextInt(1999);
            if (t >= SAMPLES * 32) {
                break;
            }
            int reg = r.nextInt(20) < common.length ? common[r.nextInt(common.length)] : r.nextInt(128);
            int value = r.nextInt(256);
            if (reg == 0x6C && r.nextInt(10) != 0) {
                value &= 0x7F;      // the soft reset now and then
            }
            writes.add(new int[] { t, reg, value });
        }
        for (int[] w : writes) {
            b.append("w ").append(w[0]).append(' ').append(w[1]).append(' ').append(w[2]).append('\n');
        }
        return b.append("run ").append(SAMPLES).append('\n').toString();
    }

    private List<String> run(Path exe, String scenario) throws IOException, InterruptedException {
        Path in = tmp.resolve("scenario.txt");
        Files.writeString(in, scenario);
        Path out = tmp.resolve("out.txt");
        Process p = new ProcessBuilder(exe.toString()).redirectInput(in.toFile()).redirectOutput(out.toFile()).start();
        assertTrue(p.waitFor(2, TimeUnit.MINUTES), "the runner did not finish");
        assertEquals(0, p.exitValue(), "the runner's exit status");
        return Files.readAllLines(out);
    }

    private Path rachael() throws IOException {
        Path exe = tmp.resolve("dsp_run");
        Processes.check(Path.of("."), Duration.ofMinutes(1), List.of("cc", "-std=c99", "-O2", "-Wall", "-Wextra", "-Werror",
                "-I", "lib/include", "-I", "lib/rachael", "compiler/dampf/src/test/resources/rachael/dsp_run.c", "lib/rachael/dsp.c",
                "-o", exe.toString()));
        return exe;
    }

    private static String hash(List<String> lines) {
        long h = 0xcbf29ce484222325L;
        for (String l : lines) {
            for (byte c : (l + "\n").getBytes(StandardCharsets.US_ASCII)) {
                h = (h ^ (c & 0xFF)) * 0x100000001b3L;
            }
        }
        return String.format("%016x", h);
    }

    /** Every build: Rachael's outputs are the ones blargg's agreed with. */
    @Test
    void playsTheScenariosBlarggsDspPlayed() throws Exception {
        Map<Long, String> recorded = new LinkedHashMap<>();
        for (String l : Files.readAllLines(HASHES)) {
            if (!l.isBlank() && !l.startsWith("#")) {
                String[] w = l.trim().split("\\s+");
                recorded.put(Long.parseLong(w[0]), w[1]);
            }
        }
        assertEquals(CHECKED, recorded.size(), "scenarios in " + HASHES);
        Path exe = rachael();
        List<String> changed = new ArrayList<>();
        for (Map.Entry<Long, String> e : recorded.entrySet()) {
            List<String> out = run(exe, scenario(e.getKey()));
            assertEquals(SAMPLES, out.size(), "samples of scenario " + e.getKey());
            if (!hash(out).equals(e.getValue())) {
                changed.add(Long.toString(e.getKey()));
            }
        }
        assertTrue(changed.isEmpty(), "Rachael's DSP plays scenarios " + changed + " otherwise than blargg's did: "
                + "run ./gradlew test --tests dampf.emu.RachaelDspTest -PdspTests to compare");
    }

    /** -PdspTests: 200 scenarios against blargg's SPC_DSP, sample for sample. */
    @Test
    void playsAsBlarggsDsp() throws Exception {
        String mode = System.getProperty("dampf.dspTests");
        assumeTrue(mode != null, "set -PdspTests to run");
        Path blargg = blargg();
        Path exe = rachael();
        List<String> failures = new ArrayList<>();
        StringBuilder hashes = new StringBuilder("# RachaelDspTest: the hash of Rachael's output for each scenario (seed),\n"
                + "# where blargg's SPC_DSP gave the same samples. Written by -PdspTests=update.\n");
        for (long seed = 0; seed < 200; seed++) {
            String sc = scenario(seed);
            List<String> a = run(exe, sc);
            List<String> b = run(blargg, sc);
            if (!a.equals(b)) {
                int first = 0;
                while (first < Math.min(a.size(), b.size()) && a.get(first).equals(b.get(first))) {
                    first++;
                }
                failures.add("scenario " + seed + ": first at sample " + first + ", Rachael "
                        + (first < a.size() ? a.get(first) : "-") + ", blargg " + (first < b.size() ? b.get(first) : "-"));
            } else if (seed < CHECKED) {
                hashes.append(seed).append(' ').append(hash(a)).append('\n');
            }
        }
        System.out.println("Rachael's DSP against blargg's: 200 scenarios, " + failures.size() + " differ");
        assertTrue(failures.isEmpty(), failures.size() + " scenarios differ:\n" + String.join("\n", failures));
        if (mode.equals("update")) {
            Files.writeString(HASHES, hashes.toString());
        }
    }

    /** blargg's SPC_DSP and the runner, built once into the cache. */
    private Path blargg() throws IOException, InterruptedException {
        Files.createDirectories(CACHE);
        for (String f : List.of("SPC_DSP.cpp", "SPC_DSP.h", "blargg_common.h", "blargg_config.h", "blargg_endian.h",
                "blargg_source.h")) {
            Path file = CACHE.resolve(f);
            if (!Files.exists(file)) {
                HttpResponse<InputStream> r = HttpClient.newHttpClient().send(HttpRequest.newBuilder(URI.create(SNES_SPC + f)).build(),
                        HttpResponse.BodyHandlers.ofInputStream());
                assertEquals(200, r.statusCode(), "fetching " + f);
                try (InputStream in = r.body()) {
                    Files.write(file, in.readAllBytes());
                }
            }
        }
        Path exe = tmp.resolve("blargg_run");
        Processes.check(Path.of("."), Duration.ofMinutes(2), List.of("c++", "-O2", "-I", CACHE.toString(),
                "compiler/dampf/src/test/resources/rachael/blargg_run.cpp", CACHE.resolve("SPC_DSP.cpp").toString(), "-o", exe.toString()));
        return exe;
    }
}
