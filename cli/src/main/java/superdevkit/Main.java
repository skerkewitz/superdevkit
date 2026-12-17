package superdevkit;

import java.io.IOException;
import java.io.PrintStream;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import superdevkit.map.MapToC;
import superdevkit.project.Build;
import superdevkit.project.Init;
import superdevkit.project.Kit;
import superdevkit.project.Project;
import superdevkit.project.Run;
import superdevkit.sfx.Sfx;

/**
 * The superdevkit command (ADR-6F3CJZBY; docs/archive/superdevkit-transition.md, 7.4):
 *
 * <pre>
 * superdevkit init NAME [--from EXAMPLE]      a new project in ./NAME, copied from an example (hello)
 * superdevkit build TARGET [FOLDER]           snes, linux, win64 or web; the project in FOLDER (default .)
 * superdevkit run [TARGET] [FOLDER]           builds and starts it: the desktop (linux or win64),
 *                                             snes in Mesen, web in the browser
 *     --verbose   every step as it runs     --plan     the steps, without running them
 *     --dry-run   checks that everything is there, and does nothing                --debug    -O0; web: the debug view
 * superdevkit gen [FOLDER]                    only the conversions, into build/gen, for a build system of its own
 * superdevkit png tiles|tiles2|tiles8|palette|mode7 picture.png NAME out_dir [FIRST]
 * superdevkit map assets/stage1.map.json NAME out_dir
 * superdevkit sfx assets/sfx/sfx.json NAME out_dir
 * superdevkit studio [FOLDER] [--port N] [--no-open] [--poll]
 *                                             the studio on the project in FOLDER (default .), in the browser
 * superdevkit --version
 * superdevkit [--help|-h]                     bare and --help print the commands
 * superdevkit &lt;command&gt; --help                the flags of that command
 * </pre>
 */
public final class Main {
    private Main() {
    }

    public static void main(String[] args) {
        System.exit(run(args));
    }

    static int run(String[] args) {
        return run(args, System.out, System.err);
    }

    static int run(String[] args, PrintStream out, PrintStream err) {
        if (args.length == 0) {
            help(out);
            return 0;
        }
        if (args.length == 1 && isHelp(args[0])) {
            help(out);
            return 0;
        }
        if (args.length == 1 && (args[0].equals("--version") || args[0].equals("version"))) {
            out.println("superdevkit " + dampf.Main.version());
            return 0;
        }
        switch (args[0]) {
            case "png" -> {
                if (hasHelp(args)) {
                    helpPng(out);
                    return 0;
                }
                return png(args, err);
            }
            case "map" -> {
                if (hasHelp(args)) {
                    helpMap(out);
                    return 0;
                }
                return map(args, err);
            }
            case "sfx" -> {
                if (hasHelp(args)) {
                    helpSfx(out);
                    return 0;
                }
                return sfx(args, out, err);
            }
            case "studio" -> {
                if (hasHelp(args)) {
                    helpStudio(out);
                    return 0;
                }
                return studio(args, err);
            }
            case "build", "run", "init", "gen" -> {
                if (hasHelp(args)) {
                    helpSubcommand(args[0], out);
                    return 0;
                }
                return project(args, out, err);
            }
            default -> {
                return usage(err);
            }
        }
    }

    /**
     * The studio (ADR-6HEFQG2N): its server, superdevkit-studio, from the installation's bin/, with the
     * arguments as they are; it runs until Ctrl+C, and its exit status is this command's.
     */
    private static int studio(String[] args, PrintStream err) {
        Path installation = Kit.installation();
        Path server;
        try {
            server = new Kit(installation != null ? installation : Path.of("").toAbsolutePath()).studio();
        } catch (Build.Failure e) {
            err.println("superdevkit studio: " + e.getMessage());
            return 1;
        }
        List<String> command = new ArrayList<>();
        command.add(server.toString());
        command.addAll(List.of(args).subList(1, args.length));
        try {
            return new ProcessBuilder(command).inheritIO().start().waitFor();
        } catch (IOException e) {
            err.println("superdevkit studio: " + server + " does not start: " + e.getMessage());
            return 1;
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
            return 130;
        }
    }

    private static boolean isHelp(String arg) {
        return arg.equals("--help") || arg.equals("-h");
    }

    private static boolean hasHelp(String[] args) {
        for (int i = 1; i < args.length; i++) {
            if (isHelp(args[i])) {
                return true;
            }
        }
        return false;
    }

    private static int project(String[] args, PrintStream out, PrintStream err) {
        boolean verbose = false, dryRun = false, plan = false, debug = false;
        String from = null;
        List<String> words = new ArrayList<>();
        for (int i = 1; i < args.length; i++) {
            switch (args[i]) {
                case "--verbose" -> verbose = true;
                case "--dry-run" -> dryRun = true;
                case "--plan" -> {
                    plan = true;
                    dryRun = true;
                }
                case "--debug" -> debug = true;
                case "--from" -> {
                    if (i + 1 == args.length) {
                        return usage(err);
                    }
                    from = args[++i];
                }
                default -> {
                    if (args[i].startsWith("--")) {
                        err.println("error: unknown option " + args[i]);
                        return usage(err);
                    }
                    words.add(args[i]);
                }
            }
        }
        try {
            if (args[0].equals("init")) {
                if (words.size() != 1) {
                    return usage(err);
                }
                return Init.run(words.getFirst(), from == null ? "hello" : from, Path.of("."), plan || dryRun, out);
            }
            if (args[0].equals("gen")) {
                if (words.size() > 1) {
                    return usage(err);
                }
                return gen(Path.of(words.isEmpty() ? "." : words.getFirst()), plan, dryRun, verbose, out, err);
            }
            String target;
            Path dir;
            if (args[0].equals("build")) {
                if (words.isEmpty() || words.size() > 2) {
                    return usage(err);
                }
                target = words.get(0);
                dir = Path.of(words.size() == 2 ? words.get(1) : ".");
            } else {
                if (words.size() > 2) {
                    return usage(err);
                }
                target = words.isEmpty() ? Run.ownTarget() : words.getFirst();
                dir = Path.of(words.size() == 2 ? words.get(1) : ".");
                if (words.size() == 1 && !Build.TARGETS.contains(target)) {
                    dir = Path.of(target);          // run FOLDER
                    target = Run.ownTarget();
                }
            }
            if (!Build.TARGETS.contains(target)) {
                err.println("error: no target '" + target + "' (" + String.join(", ", Build.TARGETS) + ")");
                return 2;
            }
            Project p = Project.read(dir.toAbsolutePath().normalize());
            Kit kit = Kit.of(p);
            if (plan || verbose) {
                out.println("superdevkit " + args[0] + " " + target + ": " + p.name() + " (kit " + kit.home() + ")");
            }
            List<Build.Step> before = Build.before(p);
            if (!before.isEmpty() && !dryRun) {
                int ran = Build.run(before, false, false, verbose, out, err);
                if (ran != 0) {
                    return ran;
                }
                Build.requireSources(p);
            }
            List<Build.Step> steps = Build.plan(p, kit, target, debug);
            if (args[0].equals("run")) {
                steps.add(Run.step(p, kit, target));
            }
            if (dryRun && !before.isEmpty()) {
                steps = Build.afterBefore(before, steps);
            }
            int status = Build.run(steps, plan, dryRun, verbose, out, err);
            if (status == 0 && !plan && !dryRun && args[0].equals("build")) {
                out.println("built " + Build.rel(p, Build.output(p, target)));
            }
            return status;
        } catch (Project.Error | Build.Failure e) {
            err.println("error: " + e.getMessage());
            return 1;
        } catch (IOException e) {
            err.println("error: " + e.getMessage());
            return 1;
        }
    }

    /** superdevkit gen: the commands before the build and the conversions, and nothing else. */
    private static int gen(Path dir, boolean plan, boolean dryRun, boolean verbose, PrintStream out, PrintStream err)
            throws Project.Error, Build.Failure, IOException {
        Project p = Project.read(dir.toAbsolutePath().normalize());
        Kit kit = Kit.of(p);
        if (plan || verbose) {
            out.println("superdevkit gen: " + p.name() + " (kit " + kit.home() + ")");
        }
        List<Build.Step> before = Build.before(p);
        if (!before.isEmpty() && !dryRun) {
            int ran = Build.run(before, false, false, verbose, out, err);
            if (ran != 0) {
                return ran;
            }
        }
        List<Build.Step> steps = Build.gen(p);
        if (dryRun && !before.isEmpty()) {
            steps = Build.afterBefore(before, steps);
        }
        int status = Build.run(steps, plan, dryRun, verbose, out, err);
        if (status == 0 && !plan && !dryRun) {
            out.println(p.generates() ? "generated build/gen" : "nothing to generate");
        }
        return status;
    }

    private static int png(String[] args, PrintStream err) {
        if (args.length != 5 && args.length != 6) {
            return usage(err);
        }
        try {
            superdevkit.gfx.Png2Snes.Mode mode = superdevkit.gfx.Png2Snes.Mode.valueOf(args[1].toUpperCase(java.util.Locale.ROOT));
            int first = args.length == 6 ? Integer.parseInt(args[5]) : 1;
            if (args.length == 6 && mode != superdevkit.gfx.Png2Snes.Mode.MODE7) {
                throw new IllegalArgumentException("only mode7 takes a first colour");
            }
            superdevkit.gfx.Png2Snes.convert(mode, Path.of(args[2]), args[3], Path.of(args[4]), first);
            return 0;
        } catch (superdevkit.gfx.ConvertException | IOException e) {
            err.println("error: " + e.getMessage());
            return 1;
        } catch (IllegalArgumentException e) {
            err.println("error: png tiles|tiles2|tiles8|palette|mode7 picture.png NAME out_dir [FIRST]: " + e.getMessage());
            return 2;
        }
    }

    private static int map(String[] args, PrintStream err) {
        if (args.length != 4) {
            return usage(err);
        }
        Path file = Path.of(args[1]);
        try {
            MapToC.convert(file, args[2], Path.of(args[3]), MapToC.rootOf(file));
            return 0;
        } catch (java.nio.file.NoSuchFileException e) {
            err.println("error: no such file: " + e.getFile());
            return 1;
        } catch (superdevkit.gfx.ConvertException | IOException e) {
            err.println("error: " + e.getMessage());
            return 1;
        }
    }

    private static int sfx(String[] args, PrintStream out, PrintStream err) {
        if (args.length != 4) {
            return usage(err);
        }
        try {
            Sfx.Report r = Sfx.build(Path.of(args[1]), args[2], Path.of(args[3]));
            out.println("superdevkit sfx: " + args[3] + "/" + args[2] + ".c and .h");
            r.lines().forEach(l -> out.println("  " + l));
            return 0;
        } catch (Sfx.Failure e) {
            e.messages().forEach(m -> err.println("error: " + m));
            return 1;
        } catch (IOException e) {
            err.println("error: " + e.getMessage());
            return 1;
        }
    }

    private static int usage(PrintStream err) {
        err.println("""
                usage: superdevkit init NAME [--from EXAMPLE]   a new project in ./NAME, from an example (hello)
                       superdevkit build TARGET [FOLDER]         snes, linux, win64 or web; the project in FOLDER (.)
                       superdevkit run [TARGET] [FOLDER]         builds and starts it (the desktop; snes in Mesen;
                                                                 web in the browser, served from this machine)
                           --verbose  every step   --plan  the steps only   --dry-run  checks only   --debug  -O0 (web: and F1's view)
                       superdevkit gen [FOLDER]                  only the conversions, into build/gen
                       superdevkit png tiles|tiles2|tiles8|palette|mode7 picture.png NAME out_dir [FIRST]
                       superdevkit map assets/stage1.map.json NAME out_dir
                       superdevkit sfx assets/sfx/sfx.json NAME out_dir
                       superdevkit studio [FOLDER]               the studio on the project, in the browser
                       superdevkit --version
                       superdevkit --help                        for the commands and their flags""");
        return 2;
    }

    private static void help(PrintStream out) {
        out.println("""
                usage: superdevkit <command> [...]

                  init   NAME [--from EXAMPLE]              a new project in ./NAME, from an example (hello)
                  build  TARGET [FOLDER]                    compile the project in FOLDER (.) for TARGET
                  run    [TARGET] [FOLDER]                  build and start it (desktop, snes in Mesen, web in the browser)
                  gen    [FOLDER]                           only the conversions, into build/gen
                  png    MODE picture.png NAME out_dir [FIRST]   a PNG to tiles, palette or mode 7
                  map    assets/stage1.map.json NAME out_dir   a level file of the Map Lab to a C header
                  sfx    assets/sfx/sfx.json NAME out_dir   sound effects to BRR
                  studio [FOLDER]                           the studio on the project in FOLDER (.), in the browser

                  superdevkit <command> --help              the flags of that command
                  superdevkit --version

                book: https://skerkewitz.github.io/superdevkit/book/""");
    }

    private static void helpSubcommand(String cmd, PrintStream out) {
        switch (cmd) {
            case "init" -> out.println("""
                    usage: superdevkit init NAME [--from EXAMPLE]
                      A new project in ./NAME, copied from an example.
                      --from EXAMPLE   example to copy from (default: hello)""");
            case "build" -> out.println("""
                    usage: superdevkit build TARGET [FOLDER]
                      Compile the project in FOLDER (default: .) for TARGET.
                      TARGET   snes | linux | win64 | web""");
            case "run" -> out.println("""
                    usage: superdevkit run [TARGET] [FOLDER]
                      Build and start the project: desktop as a window, snes in Mesen,
                      web in the browser (served from this machine).
                      --verbose   every step as it runs
                      --plan      the steps, without running them
                      --dry-run   check that everything is there, do nothing
                      --debug     -O0; web: F1's debug view""");
            case "gen" -> out.println("""
                    usage: superdevkit gen [FOLDER]
                      Only the conversions, into build/gen, for a build system of its own.""");
            default -> help(out);
        }
    }

    private static void helpStudio(PrintStream out) {
        out.println("""
                usage: superdevkit studio [FOLDER] [--port N] [--no-open] [--poll]
                  The studio on the project in FOLDER (default: .), a folder with superdevkit.toml:
                  its files, levels, sprites, sounds and game, built and run. It opens in the
                  browser and runs until Ctrl+C.
                  --port N    the port (any free one without)
                  --no-open   print the address only, open no browser
                  --poll      ask the files for changes every second (a folder of Windows' under WSL)
                  The other flags: superdevkit-studio --help (in bin/).""");
    }

    private static void helpPng(PrintStream out) {
        out.println("""
                usage: superdevkit png MODE picture.png NAME out_dir [FIRST]
                  Convert a PNG for the SNES into out_dir, named NAME.
                  MODE    tiles | tiles2 | tiles8 | palette | mode7
                  FIRST   first colour (mode7 only; default 1)""");
    }

    private static void helpMap(PrintStream out) {
        out.println("""
                usage: superdevkit map assets/stage1.map.json NAME out_dir
                  Convert a level file of the Map Lab into out_dir/NAME.h: macros named after
                  NAME for the game to make its tables from. The pictures it names are found
                  from the folder of superdevkit.toml.""");
    }

    private static void helpSfx(PrintStream out) {
        out.println("""
                usage: superdevkit sfx assets/sfx/sfx.json NAME out_dir
                  Build sound effects into out_dir/NAME.c and .h (BRR).""");
    }
}
