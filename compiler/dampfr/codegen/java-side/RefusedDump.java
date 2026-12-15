package dampf.exec;

/* Java-side driver for the dampfrRefusedDiff harness: gives every case to dampf in this one process and
 * leaves what `dampf build` would write to standard error in files, for the comparison with
 * `dampfr build`.
 *
 * usage: RefusedDump <out folder> <folder of lib/include> <seeds> <cases.txt or file.c>...
 *
 * A .c file is a case. The programs of dampf's random tests for the seeds 1 to <seeds> are further
 * cases. A cases file:
 *   //// name          starts a case; the lines after it are its source file
 *   //// + name.c      starts another file of the case, also compiled (a .h or .s is only written)
 *   //// each          (last in a case) each line after it is put for the @@ of the case's text and
 *                      is a case of its own
 * What stands before the first case is a comment.
 *
 * Case n is in the folder n of the out folder: its files, dampf.txt (what dampf writes) and dampf.exit
 * (0 or 1 as dampf's; 2 for 1 where a file is no C, so that the text is ANTLR's; 3 where dampf itself
 * ends with an exception), and the same of `dampf check` in dampf.check.txt and dampf.check.exit. index.txt has a line per case: n, its name and its source files, separated
 * by tabs.
 */

import dampf.Compiler;
import dampf.Main;
import dampf.frontend.CompileError;
import dampf.frontend.Diagnostic;
import dampf.frontend.Parser;
import dampf.frontend.Preprocessor;
import dampf.frontend.SystemHeaders;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.PrintStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.stream.Stream;

public final class RefusedDump {
    private static final String MARK = "//// ";

    private final Path out;
    private final List<Path> includes;
    private final List<String> index = new ArrayList<>();

    private RefusedDump(Path out, Path kit) {
        this.out = out;
        this.includes = List.of(kit);
    }

    public static void main(String[] args) throws IOException {
        RefusedDump d = new RefusedDump(Path.of(args[0]), Path.of(args[1]));
        for (String cases : List.of(args).subList(3, args.length)) {
            if (cases.endsWith(".c")) {
                d.run(Path.of(cases).getFileName().toString(), d.newFolder(), List.of(Path.of(cases)));
            } else {
                d.read(Path.of(cases));
            }
        }
        for (long seed = 1; seed <= Integer.parseInt(args[2]); seed++) {
            d.run("random program " + seed, Map.of("a.c", new StringBuilder(new RandomProgram(seed).generate(10, 30))), "");
            d.run("random loops " + seed, Map.of("a.c", new StringBuilder(new RandomLoopProgram(seed).generate())), "");
        }
        Files.write(d.out.resolve("index.txt"), d.index);
    }

    private void read(Path cases) throws IOException {
        String name = null;
        String file = null;
        boolean each = false;
        Map<String, StringBuilder> files = new LinkedHashMap<>();
        for (String line : Stream.concat(Files.readAllLines(cases).stream(), Stream.of(MARK)).toList()) {
            if (!line.startsWith(MARK)) {
                if (each && !line.isBlank()) {
                    run(name + ": " + line, files, line);
                } else if (file != null && !each) {
                    files.get(file).append(line).append('\n');
                }
                continue;
            }
            String what = line.substring(MARK.length()).strip();
            if (what.equals("each")) {
                each = true;
            } else if (what.startsWith("+ ")) {
                file = what.substring(2);
                files.put(file, new StringBuilder());
            } else {
                if (name != null && !each) {
                    run(name, files, "");
                }
                name = what;
                file = "a.c";
                each = false;
                files.clear();
                files.put(file, new StringBuilder());
            }
        }
    }

    private Path newFolder() throws IOException {
        return Files.createDirectories(out.resolve(Integer.toString(index.size() + 1)));
    }

    private void run(String name, Map<String, StringBuilder> files, String part) throws IOException {
        Path dir = newFolder();
        List<Path> sources = new ArrayList<>();
        for (Map.Entry<String, StringBuilder> f : files.entrySet()) {
            Path p = dir.resolve(f.getKey());
            Files.createDirectories(p.getParent());
            Files.writeString(p, f.getValue().toString().replace("@@", part));
            if (p.toString().endsWith(".c")) {
                sources.add(p);
            }
        }
        run(name, dir, sources);
    }

    /** One case through dampf, as dampf.Main's {@code build} reports it. */
    private void run(String name, Path dir, List<Path> sources) throws IOException {
        StringBuilder text = new StringBuilder();
        int exit = 0;
        try {
            Compiler.Result r = Compiler.compile(new Compiler.Options(sources, includes, List.of(), "test_main",
                    dir.resolve("dampf.sfc")).withBackend(Compiler.Backend.MIR));
            r.warnings().forEach(w -> text.append(w).append('\n'));
        } catch (CompileError e) {
            exit = 1;
            for (Path source : sources) {
                exit = isC(source) ? exit : 2;
            }
            e.diagnostics().forEach(d -> text.append(d).append('\n'));
            if (e.diagnostics().stream().anyMatch(Diagnostic::subsetViolation)) {
                text.append("note: dampf accepts a subset of C: docs/subset.md\n");
            }
        } catch (RuntimeException | StackOverflowError e) {
            exit = 3;
            text.append(e).append('\n');
        }
        Files.writeString(dir.resolve("dampf.txt"), text.toString());
        Files.writeString(dir.resolve("dampf.exit"), Integer.toString(exit));
        check(dir, sources);
        index.add(dir.getFileName() + "\t" + name + "\t" + String.join("\t", sources.stream().map(Path::toString).toList()));
    }

    /** The case through {@code dampf check}, with the same arguments: dampf.check.txt and dampf.check.exit (3 for an exception). */
    private void check(Path dir, List<Path> sources) throws IOException {
        ByteArrayOutputStream text = new ByteArrayOutputStream();
        PrintStream err = new PrintStream(text, true, StandardCharsets.UTF_8);
        int exit;
        try {
            exit = Main.check(sources, includes, new Compiler.Options(sources, includes, List.of(), "test_main", null), err);
        } catch (RuntimeException | StackOverflowError e) {
            exit = 3;
            err.println(e);
        }
        Files.writeString(dir.resolve("dampf.check.txt"), text.toString(StandardCharsets.UTF_8));
        Files.writeString(dir.resolve("dampf.check.exit"), Integer.toString(exit));
    }

    /** Whether the grammar takes the file (or the preprocessor does not). */
    private boolean isC(Path file) throws IOException {
        try {
            return Parser.parse(new Preprocessor(SystemHeaders.directory(), includes, List.of()).run(file), file.toString()).ok();
        } catch (CompileError e) {
            return true;
        }
    }
}
