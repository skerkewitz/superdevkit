/* Java-side driver for the dampfrPreprocessDiff harness: runs dampf's preprocessor over every case in
 * this one process and leaves what it gave in files, for the comparison with
 * `dampfr-frontend preprocess`.
 *
 * usage: PreprocessDump <out folder> <cases.txt> <folder of the cases' files> <seeds>
 *
 * The cases are
 *   - those of cases.txt (PreprocessTest's, and every error the preprocessor has), each once as it
 *     is and once with CR LF line ends;
 *   - the C files of OracleTest: the execution tests, spelling, style, lib/snes and the examples,
 *     with its include folders;
 *   - every source file of the 12 examples' SNES builds, with the folders and defines that
 *     `superdevkit build snes` gives dampf (the assets converted before, as ExamplesTest does);
 *   - the programs of RandomMacros for the seeds 1 to <seeds>.
 *
 * For case n the out folder gets n.java.txt (the text, or the error as dampf prints it) and
 * n.exit (0, 1 for an error at a place, 3 where dampf's preprocessor itself crashes), and index.txt
 * a line per case: n, a name, and the arguments for `dampfr-frontend preprocess`, separated by tabs.
 *
 * In package dampf.frontend.pp for RandomMacros, which the harness compiles with it from the tests.
 */

package dampf.frontend.pp;

import dampf.Compiler;
import dampf.frontend.CompileError;
import dampf.frontend.Preprocessor;
import dampf.frontend.SystemHeaders;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.PrintStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.stream.Stream;
import superdevkit.project.Build;
import superdevkit.project.Kit;
import superdevkit.project.Project;

public final class PreprocessDump {
    private final Path out;
    private final List<String> index = new ArrayList<>();

    private PreprocessDump(Path out) {
        this.out = out;
    }

    public static void main(String[] args) throws Exception {
        PreprocessDump d = new PreprocessDump(Path.of(args[0]));
        d.cases(Path.of(args[1]), Path.of(args[2]));
        d.builds();   // (converts the assets that the next one's files include)
        d.oracle();
        d.random(Long.parseLong(args[3]));
        Files.write(d.out.resolve("index.txt"), d.index);
    }

    /** One case through dampf's preprocessor. */
    private void run(String name, Path source, List<Path> includes, List<String> defines) throws IOException {
        String text;
        int exit = 0;
        try {
            text = new Preprocessor(SystemHeaders.directory(), includes, defines).run(source);
        } catch (CompileError e) {
            text = e.diagnostics().getFirst() + "\n";
            exit = 1;
        } catch (RuntimeException e) {
            text = e + "\n";
            exit = 3;
        }
        String n = Integer.toString(index.size() + 1);
        Files.writeString(out.resolve(n + ".java.txt"), text);
        Files.writeString(out.resolve(n + ".exit"), Integer.toString(exit));
        List<String> fields = new ArrayList<>(List.of(n, name));
        for (Path i : includes) {
            fields.addAll(List.of("-I", i.toString()));
        }
        for (String d : defines) {
            fields.addAll(List.of("-D", d));
        }
        fields.add(source.toString());
        index.add(String.join("\t", fields));
    }

    /**
     * The cases of cases.txt: a line {@code //// name} starts one, with {@code | define} after the
     * name for each -D. A source is written next to a copy of the files the cases include, and
     * gets its {@code inc} folder as the one include folder.
     */
    private void cases(Path file, Path files) throws IOException {
        for (String ends : List.of("\n", "\r\n")) {
            Path dir = Files.createDirectories(out.resolve(ends.equals("\n") ? "lf" : "crlf"));
            try (Stream<Path> s = Files.walk(files)) {
                for (Path f : s.filter(Files::isRegularFile).toList()) {
                    Path to = dir.resolve(files.relativize(f).toString());
                    Files.createDirectories(to.getParent());
                    Files.write(to, Files.readAllBytes(f));
                }
            }
            String[] parts = Files.readString(file).split("(?m)^//// ");
            for (int k = 1; k < parts.length; k++) {
                int end = parts[k].indexOf('\n');
                String[] head = parts[k].substring(0, end).split(" \\| ");
                Path source = dir.resolve(head[0].strip() + ".c");
                Files.writeString(source, parts[k].substring(end + 1).replace("\n", ends));
                run(dir.getFileName() + "/" + head[0].strip(), source, List.of(dir.resolve("inc")),
                        Stream.of(head).skip(1).toList());
            }
        }
    }

    private static List<Path> files(Path dir) throws IOException {
        if (!Files.isDirectory(dir)) {
            return List.of();
        }
        try (Stream<Path> s = Files.list(dir)) {
            return s.sorted().toList();
        }
    }

    /** The C files of OracleTest, named as it names them, and its include folders. */
    private void oracle() throws IOException {
        List<Path> dirs = new ArrayList<>(Stream.of("exec", "spelling", "style")
                .map(d -> Path.of("compiler/dampf/src/test/resources", d)).toList());
        dirs.add(Path.of("lib/snes"));
        for (Path example : files(Path.of("examples"))) {
            dirs.add(example.resolve("src"));
        }
        for (Path dir : dirs) {
            for (Path f : files(dir)) {
                if (f.toString().endsWith(".c")) {
                    List<Path> includes = new ArrayList<>(List.of(Path.of("lib/include"), Path.of("lib/snes")));
                    Path gen = dir.resolveSibling("build").resolve("gen");
                    if (Files.isDirectory(gen)) {
                        includes.add(gen);
                    }
                    run(f.toString(), f, includes, List.of());
                }
            }
        }
    }

    /** What `superdevkit build snes` compiles for every example: its files, the kit's, the converted assets. */
    private void builds() throws Exception {
        PrintStream log = new PrintStream(new ByteArrayOutputStream());
        for (Path example : files(Path.of("examples"))) {
            if (!Files.isRegularFile(example.resolve(Project.FILE))) {
                continue;
            }
            Project p = Project.read(example.toAbsolutePath().normalize());
            int status = Build.run(Build.assets(p), false, false, false, log, log);
            if (status != 0) {
                throw new IllegalStateException("the assets of " + example + " were not converted");
            }
            Compiler.Options o = Build.dampfOptions(p, Kit.of(p), out.resolve("unused.sfc").toAbsolutePath());
            for (Path source : o.sources()) {
                run("build of " + p.name() + ": " + source.getFileName(), source, o.includeDirs(), o.definesFor(source));
            }
        }
    }

    private void random(long seeds) throws IOException {
        Path dir = Files.createDirectories(out.resolve("random"));
        for (long seed = 1; seed <= seeds; seed++) {
            Path f = dir.resolve("macros" + seed + ".c");
            Files.writeString(f, new RandomMacros(seed).generate());
            run("random seed " + seed, f, List.of(), List.of());
        }
    }
}
