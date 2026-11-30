package superdevkit.sfx;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.function.UnaryOperator;
import java.util.zip.ZipEntry;
import java.util.zip.ZipInputStream;
import java.util.zip.ZipOutputStream;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

/**
 * Songs exported by Krautrecker (ADR-6G3HKN6P): what the build reads from a zip, what it refuses,
 * where the effects go in a game with several songs, and the C it writes. The zip is the kit's
 * check's (dev/music_check), Sprite Run with 2 voices for the effects; the others are made from it.
 */
class KrautreckerTest {
    private static final Path ZIP = Path.of("dev/music_check/assets/sprite_run.zip");

    @TempDir
    Path tmp;

    @Test
    void readsTheSongAsItsManifestSays() throws Exception {
        Krautrecker.Song s = Krautrecker.read(ZIP);
        assertEquals("Sprite Run", s.title());
        assertEquals(1323, s.driver().length);
        assertEquals(List.of(0x0800, 0x2E00, 0x2F00), s.parts().stream().map(Krautrecker.Part::address).toList());
        assertEquals(0x2E00, s.directory());
        assertEquals(13, s.firstFree());
        assertEquals(0x66F8, s.free());
        assertEquals(2, s.effectVoices(), "voices 6 and 7");
        assertTrue(s.warnings().isEmpty());
    }

    @Test
    void refusesAnotherPortInterface() throws Exception {
        Path z = variant("port.zip", m -> m.replace("\"portInterface\": 1", "\"portInterface\": 2"), Map.of());
        Sfx.Failure f = assertThrows(Sfx.Failure.class, () -> Krautrecker.read(z));
        assertTrue(f.messages().get(0).contains("port interface 2") && f.messages().get(0).contains("speaks 1"), f.messages().toString());
    }

    @Test
    void refusesASongWithAnErrorAndPassesItsWarnings() throws Exception {
        Path bad = variant("bad.zip", m -> m.replace("\"diagnostics\": []",
                "\"diagnostics\": [{\"severity\": \"error\", \"kind\": \"aramOverBudget\", \"message\": \"too big\"}]"), Map.of());
        Sfx.Failure f = assertThrows(Sfx.Failure.class, () -> Krautrecker.read(bad));
        assertTrue(f.messages().get(0).endsWith("Krautrecker: too big"), f.messages().toString());
        Path warned = variant("warned.zip", m -> m.replace("\"diagnostics\": []",
                "\"diagnostics\": [{\"severity\": \"warning\", \"kind\": \"x\", \"message\": \"loud\"}]"), Map.of());
        assertEquals(1, Krautrecker.read(warned).warnings().size());
    }

    @Test
    void refusesAZipWithoutTheDriverOrWithOtherBytes() throws Exception {
        Path none = variant("none.zip", m -> m, Map.of("driver.bin", new byte[0]));
        assertTrue(assertThrows(Sfx.Failure.class, () -> Krautrecker.read(none)).messages().get(0).contains("driver.bin"));
        Path shorter = variant("short.zip", m -> m, Map.of("song.bin", new byte[100]));
        assertTrue(assertThrows(Sfx.Failure.class, () -> Krautrecker.read(shorter)).messages().get(0)
                .contains("song.bin is not what manifest.json says"));
    }

    @Test
    void theEffectsGoAfterEverySongAndTheSongsShareTheirDriver() throws Exception {
        Krautrecker.Song a = Krautrecker.read(ZIP);
        Krautrecker.Song b = new Krautrecker.Song("b.zip", "B", a.driver(), a.parts(), a.directory(), 20, 0x7000, 0xC000, 1, List.of());
        Krautrecker.Layout l = Krautrecker.layout(List.of(a, b));
        assertEquals(0x7000, l.sfxSamples());
        assertEquals(20, l.sfxEntry());
        assertEquals(0xC000, l.end());
        assertEquals(1, l.effectVoices());
        assertEquals("b.zip", l.narrowest());
        byte[] other = a.driver().clone();
        other[0] ^= 1;
        Krautrecker.Song c = new Krautrecker.Song("c.zip", "C", other, a.parts(), a.directory(), 13, 0x7000, 0xC000, 2, List.of());
        assertTrue(assertThrows(Sfx.Failure.class, () -> Krautrecker.layout(List.of(a, c))).messages().get(0)
                .contains("driver.bin differs"));
    }

    @Test
    void theEffectsMustFitTheRoomAndTheVoicesTheSongsLeave() throws Exception {
        Path json = tmp.resolve("sfx.json");
        Files.writeString(json, """
                { "voices": 3, "sounds": [ { "id": "gem", "priority": 1, "samples": [
                    { "file": "%s", "active": true, "rate": 22000, "treble": 0, "gain": 0, "trim": true, "volume": 90 } ] } ] }
                """.formatted(Path.of("examples/steinschlag/assets/sfx/gem.wav").toAbsolutePath().toString().replace("\\", "/")));
        Sfx.Room room = new Sfx.Room(0xF000, 0xF100, 2, 2, "music_bank", "after the songs");
        List<String> m = assertThrows(Sfx.Failure.class, () -> Sfx.build(json, "sfx", tmp.resolve("gen"), room)).messages();
        assertTrue(m.stream().anyMatch(x -> x.contains("the effects take 3 voices; after the songs leaves 2")), m.toString());
        assertTrue(m.stream().anyMatch(x -> x.contains("the audio RAM has 256 after the songs")), m.toString());
        Files.writeString(json, Files.readString(json).replace("\"voices\": 3", "\"voices\": 2"));
        Sfx.build(json, "sfx", tmp.resolve("gen"), new Sfx.Room(0x6000, 0xF000, 51, 2, "music_bank", "after the songs"));
        String c = Files.readString(tmp.resolve("gen/sfx.c"));
        assertTrue(c.contains("extern const sdevkit_music_bank music_bank;") && c.contains("sfx_brr_size, &music_bank\n};"), c);
    }

    @Test
    void writesTheBankWithASongPerZipAndNothingForAFile() throws Exception {
        Krautrecker.Song s = Krautrecker.read(ZIP);
        Krautrecker.Layout l = Krautrecker.layout(List.of(s));
        List<Krautrecker.Song> songs = new ArrayList<>(Arrays.asList(s, null));
        String c = Krautrecker.source(List.of("assets/sprite_run.zip", "assets/title.ogg"), songs, l);
        assertTrue(c.contains("static const uint8_t music_driver[1323]"), c.substring(0, 200));
        assertTrue(c.contains("{ 0x0800, 9549, music_0_0 }"), "the song at $0800");
        assertTrue(c.contains("{ 3, music_0_parts, 0x2E00 },"), "three parts, the directory at $2E00");
        assertTrue(c.contains("{ 0, 0, 0 },     /* assets/title.ogg: played on the desktop */"));
        assertTrue(c.contains("2, music_songs, music_driver, 1323, 0x66F8, 13\n};"), "the effects after the song");
        String none = Krautrecker.source(List.of("assets/title.ogg"), Arrays.asList((Krautrecker.Song) null), null);
        assertTrue(none.contains("1, music_songs, 0, 0, 0, 0\n};") && !none.contains("music_driver"), none);
    }

    /** The check's zip with its manifest changed and files replaced (an empty array leaves a file out). */
    private Path variant(String name, UnaryOperator<String> manifest, Map<String, byte[]> replace) throws IOException {
        Map<String, byte[]> files = new LinkedHashMap<>();
        try (InputStream in = Files.newInputStream(ZIP); ZipInputStream z = new ZipInputStream(in)) {
            for (ZipEntry e = z.getNextEntry(); e != null; e = z.getNextEntry()) {
                files.put(e.getName(), z.readAllBytes());
            }
        }
        String m = new String(files.get("manifest.json"), StandardCharsets.UTF_8);
        files.put("manifest.json", manifest.apply(m).getBytes(StandardCharsets.UTF_8));
        files.putAll(replace);
        Path out = tmp.resolve(name);
        try (OutputStream o = Files.newOutputStream(out); ZipOutputStream z = new ZipOutputStream(o)) {
            for (Map.Entry<String, byte[]> f : files.entrySet()) {
                if (f.getValue().length == 0) {
                    continue;
                }
                z.putNextEntry(new ZipEntry(f.getKey()));
                z.write(f.getValue());
                z.closeEntry();
            }
        }
        return out;
    }
}
