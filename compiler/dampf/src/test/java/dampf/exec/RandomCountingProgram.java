package dampf.exec;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Random;
import java.util.StringJoiner;

/**
 * Random C programs of many small counting loops (version 3 of the random programs), for what
 * {@code CountedLoops}, {@code Induction} and {@code Collapse} conclude from a counter, its step
 * and its test. {@link RandomLoopProgram} makes each loop from the values its counter shall take,
 * with the step at the end of the round; the loops here are drawn freely and the counter takes
 * what it takes:
 * <ul>
 * <li>counters of every width and sign and walking pointers, up and down, steps 1 to 7, so that
 *     a step can pass the bound and a counter can wrap;</li>
 * <li>the step before, between or after the accesses of the round, now and then two steps, the
 *     second one perhaps under a condition;</li>
 * <li>every comparison, either way round, with a constant, a parameter or a global, as
 *     {@code while}, {@code for}, {@code do} and {@code for (;;)} with a {@code break};</li>
 * <li>the index {@code i}, {@code i + k}, {@code (uint8_t)(i + k)} (which wraps on purpose) and
 *     {@code i * F + k}, in arrays of bytes, of words and of structs up to 300 bytes, where the
 *     offset of a byte's 255 passes 32,767 or 65,535;</li>
 * <li>a second loop inside, over an array of its own or over the rows of one table, and walks
 *     over a whole table row by row.</li>
 * </ul>
 * Each loop is a function that is called with several starts and bounds, 0 and the last values of
 * the type among them. Free of undefined behaviour because the generator runs every call itself
 * ({@link Env}) and keeps only those that end in time and stay inside their arrays.
 */
final class RandomCountingProgram {
    private static final int LOOPS = 24;
    /**
     * Loops whose calls are in one function, which test_main calls twice: too large to be inlined
     * there as well. One function with all the loops takes the compiler half a minute.
     */
    private static final int GROUP = 4;
    private static final int CALLS = 6;
    /** Rounds one call may have, with those of the loop inside. */
    private static final int ROUNDS = 320;
    /** Sizes of the struct whose array the program has: 255 times them is below 32,767, below 65,535 and beyond. */
    private static final int[] BIG = {3, 5, 24, 127, 128, 129, 130, 200, 256, 257, 258, 300};
    private static final int[] CONSTANTS = {0, 0, 0, 1, 1, 2, 3, 4, 5, 10, 12, 20, 31, 100, 126, 127, 128, 129, 200, 253, 254, 255, 256, 299};
    private static final int[] ARGUMENTS = {0, 0, 1, 1, 2, 3, 4, 7, 12, 13, 50, 100, 126, 127, 128, 129, 200, 254, 255, 255, 256, 299, 300, -1, -2, -100, -128};

    private enum T {
        U8("uint8_t", 0, 0xFF), S8("int8_t", -0x80, 0x7F), U16("uint16_t", 0, 0xFFFF), S16("int16_t", -0x8000, 0x7FFF),
        /** A pointer into the words, as the index of what it points to; outside 0 to the length it is undefined. */
        POINTER("const uint16_t *", 0, 300);

        final String c;
        final long lo;
        final long hi;

        T(String c, long lo, long hi) {
            this.c = c;
            this.lo = lo;
            this.hi = hi;
        }

        long wrap(long x) {
            if (this == POINTER) {
                if (x < lo || x > hi) {
                    throw new Undefined();
                }
                return x;
            }
            return Math.floorMod(x - lo, hi - lo + 1) + lo;
        }
    }

    /** The call being run does what C leaves undefined, or takes too long: the program leaves it out. */
    private static final class Undefined extends RuntimeException {
        private static final long serialVersionUID = 1L;

        Undefined() {
            super(null, null, false, false);
        }
    }

    /** One call as the generator runs it: the values of the counters and parameters, and its rounds. */
    private static final class Env {
        final Map<String, Long> values = new HashMap<>();
        int rounds;

        void round() {
            if (++rounds > ROUNDS) {
                throw new Undefined();
            }
        }
    }

    private interface Value {
        long of(Env e);
    }

    private interface Test {
        boolean of(Env e);
    }

    private interface Effect {
        /** Runs the statement; false if it left the loop. */
        boolean run(Env e);
    }

    private record Expr(String c, Value v) {}

    private record Cond(String c, Test t) {}

    private record Stmt(String c, Effect run) {}

    private record Counter(String name, T type) {}

    private record Arr(String access, int length) {}

    /** A function with one loop, and the arguments of its calls. */
    private record Loop(String function, T n, T m, boolean globals, List<long[]> calls) {}

    private final Random rnd;
    private final int big;
    private final int bigLength;
    private int names;
    /** The first argument of the loop being drawn: a parameter or a global. */
    private Expr n;

    RandomCountingProgram(long seed) {
        this.rnd = new Random(seed * 0x9E3779B97F4A7C15L);   // neighbouring seeds start alike otherwise
        this.big = BIG[rnd.nextInt(BIG.length)];
        this.bigLength = Math.min(300, 32_000 / big);
    }

    String generate() {
        StringBuilder c = new StringBuilder("/* generated by RandomCountingProgram */\n#include <stdint.h>\n\n");
        c.append("typedef struct {\n    uint8_t v;\n    uint8_t pad[").append(big - 1).append("];\n} Big;\n\n");
        c.append("uint8_t bytes[300] = {").append(numbers(300, "%d", 0xFF)).append("};\n");
        c.append("uint16_t words[300] = {").append(numbers(300, "%d", 0xFFFF)).append("};\n");
        c.append("const uint8_t rows[12][20] = {");
        for (int r = 0; r < 12; r++) {
            c.append('{').append(numbers(20, "%d", 0xFF)).append(r < 11 ? "}, " : "}");
        }
        c.append("};\nconst Big bigs[").append(bigLength).append("] = {").append(numbers(bigLength, "{%d, {0}}", 0xFF)).append("};\n\n");
        StringBuilder callers = new StringBuilder();
        for (int k = 0; k < LOOPS; k++) {
            if (k % GROUP == 0) {
                callers.append(k > 0 ? "}\n\n" : "").append("void c").append(k / GROUP).append("(void)\n{\n");
            }
            Loop l;
            do {
                l = loop(k);
            } while (l == null);
            c.append(l.function);
            calls(k, l, c, callers);
        }
        c.append(callers).append("}\n\nvoid test_main(void)\n{\n");
        for (int k = 0; k < 2 * LOOPS / GROUP; k++) {
            c.append("    c").append(k % (LOOPS / GROUP)).append("();\n");
        }
        return c.append("}\n").toString();
    }

    private String numbers(int count, String format, int mask) {
        StringJoiner s = new StringJoiner(", ");
        for (int i = 0; i < count; i++) {
            s.add(String.format(format, rnd.nextInt() & mask));
        }
        return s.toString();
    }

    /**
     * The calls of loop k: one after another with constant arguments, or from a loop over an array
     * of arguments the compiler cannot see through (one call site: the function is inlined).
     */
    private void calls(int k, Loop l, StringBuilder c, StringBuilder main) {
        int count = l.calls.size();
        c.append("uint16_t r").append(k).append('[').append(count).append("];\n");
        if (rnd.nextInt(6) == 0) {
            for (int j = 0; j < Math.min(count, 3); j++) {
                main.append(call(k, l, "" + j, "" + l.calls.get(j)[0], "" + l.calls.get(j)[1]).indent(4));
            }
        } else {
            StringJoiner in = new StringJoiner(", ");
            for (long[] a : l.calls) {
                in.add(a[0] + ", " + a[1]);
            }
            c.append("int16_t in").append(k).append('[').append(2 * count).append("] = {").append(in).append("};\n");
            main.append("    for (uint8_t j = 0; j < ").append(count).append("; j++) {\n")
                    .append(call(k, l, "j", "(" + l.n.c + ")in" + k + "[2 * j]", "(" + l.m.c + ")in" + k + "[2 * j + 1]").indent(8))
                    .append("    }\n");
        }
        c.append('\n');
    }

    private static String call(int k, Loop l, String j, String n, String m) {
        String result = "r" + k + "[" + j + "] = f" + k;
        return l.globals ? "n" + k + " = " + n + ";\nm" + k + " = " + m + ";\n" + result + "();" : result + "(" + n + ", " + m + ");";
    }

    // ---- one loop

    /** A loop drawn at random, with the calls it can have; null if it never does anything that is defined. */
    private Loop loop(int k) {
        names = 0;
        T counter = rnd.nextInt(2) == 0 ? T.U8 : T.values()[rnd.nextInt(T.values().length)];
        T plain = counter == T.POINTER ? T.U16 : counter;
        T tn = rnd.nextInt(4) != 0 ? plain : T.values()[rnd.nextInt(4)];
        T tm = rnd.nextInt(4) != 0 ? plain : T.values()[rnd.nextInt(4)];
        boolean globals = rnd.nextInt(4) == 0;
        this.n = variable(globals ? "n" + k : "n", "n");
        Expr start = rnd.nextInt(4) == 0 ? constant() : this.n;
        Expr bound = rnd.nextInt(5) < 3 ? constant() : variable(globals ? "m" + k : "m", "m");
        Stmt body = rnd.nextInt(10) == 0 ? table() : loop(counter, start, bound, rnd.nextInt(4) == 0, List.of());
        List<long[]> calls = new ArrayList<>();
        boolean runs = false;
        for (int tries = 0; tries < 60 && calls.size() < CALLS; tries++) {
            long[] a = {tn.wrap(ARGUMENTS[rnd.nextInt(ARGUMENTS.length)]), tm.wrap(ARGUMENTS[rnd.nextInt(ARGUMENTS.length)])};
            // at most 0x7FFF, so that it is one number in int16_t and in the parameter's type
            if (a[0] > 0x7FFF || a[1] > 0x7FFF || calls.stream().anyMatch(b -> b[0] == a[0] && b[1] == a[1])) {
                continue;
            }
            Env e = new Env();
            e.values.put("n", a[0]);
            e.values.put("m", a[1]);
            try {
                body.run.run(e);
            } catch (Undefined u) {
                continue;
            }
            calls.add(a);
            runs |= e.rounds > 0;
        }
        if (!runs) {
            return null;
        }
        StringBuilder f = new StringBuilder();
        if (globals) {
            f.append(tn.c).append(" n").append(k).append(";\n").append(tm.c).append(" m").append(k).append(";\n");
        }
        f.append(rnd.nextBoolean() ? "static " : "").append("uint16_t f").append(k)
                .append(globals ? "(void)" : "([[maybe_unused]] " + tn.c + " n, [[maybe_unused]] " + tm.c + " m)")
                .append("\n{\n    uint16_t s = 0;\n").append(body.c.indent(4)).append("    return s;\n}\n");
        return new Loop(f.toString(), tn, tm, globals, calls);
    }

    /** A loop with a new counter, in a block of its own; {@code outer} are the counters around it. */
    private Stmt loop(T type, Expr start, Expr bound, boolean nest, List<Counter> outer) {
        Counter i = new Counter((type == T.POINTER ? "p" : "i") + names++, type);
        List<Counter> in = new ArrayList<>(outer);
        in.add(i);
        int c = (rnd.nextInt(3) != 0 ? 1 : 2 + rnd.nextInt(6)) * (rnd.nextInt(3) == 0 ? 1 : -1);
        Stmt step = step(i, c);
        Cond stay = test(i, bound, c);
        int form = rnd.nextInt(7);   // 0-2 while, 3-4 do, 5 for, 6 for (;;)
        List<Stmt> body = new ArrayList<>();
        int accesses = 1 + rnd.nextInt(2);
        for (int a = 0; a < accesses; a++) {
            body.add(access(in));
        }
        if (nest) {
            body.add(rnd.nextInt(body.size() + 1), inner(i, outer));
        }
        if (form != 5) {
            // before the accesses more often than not: the index is then made from the stepped counter
            body.add(rnd.nextInt(3) != 0 ? 0 : rnd.nextInt(body.size() + 1), step);
        }
        if (rnd.nextInt(8) == 0) {
            Stmt second = step(i, rnd.nextInt(3) != 0 ? c : -c * 2);
            body.add(rnd.nextInt(body.size() + 1), rnd.nextBoolean() ? second : when(parity(in), second));
        }
        if (form == 6) {
            body.add(rnd.nextInt(body.size() + 1), leave(stay));
        } else if (rnd.nextInt(10) == 0) {
            body.add(rnd.nextInt(body.size() + 1), leave(test(i, constant(), c)));
        }
        String text = text(body).indent(4);
        String head = switch (form) {
            case 0, 1, 2 -> "while (" + stay.c + ") {\n" + text + "}";
            case 3, 4 -> "do {\n" + text + "} while (" + stay.c + ");";
            case 5 -> "for (; " + stay.c + "; " + step.c.substring(0, step.c.length() - 1) + ") {\n" + text + "}";
            default -> "for (;;) {\n" + text + "}";
        };
        boolean after = type != T.POINTER && rnd.nextInt(8) == 0;
        String first = type == T.POINTER ? "words + " + start.c : "(" + type.c + ")(" + start.c + ")";
        String c1 = "{\n    " + type.c + (type == T.POINTER ? "" : " ") + i.name + " = " + first + ";\n" + head.indent(4)
                + (after ? "    s = (uint16_t)(s * 3u + (uint16_t)" + i.name + ");\n" : "") + "}";
        return new Stmt(c1, e -> {
            e.values.put(i.name, type.wrap(start.v.of(e)));
            while (form >= 3 && form != 5 || stay.t.of(e)) {
                e.round();
                boolean left = false;
                for (Stmt s : body) {
                    if (!s.run.run(e)) {
                        left = true;
                        break;
                    }
                }
                if (left) {
                    break;
                }
                if (form == 5) {
                    step.run.run(e);
                } else if ((form == 3 || form == 4) && !stay.t.of(e)) {
                    break;
                }
            }
            return true;
        });
    }

    /**
     * The rows of the table one after another, upwards: what {@code Collapse} makes one loop, and
     * what comes close (a part of each row, a step that does not divide it, a step of two rows,
     * something done between the rows). Drawn freely, the loops are hardly ever that.
     */
    private Stmt table() {
        T type = rnd.nextBoolean() ? T.U8 : T.U16;
        int first = rnd.nextInt(3) != 0 ? 0 : rnd.nextInt(12);
        int last = rnd.nextInt(4) != 0 ? 12 : rnd.nextInt(13);
        int rowStep = rnd.nextInt(5) != 0 ? 1 : 2;
        int from = rnd.nextInt(5) != 0 ? 0 : rnd.nextInt(20);
        int to = rnd.nextInt(4) != 0 ? 20 : rnd.nextInt(21);
        int step = new int[] {1, 1, 1, 2, 3, 4, 5}[rnd.nextInt(7)];
        boolean words = rnd.nextBoolean();   // one array of words walked by rows, or the table
        Stmt element = words ? read("words[y * 20 + x]", e -> e.values.get("y") * 20 + e.values.get("x"), 300)
                : read("rows[y][x]", e -> e.values.get("x"), 20);
        boolean between = rnd.nextInt(5) == 0;
        boolean index = rnd.nextBoolean();   // the index itself as the counter: x from y to y + 20
        if (index) {
            Stmt e1 = read("words[x]", e -> e.values.get("x"), 300);
            String c = "for (" + type.c + " y = " + first * 20 + "; y < " + last * 20 + "; y += " + rowStep * 20 + ") {\n"
                    + "    for (" + type.c + " x = y; x < y + " + to + "; x += " + step + ") {\n" + e1.c.indent(8) + "    }\n"
                    + (between ? "    s ^= 5;\n" : "") + "}";
            return new Stmt(c, e -> rows(e, type, first * 20, last * 20, rowStep * 20, 0, to, step, true, e1));
        }
        String c = "for (" + type.c + " y = " + first + "; y < " + last + "; y += " + rowStep + ") {\n"
                + "    for (" + type.c + " x = " + from + "; x < " + to + "; x += " + step + ") {\n" + element.c.indent(8) + "    }\n"
                + (between ? "    s ^= 5;\n" : "") + "}";
        return new Stmt(c, e -> rows(e, type, first, last, rowStep, from, to, step, false, element));
    }

    private static boolean rows(Env e, T type, long first, long last, int rowStep, long from, long to, int step, boolean fromY, Stmt body) {
        for (long y = first; y < last; y = type.wrap(y + rowStep)) {
            e.round();
            e.values.put("y", y);
            for (long x = fromY ? y : from; x < (fromY ? y + to : to); x = type.wrap(x + step)) {
                e.round();
                e.values.put("x", x);
                body.run.run(e);
            }
        }
        return true;
    }

    /** The loop inside: over something of its own, from the outer counter, or over the outer counter's row. */
    private Stmt inner(Counter o, List<Counter> outer) {
        T type = rnd.nextBoolean() || o.type == T.POINTER ? T.U8 : o.type;
        Expr start = constant();
        Expr bound = constant();
        if (o.type != T.POINTER && rnd.nextInt(3) != 0) {
            int k = 1 + rnd.nextInt(20);
            start = variable(o.name, o.name);
            bound = new Expr("(" + o.name + " + " + k + ")", e -> e.values.get(o.name) + k);
        } else if (rnd.nextInt(3) == 0) {
            start = n;
        }
        List<Counter> around = new ArrayList<>(outer);
        around.add(o);
        return loop(type, start, bound, false, around);
    }

    private Stmt step(Counter i, int c) {
        String text;
        if (Math.abs(c) == 1 && rnd.nextInt(4) != 0) {
            text = i.name + (c > 0 ? "++;" : "--;");
        } else if (i.type == T.POINTER || rnd.nextBoolean()) {
            text = i.name + (c > 0 ? " += " : " -= ") + Math.abs(c) + ";";
        } else {
            text = i.name + " = (" + i.type.c + ")(" + i.name + (c > 0 ? " + " : " - ") + Math.abs(c) + ");";
        }
        return new Stmt(text, e -> {
            e.values.put(i.name, i.type.wrap(e.values.get(i.name) + c));
            return true;
        });
    }

    /** The loop stays while this holds: mostly a comparison that fits the direction of c, else any. */
    private Cond test(Counter i, Expr bound, int c) {
        String[] fitting = c > 0 ? new String[] {"!=", "<", "<="} : new String[] {"!=", ">", ">="};
        String op = rnd.nextInt(12) == 0 ? new String[] {"!=", "<", "<=", ">", ">=", "=="}[rnd.nextInt(6)] : fitting[rnd.nextInt(3)];
        Expr x = variable(i.name, i.name);
        Expr y = bound;
        if (i.type == T.POINTER) {
            y = new Expr("words + " + bound.c, e -> T.POINTER.wrap(bound.v.of(e)));
        }
        Expr right = y;
        Test t = e -> {
            long a = x.v.of(e);
            long b = right.v.of(e);
            return switch (op) {
                case "!=" -> a != b;
                case "<" -> a < b;
                case "<=" -> a <= b;
                case ">" -> a > b;
                case ">=" -> a >= b;
                default -> a == b;
            };
        };
        if (rnd.nextInt(5) != 0) {
            return new Cond(x.c + " " + op + " " + y.c, t);
        }
        String swapped = op.startsWith("<") ? op.replace('<', '>') : op.replace('>', '<');
        return new Cond(y.c + " " + swapped + " " + x.c, t);
    }

    private Cond parity(List<Counter> in) {
        Counter i = in.getLast();
        if (i.type == T.POINTER) {
            return new Cond("(" + n.c + " & 1) != 0", e -> (e.values.get("n") & 1) != 0);
        }
        return new Cond("(" + i.name + " & 1) != 0", e -> (e.values.get(i.name) & 1) != 0);
    }

    private static Stmt when(Cond c, Stmt s) {
        return new Stmt("if (" + c.c + ") {\n" + s.c.indent(4) + "}", e -> !c.t.of(e) || s.run.run(e));
    }

    private static Stmt leave(Cond stay) {
        return new Stmt("if (!(" + stay.c + ")) {\n    break;\n}", stay.t::of);
    }

    /** Reads (now and then changes) an element whose index is made from the innermost counter. */
    private Stmt access(List<Counter> in) {
        Counter i = in.getLast();
        long k = rnd.nextInt(3) != 0 ? 0 : rnd.nextInt(9) - 4;
        String plus = k == 0 ? "" : k > 0 ? " + " + k : " - " + -k;
        if (i.type == T.POINTER) {
            return read(i.name + "[" + k + "]", e -> e.values.get(i.name) + k, 300);
        }
        Counter o = in.getFirst();
        if (o != i && o.type != T.POINTER && rnd.nextInt(3) == 0) {
            // an element of the outer counter's row
            return read("rows[" + o.name + "][" + i.name + "]",
                    e -> e.values.get(o.name) < 0 || e.values.get(o.name) >= 12 ? -1 : e.values.get(i.name), 20);
        }
        Expr index = switch (rnd.nextInt(8)) {
            case 0, 1 -> new Expr("(uint8_t)(" + i.name + plus + ")", e -> e.values.get(i.name) + k & 0xFF);
            case 2 -> {
                int f = 2 + rnd.nextInt(6);
                yield new Expr(i.name + " * " + f + plus, e -> e.values.get(i.name) * f + k);
            }
            default -> new Expr(i.name + plus, e -> e.values.get(i.name) + k);
        };
        Arr a = switch (rnd.nextInt(5)) {
            case 0 -> new Arr("bytes[%s]", 300);
            case 1, 2 -> new Arr("words[%s]", 300);
            default -> new Arr("bigs[%s].v", bigLength);
        };
        if (!a.access.startsWith("bigs") && rnd.nextInt(8) == 0) {
            Stmt r = read(a.access.formatted(index.c), index.v, a.length);
            return new Stmt(a.access.formatted(index.c) + " ^= 1;\n" + r.c, r.run);
        }
        return read(a.access.formatted(index.c), index.v, a.length);
    }

    private Stmt read(String element, Value index, int length) {
        String c = rnd.nextInt(3) == 0 ? "s = (uint16_t)(s * 3u + " + element + ");" : "s += " + element + ";";
        return new Stmt(c, e -> {
            long x = index.of(e);
            if (x < 0 || x >= length) {
                throw new Undefined();
            }
            return true;
        });
    }

    private Expr constant() {
        int k = CONSTANTS[rnd.nextInt(CONSTANTS.length)];
        return new Expr("" + k, e -> k);
    }

    private static Expr variable(String c, String name) {
        return new Expr(c, e -> e.values.get(name));
    }

    private static String text(List<Stmt> body) {
        StringJoiner s = new StringJoiner("\n");
        body.forEach(b -> s.add(b.c));
        return s.toString();
    }
}
