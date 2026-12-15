package superdevkit.sfx;

import java.io.IOException;
import java.io.InputStream;
import java.math.BigDecimal;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.zip.ZipEntry;
import java.util.zip.ZipInputStream;
import superdevkit.Json;

/**
 * Songs exported by Krautrecker (ADR-6FYT4Z4T, ADR-6G3HKN6P): reads the zips of {@code [sound]
 * music}, checks them against the port interface the kit speaks and against each other, places the
 * sound effects after every song, and writes the C of {@code music_bank}.
 *
 * <p>A zip holds {@code manifest.json} (the versions, the audio RAM's layout, the voices) and the
 * driver, the song, its sample directory and its samples as the bytes for the audio RAM. The kit
 * takes the driver through the SPC700's boot code and the rest through the driver's loader, so it
 * compiles no song itself. The preview's WAVs and the {@code .spc} are not read.
 */
public final class Krautrecker {
    private Krautrecker() {
    }

    /** The port interface of Krautrecker's driver the kit's library speaks (lib/sound/sfx_voices.h). */
    public static final int PORT_INTERFACE = 1;
    static final int DRIVER = 0x0200;
    static final int SONG = 0x0800;
    /** No object of dampf is larger than a ROM bank's 32 KB. */
    static final int PART = 32 * 1024;

    /** Bytes for the audio RAM at an address. */
    public record Part(int address, byte[] bytes) {}

    /**
     * A song as its zip gives it: the driver, the parts in the order of their addresses (the song,
     * its directory, its samples), the directory's address and first free entry, the free range up
     * to the echo buffer, how many of the top voices it leaves to the effects, and its warnings.
     */
    public record Song(String file, String title, byte[] driver, List<Part> parts, int directory, int firstFree,
                       int free, int freeEnd, int effectVoices, List<String> warnings) {}

    /** Where the effects go in a game with these songs: after every song's samples and entries. */
    public record Layout(int sfxSamples, int sfxEntry, int end, int effectVoices, String narrowest) {}

    /** Reads and checks a zip. */
    public static Song read(Path zip) throws Sfx.Failure, IOException {
        String where = zip.toString();
        Map<String, byte[]> files = new HashMap<>();
        try (InputStream in = Files.newInputStream(zip); ZipInputStream z = new ZipInputStream(in)) {
            for (ZipEntry e = z.getNextEntry(); e != null; e = z.getNextEntry()) {
                String n = e.getName();
                if (n.endsWith(".json") || n.endsWith(".bin")) {
                    files.put(n, z.readAllBytes());
                }
            }
        } catch (java.util.zip.ZipException e) {
            throw fail(where + ": not a zip (" + e.getMessage() + ")");
        }
        byte[] m = files.get("manifest.json");
        if (m == null) {
            throw fail(where + ": no manifest.json; is it a song exported by Krautrecker (Export for SNES)?");
        }
        Json.Value manifest;
        try {
            manifest = Json.parse(new String(m, StandardCharsets.UTF_8));
        } catch (Json.SyntaxError e) {
            throw fail(where + ": manifest.json: " + e.getMessage());
        }
        String title = text(manifest, "title", where);
        int port = number(manifest, "portInterface", where);
        if (port != PORT_INTERFACE) {
            throw fail(where + ": exported for port interface " + port + " of Krautrecker's driver; this kit speaks "
                    + PORT_INTERFACE + " (Krautrecker 0.4.0)");
        }
        List<String> errors = new ArrayList<>();
        List<String> warnings = new ArrayList<>();
        for (Json.Value d : member(manifest, "diagnostics", where).array()) {
            String line = where + ": Krautrecker: " + text(d, "message", where);
            (text(d, "severity", where).equals("error") ? errors : warnings).add(line);
        }
        if (!errors.isEmpty()) {
            throw new Sfx.Failure(errors);
        }
        Json.Value aram = member(manifest, "aram", where);
        byte[] driver = part(files, member(aram, "driver", where), where, DRIVER);
        Json.Value dir = member(aram, "directory", where);
        int directory = number(dir, "address", where);
        int firstFree = number(dir, "firstFree", where);
        if ((directory & 0xFF) != 0 || firstFree > 64) {
            throw fail(where + ": the sample directory at $" + hex(directory) + " with " + firstFree
                    + " entries is not a page of at most 64");
        }
        List<Part> parts = new ArrayList<>();
        parts.add(new Part(SONG, part(files, member(aram, "song", where), where, SONG)));
        parts.add(new Part(directory, part(files, dir, where, directory)));
        Json.Value samples = member(aram, "samples", where);
        int at = number(samples, "address", where);
        byte[] all = part(files, samples, where, at);
        for (int k = 0; k < all.length; k += PART) {
            parts.add(new Part(at + k, Arrays.copyOfRange(all, k, Math.min(all.length, k + PART))));
        }
        int end = SONG;
        for (Part p : parts) {
            if (p.address() < end) {
                throw fail(where + ": its parts overlap at $" + hex(p.address()));
            }
            end = p.address() + p.bytes().length;
        }
        Json.Value free = member(aram, "free", where);
        int freeFrom = number(free, "address", where);
        int freeEnd = freeFrom + number(free, "bytes", where);
        if (freeFrom < end || freeEnd > 0x10000) {
            throw fail(where + ": its free range $" + hex(freeFrom) + "-$" + hex(freeEnd) + " is not after its samples");
        }
        List<Json.Value> effects = member(member(manifest, "voices", where), "effects", where).array();
        int top = 0;
        while (top < 8 && contains(effects, 7 - top)) {
            top++;
        }
        return new Song(where, title, driver, List.copyOf(parts), directory, firstFree, freeFrom, freeEnd, top,
                List.copyOf(warnings));
    }

    /**
     * The effects' place in a game with these songs: their samples after the samples of every song,
     * their entries after the entries of every song, up to the narrowest free range; a game's songs
     * must all bring the same driver.
     */
    public static Layout layout(List<Song> songs) throws Sfx.Failure {
        Song first = songs.get(0);
        int samples = 0;
        int entry = 0;
        int end = 0x10000;
        int voices = 8;
        String narrowest = first.file();
        for (Song s : songs) {
            if (!Arrays.equals(s.driver(), first.driver())) {
                throw fail(s.file() + ": its driver.bin differs from " + first.file()
                        + "'s; export the game's songs with the same Krautrecker");
            }
            samples = Math.max(samples, s.free());
            entry = Math.max(entry, s.firstFree());
            if (s.freeEnd() < end) {
                end = s.freeEnd();
                narrowest = s.file();
            }
            voices = Math.min(voices, s.effectVoices());
        }
        return new Layout(samples, entry, end, voices, narrowest);
    }

    /**
     * build/gen/music.c: {@code music_bank} for sdevkit_music_init, with a song per zip and nothing
     * for the other tracks (null entries), which the desktop plays from their files.
     */
    public static String source(List<String> files, List<Song> songs, Layout layout) {
        StringBuilder b = new StringBuilder("/* Generated by superdevkit build from superdevkit.toml's [sound] music. Do not edit. */\n"
                + "#include \"music.h\"\n\n");
        Song any = songs.stream().filter(java.util.Objects::nonNull).findFirst().orElse(null);
        if (any != null) {
            bytes(b, "music_driver", any.driver());
        }
        List<String> entries = new ArrayList<>();
        for (int t = 0; t < songs.size(); t++) {
            Song s = songs.get(t);
            if (s == null) {
                entries.add("    { 0, 0, 0 },     /* " + comment(files.get(t)) + ": played on the desktop */");
                continue;
            }
            b.append("/* ").append(comment(files.get(t))).append(": ").append(comment(s.title())).append(" */\n");
            List<String> parts = new ArrayList<>();
            for (int k = 0; k < s.parts().size(); k++) {
                Part p = s.parts().get(k);
                String name = "music_" + t + "_" + k;
                bytes(b, name, p.bytes());
                parts.add(String.format(Locale.ROOT, "    { 0x%04X, %d, %s }", p.address(), p.bytes().length, name));
            }
            b.append("static const sdevkit_music_part music_").append(t).append("_parts[").append(parts.size())
                    .append("] = {\n").append(String.join(",\n", parts)).append("\n};\n\n");
            entries.add(String.format(Locale.ROOT, "    { %d, music_%d_parts, 0x%04X },", s.parts().size(), t, s.directory()));
        }
        b.append("static const sdevkit_music_song music_songs[").append(songs.size()).append("] = {\n")
                .append(String.join("\n", entries)).append("\n};\n\n");
        b.append("const sdevkit_music_bank music_bank = {\n    ").append(songs.size()).append(", music_songs, ");
        if (any == null) {
            b.append("0, 0, 0, 0\n};\n");
        } else {
            b.append("music_driver, ").append(any.driver().length)
                    .append(String.format(Locale.ROOT, ", 0x%04X, %d\n};\n", layout.sfxSamples(), layout.sfxEntry()));
        }
        return b.toString();
    }

    private static void bytes(StringBuilder b, String name, byte[] data) {
        b.append("static const uint8_t ").append(name).append('[').append(data.length).append("] = {");
        for (int k = 0; k < data.length; k++) {
            b.append(k % 18 == 0 ? "\n    " : " ").append(String.format(Locale.ROOT, "0x%02X,", data[k] & 0xFF));
        }
        b.append("\n};\n\n");
    }

    private static String comment(String s) {
        return s.replace("*/", "* /");
    }

    private static boolean contains(List<Json.Value> voices, int v) {
        for (Json.Value x : voices) {
            if (x.v() instanceof BigDecimal d && d.intValue() == v) {
                return true;
            }
        }
        return false;
    }

    /** A file of the zip that the manifest names, with its address and size as the manifest says. */
    private static byte[] part(Map<String, byte[]> files, Json.Value entry, String where, int address) throws Sfx.Failure {
        String name = text(entry, "file", where);
        byte[] data = files.get(name);
        if (data == null) {
            throw fail(where + ": no " + name + "; Krautrecker exports a song its driver cannot play without it");
        }
        if (number(entry, "address", where) != address || number(entry, "bytes", where) != data.length) {
            throw fail(where + ": " + name + " is not what manifest.json says (at $" + hex(address) + ", " + data.length
                    + " bytes)");
        }
        if (address + data.length > 0x10000) {
            throw fail(where + ": " + name + " runs past the audio RAM");
        }
        return data;
    }

    private static Json.Value member(Json.Value o, String key, String where) throws Sfx.Failure {
        Json.Value v = o.isObject() ? o.object().get(key) : null;
        if (v == null) {
            throw fail(where + ": manifest.json, line " + o.line() + ": no \"" + key + "\"");
        }
        return v;
    }

    private static int number(Json.Value o, String key, String where) throws Sfx.Failure {
        Json.Value v = member(o, key, where);
        if (!(v.v() instanceof BigDecimal d)) {
            throw fail(where + ": manifest.json, line " + v.line() + ": \"" + key + "\" is not a number");
        }
        return d.intValueExact();
    }

    private static String text(Json.Value o, String key, String where) throws Sfx.Failure {
        Json.Value v = member(o, key, where);
        if (!(v.v() instanceof String s)) {
            throw fail(where + ": manifest.json, line " + v.line() + ": \"" + key + "\" is not a string");
        }
        return s;
    }

    private static String hex(int v) {
        return String.format(Locale.ROOT, "%04X", v);
    }

    private static Sfx.Failure fail(String message) {
        return new Sfx.Failure(List.of(message));
    }
}
