package superdevkit.explorer;

import dampf.Compiler;
import dampf.frontend.CompileError;
import dampf.frontend.Diagnostic;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/**
 * Compiles a single C source string with dampf's in-process compiler and returns the generated
 * assembly along with any diagnostics. The source is written to a fresh temp directory so the
 * compiler can run its usual pipeline (ROM build and all); the temp directory is removed after.
 */
public final class CompileService {
    /** The compile result the HTTP handler serializes. */
    public static final class Response {
        public final List<String> asmLines = new ArrayList<>();
        public final List<String> warnings = new ArrayList<>();
        public final List<String> errors = new ArrayList<>();
        /** For every asm line (0-based), the C source line it belongs to (1-based), or 0 if unknown. */
        public final List<Integer> asmLineToSource = new ArrayList<>();
        public String timingSummary = "";

        String toJson() {
            StringBuilder b = new StringBuilder(1024).append('{');
            b.append("\"asm\":").append(Json.array(asmLines));
            b.append(",\"warnings\":").append(Json.array(warnings));
            b.append(",\"errors\":").append(Json.array(errors));
            b.append(",\"lineMap\":[");
            for (int i = 0; i < asmLineToSource.size(); i++) {
                if (i > 0) b.append(',');
                b.append(asmLineToSource.get(i));
            }
            b.append(']');
            b.append(",\"timing\":").append(Json.string(timingSummary));
            return b.append('}').toString();
        }
    }

    public Response compile(String source, String backend, boolean keepInlined, boolean fastRom) {
        Response r = new Response();
        Path tmp = null;
        try {
            tmp = Files.createTempDirectory("dampf-explorer-");
            Path src = tmp.resolve("main.c");
            Files.writeString(src, source == null ? "" : source);
            Path out = tmp.resolve("main.sfc");
            Compiler.Backend b = "naive".equalsIgnoreCase(backend) ? Compiler.Backend.NAIVE : Compiler.Backend.MIR;
            Compiler.Options opts = new Compiler.Options(
                    List.of(src), List.<Path>of(), List.<String>of(),
                    "main", out, Map.<String, Path>of(), b, null, fastRom, false, 0, -1)
                    .withInlinedCode(keepInlined);
            Compiler.Result result = Compiler.compile(opts);
            List<String> allAsm = new ArrayList<>();
            for (String module : result.assembly()) {
                for (String line : module.split("\\R", -1)) {
                    allAsm.add(line);
                }
            }
            String tmpPrefix = src.getParent().toString() + "/";
            r.asmLines.addAll(allAsm);
            result.warnings().forEach(w -> r.warnings.add(clean(w, tmpPrefix)));
            buildLineMap(allAsm, src.getFileName().toString(), r.asmLineToSource);
            r.timingSummary = summarizeTiming(result.timing());
        } catch (CompileError e) {
            String tmpPrefix = tmp.toString() + "/";
            for (Diagnostic d : e.diagnostics()) {
                (d.severity() == Diagnostic.Severity.ERROR ? r.errors : r.warnings).add(clean(d.toString(), tmpPrefix));
            }
        } catch (IOException e) {
            r.errors.add("I/O error: " + e.getMessage());
        } catch (RuntimeException e) {
            r.errors.add(e.getClass().getSimpleName() + ": " + e.getMessage());
        } finally {
            if (tmp != null) deleteRecursive(tmp);
        }
        return r;
    }

    /**
     * Fills {@code out} with one entry per asm line: the current source line as announced by
     * {@code .dbg line, "file", N} directives in the assembly. 0 means "no source line yet".
     * The directive line itself and following lines inherit that number until the next directive.
     */
    private static void buildLineMap(List<String> asm, String file, List<Integer> out) {
        Pattern dbgLine = Pattern.compile("^\\s*\\.dbg\\s+line\\s*,\\s*\"([^\"]*)\"\\s*,\\s*(\\d+)");
        int current = 0;
        for (String line : asm) {
            Matcher m = dbgLine.matcher(line);
            if (m.find() && m.group(1).endsWith(file)) {
                current = Integer.parseInt(m.group(2));
            }
            out.add(current);
        }
    }

    private static String summarizeTiming(Map<String, long[]> timing) {
        if (timing == null || timing.isEmpty()) return "";
        StringBuilder b = new StringBuilder();
        timing.entrySet().stream()
                .sorted((x, y) -> Long.compare(worst(y.getValue()), worst(x.getValue())))
                .limit(20)
                .forEach(e -> b.append(String.format("%-28s best %s worst %s%n", e.getKey(),
                        e.getValue()[0] < 0 ? "never" : Long.toString(e.getValue()[0]),
                        e.getValue()[1] < 0 ? "unbounded" : Long.toString(e.getValue()[1]))));
        return b.toString();
    }

    private static long worst(long[] t) { return t[1] < 0 ? Long.MAX_VALUE : t[1]; }

    /** Strips the temp directory prefix from a diagnostic so users see {@code main.c:L:C}. */
    private static String clean(String s, String tmpPrefix) {
        return s == null ? "" : s.replace(tmpPrefix, "");
    }

    private static void deleteRecursive(Path p) {
        try {
            if (!Files.exists(p)) return;
            try (var s = Files.walk(p)) {
                s.sorted((a, b) -> b.getNameCount() - a.getNameCount()).forEach(x -> {
                    try { Files.deleteIfExists(x); } catch (IOException ignored) {}
                });
            }
        } catch (IOException ignored) {}
    }
}
