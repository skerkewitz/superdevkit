package dampf.exec;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.function.UnaryOperator;
import java.util.regex.MatchResult;
import java.util.regex.Pattern;

/**
 * Runs a test program on the PC: compiled by clang with the host's own headers, once with the
 * undefined behaviour sanitizer, so a test program with undefined behaviour fails instead of
 * passing by luck, and once without it for the values. Returns the values of the given globals
 * after the entry function returned. The kit's public headers ({@link #KIT_INCLUDE}) are on the
 * include path, as dampf's tests give them to dampf.
 *
 * <p>{@link #runAll} does the same for many generated programs in one executable, for the random
 * programs ({@link RandomReference}): most of the time of a run is the start of clang and the link.
 */
final class PcReference {
    private PcReference() {}

    /** The kit's public headers (lib/include): a test program may include sdevkit/easy/publish.h. */
    static final Path KIT_INCLUDE = Path.of("lib/include");

    /** For each run of clang or of a program: they take seconds at most, but the machine may be busy. */
    private static final Duration LIMIT = Duration.ofMinutes(1);

    static Map<String, Long> run(Path source, String entry, List<Observed> globals, Path workDir) throws IOException, InterruptedException {
        StringBuilder harness = new StringBuilder();
        harness.append("#include <stdio.h>\n");
        harness.append("#include \"").append(source.toAbsolutePath()).append("\"\n");
        List<String> printed = print(harness, "pc_print", globals, UnaryOperator.identity());
        harness.append("int main(void)\n{\n    ").append(entry).append("();\n    pc_print();\n    return 0;\n}\n");
        Path c = workDir.resolve("pc_harness.c");
        Files.writeString(c, harness);
        // clang is the reference (ADR record "clang is the tests' reference on the PC"): the
        // sanitized build finds undefined behaviour (it must run without a report), the values come
        // from a plain optimized build. gcc's -fsanitize=bounds gave false reports and wrong values
        // on a[i] op= (... ? a[i] : ...) (gcc 16.2.1, RandomLoopProgram seeds 1157, 15241 and 53266).
        build(c, "pc_harness_ub", "-O0", "-Wall", "-fsanitize=undefined", "-fno-sanitize-recover=all");
        exec(workDir, workDir.resolve("pc_harness_ub").toString());
        build(c, "pc_harness", "-O1", "-Wall");
        List<Long> values = values(exec(workDir, workDir.resolve("pc_harness").toString()));
        return byPath(printed, values, 0);
    }

    /** One program of {@link #runAll}: its text, its entry function and the globals to read. */
    record Generated(String text, String entry, List<Observed> globals) {}

    /**
     * The values of many programs, each as {@link #run} returns them, from two builds (sanitized
     * and optimized) of one file with all of them. Every name of a program gets its number, so the
     * programs do not clash; that is why they must be plain generated C ({@link #numbered}). The
     * sanitized build only traps and names nothing. So this throws if anything at all goes wrong
     * in any program (undefined behaviour, a hang, an error of clang): {@link #run} each alone
     * then, which says what it is and in which program.
     */
    static List<Map<String, Long>> runAll(List<Generated> programs, Path workDir) throws IOException {
        StringBuilder harness = new StringBuilder("#include <stdio.h>\n");
        StringBuilder main = new StringBuilder("int main(void)\n{\n");
        List<List<String>> printed = new ArrayList<>();
        for (int n = 0; n < programs.size(); n++) {
            Generated p = programs.get(n);
            String number = "_p" + n;
            harness.append(numbered(p.text(), number)).append('\n');
            printed.add(print(harness, "pc_print" + number, p.globals(), path -> numbered(path, number)));
            main.append("    ").append(numbered(p.entry(), number)).append("();\n    pc_print").append(number).append("();\n");
        }
        harness.append(main).append("    return 0;\n}\n");
        Path c = workDir.resolve("pc_batch.c");
        Files.writeString(c, harness);
        build(c, "pc_batch_ub", "-O0", "-fsanitize=undefined", "-fsanitize-trap=undefined");
        exec(workDir, workDir.resolve("pc_batch_ub").toString());
        build(c, "pc_batch", "-O1");
        List<Long> values = values(exec(workDir, workDir.resolve("pc_batch").toString()));
        List<Map<String, Long>> all = new ArrayList<>();
        int from = 0;
        for (List<String> paths : printed) {
            all.add(byPath(paths, values, from));
            from += paths.size();
        }
        if (from != values.size()) {
            throw new IOException(values.size() + " values for " + from + " globals");
        }
        return all;
    }

    static Map<String, Long> wrap(Map<String, Long> raw, List<Observed> globals) {
        Map<String, Long> out = new LinkedHashMap<>();
        for (Observed v : globals) {
            out.put(v.path(), v.type().wrap(raw.get(v.path())));
        }
        return out;
    }

    private static final Pattern INDEX = Pattern.compile("\\[(\\d+)]");

    /**
     * Adds a function that prints the globals, a value a line; returns their paths in the order
     * of the lines. The elements of an array are one loop: a printf for each cost clang more time
     * than the program itself (the counting programs have up to 1,000 values). For the same
     * reason clang leaves this function alone (optnone) when it optimizes the program.
     */
    private static List<String> print(StringBuilder c, String function, List<Observed> globals, UnaryOperator<String> name) {
        Map<String, int[]> lengths = new LinkedHashMap<>();   // "a[].x" to the length of each index
        for (Observed v : globals) {
            int[] index = INDEX.matcher(v.path()).results().mapToInt(m -> Integer.parseInt(m.group(1))).toArray();
            int[] length = lengths.computeIfAbsent(INDEX.matcher(v.path()).replaceAll("[]"), k -> new int[index.length]);
            for (int i = 0; i < index.length; i++) {
                length[i] = Math.max(length[i], index[i] + 1);
            }
        }
        c.append("__attribute__((noinline, optnone)) static void ").append(function).append("(void)\n{\n");
        List<String> paths = new ArrayList<>();
        lengths.forEach((shape, length) -> {
            String element = name.apply(shape);
            List<String> elements = List.of(shape);
            c.append("    ");
            for (int i = 0; i < length.length; i++) {
                c.append("for (int pc_i").append(i).append(" = 0; pc_i").append(i).append(" < ").append(length[i])
                        .append("; pc_i").append(i).append("++) ");
                element = element.replaceFirst("\\[]", "[pc_i" + i + "]");
                List<String> longer = new ArrayList<>();
                for (String e : elements) {
                    for (int k = 0; k < length[i]; k++) {
                        longer.add(e.replaceFirst("\\[]", "[" + k + "]"));
                    }
                }
                elements = longer;
            }
            c.append("printf(\"%lld\\n\", (long long)").append(element).append(");\n");
            paths.addAll(elements);
        });
        c.append("}\n\n");
        if (paths.size() != globals.size()) {
            throw new IllegalStateException(globals.size() + " globals, but the loops print " + paths.size());
        }
        return paths;
    }

    private static final Pattern NAME = Pattern.compile("\\b[A-Za-z_]\\w*");

    /** The names in a generated program that are not its own. */
    private static final Set<String> NOT_ITS_OWN = Set.of(
            "auto", "bool", "break", "case", "char", "const", "continue", "default", "do", "else", "enum", "extern", "false", "for",
            "goto", "if", "inline", "int", "long", "register", "return", "short", "signed", "sizeof", "static", "struct", "switch",
            "true", "typedef", "union", "unsigned", "void", "volatile", "while", "maybe_unused",
            "int8_t", "int16_t", "int32_t", "uint8_t", "uint16_t", "uint32_t");

    /**
     * The C text with the number after every name that is the program's own. Names are found
     * without parsing C, so a text with a directive other than {@code #include <stdint.h>}, or
     * with a character or string literal, is refused.
     */
    static String numbered(String text, String number) {
        String rest = text.replace("#include <stdint.h>\n", "");
        if (rest.contains("#") || rest.contains("\"") || rest.contains("'")) {
            throw new IllegalArgumentException("a directive or a literal in a program to be numbered");
        }
        String own = NAME.matcher(rest).replaceAll((MatchResult m) -> NOT_ITS_OWN.contains(m.group()) ? m.group() : m.group() + number);
        return rest.equals(text) ? own : "#include <stdint.h>\n" + own;
    }

    private static Map<String, Long> byPath(List<String> paths, List<Long> values, int from) throws IOException {
        if (from + paths.size() > values.size()) {
            throw new IOException("only " + values.size() + " values");
        }
        Map<String, Long> out = new LinkedHashMap<>();
        for (int i = 0; i < paths.size(); i++) {
            out.put(paths.get(i), values.get(from + i));
        }
        return out;
    }

    private static List<Long> values(String out) {
        return out.lines().map(Long::parseLong).toList();
    }

    /** Compiles the harness into an executable of this name beside it. */
    private static void build(Path c, String name, String... flags) throws IOException {
        List<String> cmd = new ArrayList<>(List.of("clang", "-std=c23"));
        cmd.addAll(Arrays.asList(flags));
        cmd.addAll(List.of("-I", KIT_INCLUDE.toAbsolutePath().toString(), "-idirafter", dampf.frontend.SystemHeaders.directory().toString(),
                "-o", c.resolveSibling(name).toString(), c.toString()));
        exec(c.getParent(), cmd.toArray(String[]::new));
    }

    private static String exec(Path dir, String... cmd) throws IOException {
        return dampf.util.Processes.check(dir, LIMIT, List.of(cmd));
    }
}
