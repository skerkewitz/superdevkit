import java.nio.file.Path;
import java.util.List;
import java.util.Locale;
import superdevkit.project.Kit;
import superdevkit.project.Project;

/**
 * {@code Read superdevkit.toml VERSION [INSTALLATION]}: the Java side of the gate studioProjectDiff
 * (server/studio.gradle.kts), started as a source file on the command's classes; {@code examples/read.rs} is
 * the Rust side. It reads the project file's folder as the command does and prints all it read, or the
 * message; then the kit the project builds with, with INSTALLATION as the folder of the command (the launcher's
 * dampf.include in it), and the programs found there. VERSION must be the command's. It goes with the gate when
 * the command is Rust.
 */
public final class Read {
    private Read() {
    }

    public static void main(String[] args) throws Exception {
        if (args.length < 2 || args.length > 3) {
            System.out.println("usage: read superdevkit.toml VERSION [INSTALLATION]");
            System.exit(2);
        }
        if (!args[1].equals(dampf.Main.version())) {
            System.out.println("the gate's version " + args[1] + " is not the command's " + dampf.Main.version());
            System.exit(2);
        }
        Path installation = args.length == 3 ? Path.of(args[2]) : null;
        if (installation != null) {
            System.setProperty("dampf.include", installation.resolve("include").toString());
        }
        Project p;
        try {
            p = Project.read(Path.of(args[0]).getParent());
        } catch (Project.Error e) {
            System.out.println("error: " + e.getMessage());
            System.exit(1);
            return;
        }
        System.out.println("name: " + p.name());
        System.out.println("superdevkit: " + p.version());
        System.out.println("kit: " + p.kit());
        System.out.println("compiler: " + p.compiler());
        System.out.println("sram: " + p.sram());
        System.out.println("sources: " + p.sources());
        System.out.println("include: " + p.include());
        for (Project.Graphic g : p.graphics()) {
            System.out.println("graphic: " + g.mode().name().toLowerCase(Locale.ROOT) + " " + g.png() + " " + g.name() + " "
                    + g.first() + " " + g.sprite());
        }
        for (Project.LevelFile m : p.maps()) {
            System.out.println("map: " + m.file() + " " + m.name());
        }
        System.out.println("assets: " + p.assets());
        System.out.println("sfx: " + p.sfx());
        for (Project.Track t : p.music()) {
            System.out.println("music: " + t.file() + " " + t.name() + " " + t.krautrecker());
        }
        System.out.println("before: " + p.before());
        for (String target : List.of("snes", "linux", "win64", "web")) {
            System.out.println("defines " + target + ": " + p.definesFor(target));
        }
        System.out.println("include dirs: " + p.includeDirs());
        System.out.println("generates: " + p.generates());
        Kit k;
        try {
            k = Kit.of(p);
        } catch (Project.Error e) {
            System.out.println("kit error: " + e.getMessage());
            return;
        }
        System.out.println("kit home: " + k.home());
        System.out.println("dampf include: " + k.dampfInclude());
        for (String program : List.of("dampfr", "game", "studio")) {
            try {
                Path found = switch (program) {
                    case "dampfr" -> k.dampfr();
                    case "game" -> k.game();
                    default -> k.studio();
                };
                System.out.println(program + ": " + found);
            } catch (superdevkit.project.Build.Failure e) {
                System.out.println(program + ": " + e.getMessage());
            }
        }
    }
}
