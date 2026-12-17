package superdevkit.project;

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;

/**
 * The superdevkit folder a project builds with (ADR-6F3CJZBY and ADR-6F60Z9QJ): the one its
 * superdevkit.toml names with {@code kit} (working on the kit and a game at once; the kit's own
 * examples name the repository), else the installation this command runs from, whose version
 * must be the one {@code superdevkit} asks for. A kit folder has the library (lib/) and dampf's
 * headers (include/ in an installation, compiler/dampf/src/main/resources/dampf/include in the
 * repository).
 */
public record Kit(Path home) {
    /** The installation this command runs from: the launcher sets dampf.include to its include/. */
    public static Path installation() {
        String inc = System.getProperty("dampf.include");
        return inc == null ? null : Path.of(inc).toAbsolutePath().normalize().getParent();
    }

    public static Kit of(Project p) throws Project.Error {
        Path home;
        if (p.kit() != null) {
            home = p.dir().resolve(p.kit()).toAbsolutePath().normalize();
        } else {
            home = installation();
            if (home == null) {
                throw new Project.Error("this superdevkit does not know its folder (run the installed command, bin/superdevkit), "
                        + "or name a kit in " + Project.FILE + ": kit = \"path\"");
            }
            String mine = dampf.Main.version();
            String want = p.version();
            boolean ok = want.split("\\.").length == 2 ? Project.major(mine).equals(want) : mine.equals(want);
            if (!ok) {
                throw new Project.Error("the project needs superdevkit " + want + ", this is " + mine
                        + " (" + home + "); install that version, or name a kit folder in " + Project.FILE + ": kit = \"path\"");
            }
        }
        Kit k = new Kit(home);
        if (!Files.isRegularFile(k.lib().resolve("include/sdevkit/snes.h"))) {
            throw new Project.Error("no superdevkit at " + home + " (its lib/include/sdevkit/snes.h is missing)");
        }
        checkInstalledFrom(home, installation());
        return k;
    }

    /**
     * An installed command that builds with a repository must be built from that repository's
     * sources as they are: one installed before the last changes would compile with an older dampf
     * and an older build than its library and examples need, and fail on them with errors that
     * name the game's code. Its stamp says what it was built from (SourceStamp); an installation
     * without one, and a kit folder that is no repository (an installation, a release), are not
     * checked.
     */
    static void checkInstalledFrom(Path home, Path installation) throws Project.Error {
        if (installation == null || !SourceStamp.isRepository(home)) {
            return;
        }
        Path stamp = installation.resolve(SourceStamp.FILE);
        if (!Files.isRegularFile(stamp)) {
            return;
        }
        try {
            if (!Files.readString(stamp).strip().equals(SourceStamp.of(home))) {
                throw new Project.Error("this superdevkit (" + installation + ") was installed from other sources than the kit "
                        + "it builds with (" + home + "): run ./gradlew installDist in " + home);
            }
        } catch (java.io.IOException e) {
            throw new Project.Error("cannot read the sources of " + home + ": " + e.getMessage());
        }
    }

    public Path lib() {
        return home.resolve("lib");
    }

    /**
     * dampfr, for a project with compiler = "dampfr" (ADR-6HB5FPXW): the one of the installation this
     * command runs from (bin/), else, in a repository of the kit, the one Cargo built; dampfr.exe on Windows.
     */
    public Path dampfr() throws Build.Failure {
        return dampfr(installation(), System.getProperty("os.name"));
    }

    Path dampfr(Path installation, String system) throws Build.Failure {
        return program("dampfr", "compiler/dampfr/target/release", installation, system);
    }

    /**
     * superdevkit-game, the studio's asset compiler (ADR-6HCWVW94), for a project with [assets]: where
     * {@link #dampfr()} looks, with server/target/release in a repository of the kit.
     */
    public Path game() throws Build.Failure {
        return game(installation(), System.getProperty("os.name"));
    }

    Path game(Path installation, String system) throws Build.Failure {
        return program("superdevkit-game", "server/target/release", installation, system);
    }

    /**
     * superdevkit-studio, the studio's server (ADR-6HEFQG2N), which {@code superdevkit studio} starts: where
     * {@link #game()} looks.
     */
    public Path studio() throws Build.Failure {
        return studio(installation(), System.getProperty("os.name"));
    }

    Path studio(Path installation, String system) throws Build.Failure {
        return program("superdevkit-studio", "server/target/release", installation, system);
    }

    /** A program Cargo builds: in the installation's bin/, else in the repository's {@code built}; NAME.exe on Windows. */
    private Path program(String name, String built, Path installation, String system) throws Build.Failure {
        String program = system.toLowerCase(Locale.ROOT).startsWith("windows") ? name + ".exe" : name;
        List<Path> places = new ArrayList<>();
        if (installation != null) {
            places.add(installation.resolve("bin").resolve(program));
        }
        if (SourceStamp.isRepository(home)) {
            places.add(home.resolve(built).resolve(program));
        }
        for (Path p : places) {
            if (Files.isRegularFile(p)) {
                return p;
            }
        }
        throw new Build.Failure("no " + name + (places.isEmpty() ? "" : " at " + String.join(" or ", places.stream().map(Path::toString).toList()))
                + ": it is built with Cargo (./gradlew installDist in the kit's repository, with Rust installed)");
    }

    /** dampf's headers (stdint.h, string.h, dampf.h), which the desktop compilers get too. */
    public Path dampfInclude() {
        Path installed = home.resolve("include");
        return Files.isRegularFile(installed.resolve("stdint.h")) ? installed
                : home.resolve("compiler/dampf/src/main/resources/dampf/include");
    }
}
