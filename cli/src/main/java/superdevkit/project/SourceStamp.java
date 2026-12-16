package superdevkit.project;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.util.ArrayList;
import java.util.HexFormat;
import java.util.List;
import java.util.stream.Stream;

/**
 * What an installation was built from: the SHA-256 of the sources that go into its jars (dampf's and
 * the command's, with the Gradle files) and its programs (dampfr, superdevkit-game), each file as its path in the repository and its bytes, in
 * the order of the paths. {@code ./gradlew installDist} writes it into the installation as {@code
 * sources.stamp} (cli/build.gradle.kts); {@link Kit#of} compares it with the repository a project
 * builds with, so an installed command older than the kit's sources says so at once, instead of
 * failing later on what the library or an example needs of it.
 */
public final class SourceStamp {
    private SourceStamp() {
    }

    /** The installation's file. */
    public static final String FILE = "sources.stamp";

    /** The files and folders of a repository whose sources the stamp covers. */
    static final List<String> SOURCES = List.of("build.gradle.kts", "settings.gradle.kts", "cli/build.gradle.kts",
            "compiler/dampf/build.gradle.kts", "cli/src/main", "compiler/dampf/src/main", "compiler/dampfr",
            "server/Cargo.lock", "server/game", "server/json", "server/map");
    /** What Cargo builds into, not a source. */
    private static final String CARGO_TARGET = "compiler/dampfr/target/";

    /** Whether {@code home} is a repository of the kit, whose sources an installation is built from. */
    public static boolean isRepository(Path home) {
        return Files.isDirectory(home.resolve("compiler/dampf/src/main")) && Files.isDirectory(home.resolve("cli/src/main"));
    }

    /** The stamp of the repository at {@code home}. */
    public static String of(Path home) throws IOException {
        List<String> files = new ArrayList<>();
        for (String s : SOURCES) {
            Path p = home.resolve(s);
            if (Files.isRegularFile(p)) {
                files.add(s);
            } else if (Files.isDirectory(p)) {
                try (Stream<Path> walk = Files.walk(p)) {
                    walk.filter(Files::isRegularFile).map(f -> home.relativize(f).toString().replace('\\', '/'))
                            .filter(f -> !f.startsWith(CARGO_TARGET)).forEach(files::add);
                }
            }
        }
        files.sort(null);
        MessageDigest sha;
        try {
            sha = MessageDigest.getInstance("SHA-256");
        } catch (NoSuchAlgorithmException e) {
            throw new IllegalStateException(e);
        }
        for (String f : files) {
            byte[] bytes = Files.readAllBytes(home.resolve(f));
            sha.update(f.getBytes(StandardCharsets.UTF_8));
            sha.update((byte) 0);
            sha.update(Long.toString(bytes.length).getBytes(StandardCharsets.UTF_8));
            sha.update((byte) 0);
            sha.update(bytes);
        }
        return HexFormat.of().formatHex(sha.digest());
    }

    /** {@code SourceStamp <repository> <file>}: writes the repository's stamp into the file (Gradle's sourceStamp task). */
    public static void main(String[] args) throws IOException {
        Path out = Path.of(args[1]);
        Files.createDirectories(out.toAbsolutePath().getParent());
        Files.writeString(out, of(Path.of(args[0])) + "\n", StandardCharsets.UTF_8);
    }
}
