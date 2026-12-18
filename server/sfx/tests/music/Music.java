import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.Objects;
import superdevkit.sfx.Krautrecker;
import superdevkit.sfx.Sfx;

/**
 * {@code Music TRACK... out_dir}: the Java side of the gate studioMusicDiff (server/studio.gradle.kts), started
 * as a source file on the command's classes; {@code examples/music.rs} is the Rust side. It reads the tracks
 * that are zips as songs of Krautrecker's, as Build's music step does, prints their warnings and sizes and
 * where the effects go, and writes {@code out_dir/music.c}; on an error it prints each message after
 * "error: " and ends with 1. It goes with the gate when the command is Rust.
 */
public final class Music {
    private Music() {
    }

    public static void main(String[] args) throws Exception {
        if (args.length < 2) {
            System.out.println("usage: music TRACK... out_dir");
            System.exit(2);
        }
        List<String> files = List.of(args).subList(0, args.length - 1);
        List<Krautrecker.Song> songs = new ArrayList<>();
        Krautrecker.Layout layout = null;
        try {
            for (String f : files) {
                songs.add(f.toLowerCase(Locale.ROOT).endsWith(".zip") ? Krautrecker.read(Path.of(f)) : null);
            }
            List<Krautrecker.Song> zips = songs.stream().filter(Objects::nonNull).toList();
            if (!zips.isEmpty()) {
                layout = Krautrecker.layout(zips);
                for (Krautrecker.Song s : zips) {
                    s.warnings().forEach(w -> System.out.println("    " + w));
                    System.out.println(String.format(Locale.ROOT, "    %s: \"%s\", %d bytes from $0800 on", s.file(), s.title(),
                            s.parts().stream().mapToInt(x -> x.bytes().length).sum()));
                }
                System.out.println(String.format(Locale.ROOT,
                        "effects: samples from $%04X, entries from %d, up to $%04X, %d voices; %s leaves the least",
                        layout.sfxSamples(), layout.sfxEntry(), layout.end(), layout.effectVoices(), layout.narrowest()));
            }
        } catch (Sfx.Failure e) {
            e.messages().forEach(m -> System.out.println("error: " + m));
            System.exit(1);
        }
        Path out = Path.of(args[args.length - 1]);
        Files.createDirectories(out);
        Files.writeString(out.resolve("music.c"), Krautrecker.source(files, songs, layout));
    }
}
