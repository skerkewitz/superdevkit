package superdevkit.project;

import dampf.Compiler;
import dampf.ConfigFile;
import dampf.frontend.SystemHeaders;
import java.io.IOException;
import java.io.PrintStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import superdevkit.gfx.Png2Snes;
import superdevkit.map.MapToC;
import superdevkit.sfx.Krautrecker;
import superdevkit.sfx.Sfx;

/**
 * What {@code superdevkit build <target>} does for a project, as a list of steps (ADR-6F3CJZBY):
 * {@code --plan} prints them, {@code --dry-run} checks that what each needs is there, and a build
 * runs them, printing each with {@code --verbose}. No step runs a shell: the converters and dampf
 * run in this Java, the desktop's C compiler is called directly, one call per file and one to link.
 *
 * <p>The targets: {@code snes} (build/snes/NAME.sfc, with dampf and the kit's lib/snes),
 * {@code linux} and {@code win64} (Desktop), {@code web} (Web). Every build converts the assets into build/gen first
 * and writes build/compile_commands.json for editors: the game's files as dampf sees them.
 */
public final class Build {
    /** One thing the build does: a line for the plan, the files it needs, and the work. */
    public record Step(String tool, String line, List<Path> needs, Work work) {}

    /** The work of a step. */
    public interface Work {
        void run(PrintStream out) throws Exception;
    }

    /** A step that failed: its message is what the user reads. */
    public static final class Failure extends Exception {
        public Failure(String message) {
            super(message);
        }
    }

    public static final List<String> TARGETS = List.of("snes", "linux", "win64", "web");

    private Build() {
    }

    /** The steps of building {@code target}. */
    public static List<Step> plan(Project p, Kit kit, String target, boolean debug) throws Failure, IOException {
        List<Step> steps = new ArrayList<>(assets(p));
        switch (target) {
            case "snes" -> steps.add(dampf(p, kit));
            case "linux", "win64" -> steps.addAll(Desktop.steps(p, kit, target, debug));
            case "web" -> steps.addAll(Web.steps(p, kit, debug));
            default -> throw new Failure("no target '" + target + "' (" + String.join(", ", TARGETS) + ")");
        }
        steps.add(compileCommands(p, kit));
        return steps;
    }

    /**
     * The commands of [build] before, in the project's folder, each through the system's shell. They
     * run before the plan is made, since they may write files the project lists in its sources.
     */
    public static List<Step> before(Project p) {
        List<Step> steps = new ArrayList<>();
        for (String command : p.before()) {
            steps.add(new Step("before", command, List.of(), out -> {
                List<String> shell = Desktop.windows() ? List.of("cmd", "/c", command) : List.of("sh", "-c", command);
                Process pr = new ProcessBuilder(shell).directory(p.dir().toFile()).redirectErrorStream(true).start();
                String log = new String(pr.getInputStream().readAllBytes(), StandardCharsets.UTF_8);
                int status = pr.waitFor();
                if (status != 0) {
                    throw new Failure("'" + command + "' ended with status " + status + (log.isBlank() ? "" : ":\n" + log.strip()));
                }
                if (!log.isBlank()) {
                    out.print(log.indent(4));
                }
            }));
        }
        return steps;
    }

    /** After the commands of [build] before: every source the project names must be there now. */
    public static void requireSources(Project p) throws Failure {
        for (String s : p.sources()) {
            if (!Files.exists(p.path(s))) {
                throw new Failure(Project.FILE + ": sources: no such file or folder: " + p.path(s));
            }
        }
    }

    /**
     * The steps of a plan or dry run with commands before them: the commands first, and nothing of
     * the rest counts as missing, since the commands have not run and may write it.
     */
    public static List<Step> afterBefore(List<Step> before, List<Step> steps) {
        List<Step> all = new ArrayList<>(before);
        for (Step s : steps) {
            all.add(new Step(s.tool(), s.line(), List.of(), s.work()));
        }
        return all;
    }

    /**
     * The conversions: the asset files of [assets] first, as they write the sprite files' sheets, then every
     * picture, every level file, the music and the sound effects, into build/gen.
     */
    public static List<Step> assets(Project p) {
        List<Step> steps = new ArrayList<>();
        Path gen = p.gen();
        if (!p.assets().isEmpty()) {
            steps.add(game(p));
        }
        for (Project.Graphic g : p.graphics()) {
            String mode = g.mode().name().toLowerCase(java.util.Locale.ROOT);
            String first = g.mode() == Png2Snes.Mode.MODE7 ? " " + g.first() : "";
            // a sprite file's sheet is there once the asset compiler has run
            Path needs = p.path(g.sprite() == null ? g.png() : g.sprite());
            steps.add(new Step("png", mode + " " + g.png() + " " + g.name() + " build/gen" + first, List.of(needs),
                    out -> {
                        try {
                            Png2Snes.convert(g.mode(), p.path(g.png()), g.name(), gen, g.first());
                        } catch (superdevkit.gfx.ConvertException e) {
                            throw new Failure(e.getMessage());
                        }
                    }));
        }
        for (Project.LevelFile m : p.maps()) {
            steps.add(new Step("map", m.file() + " " + m.name() + " build/gen", List.of(p.path(m.file())), out -> {
                try {
                    MapToC.convert(p.path(m.file()), m.name(), gen, p.dir());
                } catch (superdevkit.gfx.ConvertException e) {
                    throw new Failure(e.getMessage());
                }
            }));
        }
        if (!p.music().isEmpty()) {
            List<Path> files = p.music().stream().map(t -> p.path(t.file())).toList();
            steps.add(new Step("music", p.music().size() + " tracks: build/gen/music.h, music.c", files, out -> {
                StringBuilder h = new StringBuilder("/* Generated by superdevkit build from superdevkit.toml's [sound] music. Do not edit. */\n"
                        + "#ifndef MUSIC_H\n#define MUSIC_H\n#include \"sdevkit/snes.h\"\n");
                for (int i = 0; i < p.music().size(); i++) {
                    h.append("#define MUSIC_").append(p.music().get(i).name().toUpperCase(java.util.Locale.ROOT)).append(' ')
                            .append(i).append("   /* ").append(p.music().get(i).file()).append(" */\n");
                }
                h.append("#define MUSIC_COUNT ").append(p.music().size()).append("\n\n");
                h.append("/* The music for sdevkit_music_init(&music_bank), in game_init. */\n");
                h.append("extern const sdevkit_music_bank music_bank;\n\n#endif\n");
                List<Krautrecker.Song> songs;
                try {
                    songs = songs(p);
                } catch (Sfx.Failure e) {
                    throw new Failure(String.join("\n", e.messages()));
                }
                List<Krautrecker.Song> zips = songs.stream().filter(java.util.Objects::nonNull).toList();
                Krautrecker.Layout layout = null;
                if (!zips.isEmpty()) {
                    try {
                        layout = Krautrecker.layout(zips);
                    } catch (Sfx.Failure e) {
                        throw new Failure(String.join("\n", e.messages()));
                    }
                    for (Krautrecker.Song s : zips) {
                        s.warnings().forEach(w -> out.println("    " + w));
                        out.println(String.format(java.util.Locale.ROOT, "    %s: \"%s\", %d bytes from $0800 on",
                                rel(p, Path.of(s.file())), s.title(), s.parts().stream().mapToInt(x -> x.bytes().length).sum()));
                    }
                }
                Files.createDirectories(gen);
                superdevkit.AtomicWrite.writeString(gen.resolve("music.h"), h.toString());
                superdevkit.AtomicWrite.writeString(gen.resolve("music.c"),
                        Krautrecker.source(p.music().stream().map(Project.Track::file).toList(), songs, layout));
            }));
        }
        if (p.sfx() != null) {
            steps.add(new Step("sfx", p.sfx() + " sfx build/gen", List.of(p.path(p.sfx())), out -> {
                try {
                    Sfx.Room room = Sfx.Room.ALONE;
                    List<Krautrecker.Song> zips = songs(p).stream().filter(java.util.Objects::nonNull).toList();
                    if (!zips.isEmpty()) {
                        Krautrecker.Layout l = Krautrecker.layout(zips);
                        room = new Sfx.Room(l.sfxSamples(), l.end(), 64 - l.sfxEntry(), l.effectVoices(), "music_bank",
                                "after the songs (" + rel(p, Path.of(l.narrowest())) + " leaves the least)");
                    }
                    Sfx.Report r = Sfx.build(p.path(p.sfx()), "sfx", gen, room);
                    for (String l : r.lines()) {
                        out.println("    " + l);
                    }
                } catch (Sfx.Failure e) {
                    throw new Failure(String.join("\n", e.messages()));
                }
            }));
        }
        return steps;
    }

    /**
     * The asset files of [assets] to build/gen/assets.c and assets.h, by superdevkit-game (ADR-6HCWVW94), a
     * program of the kit like dampfr: it reads the asset files and the level files they spawn actors from.
     * What it prints is the step's report, its errors (status 1) the step's failure.
     */
    static Step game(Project p) {
        List<Path> needs = new ArrayList<>();
        for (String f : p.assets()) {
            needs.add(p.path(f));
        }
        return new Step("game", String.join(" ", p.assets()) + " build/gen/assets.c, assets.h", needs, out -> {
            Path program;
            try {
                program = Kit.of(p).game();
            } catch (Project.Error e) {
                throw new Failure(e.getMessage());
            }
            List<String> cmd = new ArrayList<>(List.of(program.toString(), p.dir().toString(), p.gen().toString()));
            for (String f : p.assets()) {
                cmd.addAll(List.of("--assets", f));
            }
            for (Project.LevelFile m : p.maps()) {
                cmd.addAll(List.of("--level", m.file(), m.name()));
            }
            Kit kit;
            try {
                kit = Kit.of(p);
            } catch (Project.Error e) {
                throw new Failure(e.getMessage());
            }
            cmd.addAll(List.of("--library", kit.lib().resolve("include").toString()));
            for (Path i : p.includeDirs()) {
                cmd.addAll(List.of("--include", i.toString()));
            }
            for (Project.Graphic g : p.graphics()) {
                cmd.addAll(List.of("--graphic", g.name()));
            }
            for (Project.Track t : p.music()) {
                cmd.addAll(List.of("--song", t.name()));
            }
            Process process = new ProcessBuilder(cmd).redirectErrorStream(true).start();
            process.getOutputStream().close();
            String text = new String(process.getInputStream().readAllBytes(), StandardCharsets.UTF_8);
            int status;
            try {
                status = process.waitFor();
            } catch (InterruptedException e) {
                process.destroyForcibly();
                Thread.currentThread().interrupt();
                throw new Failure("interrupted");
            }
            if (status == 0) {
                text.lines().forEach(l -> out.println("    " + l));
            } else if (status == 1) {
                throw new Failure(String.join("\n", text.lines().map(l -> l.startsWith("error: ") ? l.substring(7) : l).toList()));
            } else {
                throw new Failure(program + " ended with status " + status + (text.isBlank() ? "" : ":\n" + text.strip()));
            }
        });
    }

    /** The songs of Krautrecker's among the tracks, read from their zips; null for the other tracks. */
    static List<Krautrecker.Song> songs(Project p) throws Sfx.Failure, IOException {
        List<Krautrecker.Song> songs = new ArrayList<>();
        for (Project.Track t : p.music()) {
            songs.add(t.krautrecker() ? Krautrecker.read(p.path(t.file())) : null);
        }
        return songs;
    }

    /**
     * superdevkit gen: what a build system of the game's own needs from the kit. The conversions into
     * build/gen, and with music its files and their list (music_files.c) in build/gen/music, a folder
     * of its own because a build that compiles build/gen must not take the frontend's list.
     */
    public static List<Step> gen(Project p) {
        List<Step> steps = new ArrayList<>(assets(p));
        if (!p.music().isEmpty()) {
            steps.add(Desktop.music(p, "gen", p.gen().resolve("music").resolve("music_files.c")));
        }
        return steps;
    }

    /** The game's C files: the sources (folders for their .c files) and what the conversions write. */
    public static List<Path> gameSources(Project p) throws Failure, IOException {
        List<Path> files = new ArrayList<>();
        for (String s : p.sources()) {
            if (!p.before().isEmpty() && !Files.exists(p.path(s))) {
                continue;       // a plan or dry run: the commands before the build write it
            }
            try {
                files.addAll(ConfigFile.sources(p.path(s)));
            } catch (ConfigFile.Error e) {
                throw new Failure(Project.FILE + ": sources: " + e.getMessage());
            }
        }
        List<Path> generated = new ArrayList<>();
        for (Project.Graphic g : p.graphics()) {
            generated.add(p.gen().resolve(g.name() + ".c"));
        }
        if (p.sfx() != null) {
            generated.add(p.gen().resolve("sfx.c"));
        }
        if (!p.music().isEmpty()) {
            generated.add(p.gen().resolve("music.c"));
        }
        if (!p.assets().isEmpty()) {
            generated.add(p.gen().resolve("assets.c"));
        }
        // in the order of their names, as dampf takes a folder's files (ConfigFile.sources)
        generated.sort(null);
        files.addAll(generated);
        return files;
    }

    /** The include folders of the game: the kit's API, the game's headers, build/gen. */
    public static List<Path> includes(Project p, Kit kit) {
        List<Path> inc = new ArrayList<>();
        inc.add(kit.lib().resolve("include"));
        inc.addAll(p.includeDirs());
        if (p.generates()) {
            inc.add(p.gen());
        }
        return inc;
    }

    /**
     * dampf's options for the SNES: the game, then the kit's lib/snes as a library, which the defines
     * of [snes] do not reach (ADR-6FEWEE95, ADR-6FKYXP8C), entry main, the save RAM.
     */
    public static Compiler.Options dampfOptions(Project p, Kit kit, Path rom) throws Failure, IOException {
        List<Path> sources = new ArrayList<>(gameSources(p));
        List<Path> library;
        try {
            library = ConfigFile.sources(kit.lib().resolve("snes"));
        } catch (ConfigFile.Error e) {
            throw new Failure(e.getMessage());
        }
        sources.addAll(library);
        return new Compiler.Options(sources, includes(p, kit), p.definesFor("snes"), "main", rom)
                .withBackend(Compiler.Backend.MIR).withSram(p.sram()).withLibrary(library);
    }

    /** What a build of the target writes: the ROM, the program, or the web's page. */
    public static Path output(Project p, String target) {
        return switch (target) {
            case "snes" -> rom(p);
            case "web" -> Web.output(p);
            default -> Desktop.output(p, target);
        };
    }

    public static Path rom(Project p) {
        return p.dir().resolve("build").resolve("snes").resolve(p.name() + ".sfc");
    }

    private static Step dampf(Project p, Kit kit) throws Failure, IOException {
        Path rom = rom(p);
        StringBuilder line = new StringBuilder("build");
        for (Path i : includes(p, kit)) {
            line.append(" -I ").append(rel(p, i));
        }
        for (String d : p.definesFor("snes")) {
            line.append(" -D ").append(d);
        }
        line.append(" --entry main");
        if (p.sram() > 0) {
            line.append(" --sram ").append(p.sram());
        }
        line.append(" -o ").append(rel(p, rom));
        for (String s : p.sources()) {
            line.append(' ').append(s);
        }
        if (p.generates()) {
            line.append(" build/gen/");
        }
        line.append(" --lib ").append(rel(p, kit.lib().resolve("snes"))).append('/');
        List<Path> needs = new ArrayList<>();
        for (String s : p.sources()) {
            needs.add(p.path(s));
        }
        return new Step(p.compiler(), line.toString(), needs, out -> {
            Files.createDirectories(rom.getParent());
            Path args = writeArgs(p, kit, rom);
            if (p.compiler().equals(Project.DAMPFR)) {
                dampfr(kit.dampfr(), args, rom, out);
                return;
            }
            try {
                Compiler.Result r = Compiler.compile(dampfOptions(p, kit, rom));
                r.warnings().forEach(w -> out.println("    " + w));
            } catch (dampf.frontend.CompileError e) {
                throw new Failure(String.join("\n", e.diagnostics().stream().map(Object::toString).toList()));
            }
        });
    }

    /**
     * dampfr as a program of its own (ADR-6HB5FPXW), with the argument file and the headers dampf
     * in this Java has: it writes the files dampf writes. Its warnings are printed as dampf's are,
     * its errors are the step's failure; "wrote ..." and the note on the subset are left out, as
     * they are for dampf here.
     */
    static void dampfr(Path program, Path args, Path rom, PrintStream out) throws Failure, IOException {
        Process process = new ProcessBuilder(program.toString(), "build", "@" + args, "--headers-dir",
                SystemHeaders.directory().toString(), "-o", rom.toString()).redirectErrorStream(true).start();
        process.getOutputStream().close();
        String text = new String(process.getInputStream().readAllBytes(), StandardCharsets.UTF_8);
        int status;
        try {
            status = process.waitFor();
        } catch (InterruptedException e) {
            process.destroyForcibly();
            Thread.currentThread().interrupt();
            throw new Failure("interrupted");
        }
        List<String> lines = text.lines().toList();
        if (status == 0) {
            lines.stream().filter(l -> !l.startsWith("wrote ")).forEach(l -> out.println("    " + l));
        } else if (status == 1) {
            throw new Failure(String.join("\n", lines.stream().filter(l -> !l.equals(SUBSET_NOTE)).toList()));
        } else {
            throw new Failure(program + " ended with status " + status + (text.isBlank() ? "" : ":\n" + text.strip()));
        }
    }

    /** What dampf build and dampfr build print after an error of the C subset. */
    private static final String SUBSET_NOTE = "note: dampf accepts a subset of C: docs/subset.md";

    /**
     * build/snes/NAME.args: what the build compiles, as an argument file for dampf (ADR-6F3CJW9N),
     * so dampf can be called with options of one's own: {@code dampf build @build/snes/NAME.args
     * -o other.sfc --backend naive} (dev/bench_examples.sh does). Absolute paths, in quotes; dampfr
     * builds from it (ADR-6HB5FPXW).
     */
    private static Path writeArgs(Project p, Kit kit, Path rom) throws Failure, IOException {
        Compiler.Options o = dampfOptions(p, kit, rom);
        StringBuilder s = new StringBuilder("# What superdevkit build snes compiles, for dampf (written by every build):\n"
                + "#   dampf build @build/snes/" + p.name() + ".args -o out.sfc [more options]\n");
        for (Path i : o.includeDirs()) {
            s.append("-I ").append(quoted(i)).append('\n');
        }
        for (String d : o.defines()) {
            s.append("-D ").append(d).append('\n');
        }
        s.append("--entry ").append(o.entry()).append('\n');
        if (o.sram() > 0) {
            s.append("--sram ").append(o.sram()).append('\n');
        }
        for (Path f : o.sources()) {
            s.append(o.library().contains(f) ? "--lib " : "").append(quoted(f)).append('\n');
        }
        Path file = rom.resolveSibling(p.name() + ".args");
        Files.writeString(file, s.toString(), StandardCharsets.UTF_8);
        return file;
    }

    /** A path for an argument file: absolute, in quotes, so that a blank in it stays (ConfigFile). */
    private static String quoted(Path path) throws Failure {
        String s = path.toAbsolutePath().normalize().toString();
        if (s.contains("\"")) {
            throw new Failure("a path with a quote in it cannot go into an argument file: " + s);
        }
        return '"' + s + '"';
    }

    /**
     * build/compile_commands.json: each of the game's files with the options dampf's preprocessor gets.
     * lib/snes is not in it: it is the kit's, and gets none of the defines of [snes].
     */
    private static Step compileCommands(Project p, Kit kit) {
        Path file = p.dir().resolve("build").resolve("compile_commands.json");
        return new Step("write", rel(p, file), List.of(), out -> {
            StringBuilder s = new StringBuilder("[\n");
            List<Path> files = gameSources(p);
            for (int k = 0; k < files.size(); k++) {
                List<String> args = new ArrayList<>(List.of("cc", "-std=c99", "-nostdinc", "-undef", "-D__DAMPF__=1",
                        "-isystem", kit.dampfInclude().toString()));
                if (p.sram() > 0) {
                    args.add("-DSDEVKIT_SRAM_SIZE=" + p.sram());
                }
                for (String d : p.definesFor("snes")) {
                    args.add("-D" + d);
                }
                for (Path i : includes(p, kit)) {
                    args.add("-I");
                    args.add(i.toAbsolutePath().normalize().toString());
                }
                args.add("-c");
                args.add(files.get(k).toAbsolutePath().normalize().toString());
                s.append("  { \"directory\": ").append(json(p.dir().toAbsolutePath().normalize().toString()))
                        .append(", \"file\": ").append(json(files.get(k).toAbsolutePath().normalize().toString()))
                        .append(", \"arguments\": [");
                for (int a = 0; a < args.size(); a++) {
                    s.append(a > 0 ? ", " : "").append(json(args.get(a)));
                }
                s.append("] }").append(k + 1 < files.size() ? ",\n" : "\n");
            }
            Files.createDirectories(file.getParent());
            Files.writeString(file, s.append("]\n").toString(), StandardCharsets.UTF_8);
        });
    }

    static String json(String s) {
        StringBuilder b = new StringBuilder("\"");
        for (char c : s.toCharArray()) {
            switch (c) {
                case '"' -> b.append("\\\"");
                case '\\' -> b.append("\\\\");
                default -> b.append(c);
            }
        }
        return b.append('"').toString();
    }

    /** A path as the plan shows it: relative to the project where it is inside it. */
    public static String rel(Project p, Path x) {
        Path d = p.dir().toAbsolutePath().normalize();
        Path a = x.toAbsolutePath().normalize();
        return a.startsWith(d) ? d.relativize(a).toString().replace('\\', '/') : a.toString();
    }

    /** Runs the steps: the plan only, the check only, or the work (printing each with verbose). */
    public static int run(List<Step> steps, boolean plan, boolean dryRun, boolean verbose, PrintStream out, PrintStream err) {
        if (plan || dryRun) {
            int missing = 0;
            for (Step s : steps) {
                if (plan) {
                    out.printf("  %-6s %s%n", s.tool(), s.line());
                }
                for (Path n : s.needs()) {
                    if (!Files.exists(n)) {
                        err.println("missing: " + n + " (for " + s.tool() + ")");
                        missing++;
                    }
                }
            }
            if (dryRun) {
                out.println(missing == 0 ? "everything the build needs is there" : missing + " missing");
            }
            return missing == 0 ? 0 : 1;
        }
        for (Step s : steps) {
            if (verbose) {
                out.printf("  %-6s %s%n", s.tool(), s.line());
            }
            try {
                s.work().run(out);
            } catch (Failure e) {
                err.println("error: " + s.tool() + ": " + e.getMessage());
                return 1;
            } catch (Exception e) {
                err.println("error: " + s.tool() + ": " + e);
                return 1;
            }
        }
        return 0;
    }
}
