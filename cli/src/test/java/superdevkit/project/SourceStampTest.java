package superdevkit.project;

import static org.junit.jupiter.api.Assertions.assertDoesNotThrow;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.nio.file.Files;
import java.nio.file.Path;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

/**
 * An installed superdevkit says when it was installed from other sources than the repository a
 * project builds with (SourceStamp, Kit.checkInstalledFrom): an installation of last week's develop
 * would otherwise compile today's examples with last week's dampf.
 */
class SourceStampTest {
    @TempDir
    Path tmp;

    private Path repository() throws Exception {
        Path home = tmp.resolve("kit");
        Files.createDirectories(home.resolve("compiler/dampf/src/main/java/dampf"));
        Files.createDirectories(home.resolve("cli/src/main/java/superdevkit"));
        Files.writeString(home.resolve("compiler/dampf/src/main/java/dampf/Main.java"), "class Main {}\n");
        Files.writeString(home.resolve("cli/src/main/java/superdevkit/Main.java"), "class Main {}\n");
        Files.writeString(home.resolve("build.gradle.kts"), "version = \"0.10.1\"\n");
        Files.createDirectories(home.resolve("lib"));
        Files.writeString(home.resolve("lib/snes.c"), "int x;\n");
        return home;
    }

    private Path installation(Path home) throws Exception {
        Path inst = Files.createDirectories(home.resolve("build/install/superdevkit"));
        SourceStamp.main(new String[] { home.toString(), inst.resolve(SourceStamp.FILE).toString() });
        return inst;
    }

    @Test
    void anInstallationOfTheSourcesAsTheyAreBuilds() throws Exception {
        Path home = repository();
        Path inst = installation(home);
        assertDoesNotThrow(() -> Kit.checkInstalledFrom(home, inst));
        Files.writeString(home.resolve("lib/snes.c"), "int y;\n");
        assertDoesNotThrow(() -> Kit.checkInstalledFrom(home, inst), "lib/ is read from the kit as it is, not installed");
    }

    @Test
    void aChangedSourceStopsTheBuild() throws Exception {
        Path home = repository();
        Path inst = installation(home);
        String before = SourceStamp.of(home);
        Files.writeString(home.resolve("compiler/dampf/src/main/java/dampf/Main.java"), "class Main { int x; }\n");
        assertNotEquals(before, SourceStamp.of(home));
        Project.Error e = assertThrows(Project.Error.class, () -> Kit.checkInstalledFrom(home, inst));
        assertTrue(e.getMessage().contains("run ./gradlew installDist in " + home), e.getMessage());
        Files.writeString(home.resolve("cli/src/main/java/superdevkit/New.java"), "class New {}\n");
        assertThrows(Project.Error.class, () -> Kit.checkInstalledFrom(home, installation(tmp.resolve("other"))),
                "an installation of another repository");
    }

    @Test
    void releasesAndInstallationsWithoutAStampAreNotChecked() throws Exception {
        Path home = repository();
        Path inst = Files.createDirectories(home.resolve("build/install/superdevkit"));
        assertDoesNotThrow(() -> Kit.checkInstalledFrom(home, inst), "installed before stamps existed");
        Path release = Files.createDirectories(tmp.resolve("release/lib"));
        Files.writeString(inst.resolve(SourceStamp.FILE), "0\n");
        assertDoesNotThrow(() -> Kit.checkInstalledFrom(release.getParent(), inst), "a kit folder that is no repository");
        assertDoesNotThrow(() -> Kit.checkInstalledFrom(home, null), "not an installed command (the tests, Gradle)");
    }

    @Test
    void theStampIsTheSameWhereverTheRepositoryIs() throws Exception {
        Path a = repository();
        Path b = tmp.resolve("copy");
        try (var walk = Files.walk(a)) {
            for (Path p : walk.toList()) {
                Path q = b.resolve(a.relativize(p).toString());
                if (Files.isDirectory(p)) {
                    Files.createDirectories(q);
                } else {
                    Files.copy(p, q);
                }
            }
        }
        assertEquals(SourceStamp.of(a), SourceStamp.of(b));
    }
}
