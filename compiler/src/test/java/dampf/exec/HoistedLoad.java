package dampf.exec;

import dampf.ast.Program;
import dampf.mir.Block;
import dampf.mir.Instr;
import dampf.mir.Interpreter;
import dampf.mir.Lower;
import dampf.mir.MFunction;
import dampf.mir.MModule;
import dampf.mir.Optimizer;
import dampf.mir.Printer;
import dampf.mir.Ranges;
import dampf.mir.Value;
import dampf.util.PassLimit;
import java.util.ArrayList;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.StringJoiner;

/**
 * Recognises the one access outside its object that {@code dev/random_soak.sh} counts apart:
 * {@code Licm} moves a load of a global out of a loop body that may never run, so the ROM reads
 * where the program does not, and nobody uses the value. (Such a read can also reach a hardware
 * register; docs/testing.md, Random programs.) Not by its message: a program counts only if
 * <ul>
 * <li>every access outside an object is a load, and the program's values are the PC's with any
 *     number in place of what these loads read;</li>
 * <li>the pass application that brings in each of them is one of {@code Licm} (bisected with
 *     {@link PassLimit}).</li>
 * </ul>
 */
final class HoistedLoad {
    static final String MESSAGE = "an access outside its object: ";

    private final Program program;
    private final String entry;
    private final List<Observed> globals;
    private final Map<String, Long> pc;

    private HoistedLoad(Program program, String entry, List<Observed> globals, Map<String, Long> pc) {
        this.program = program;
        this.entry = entry;
        this.globals = globals;
        this.pc = pc;
    }

    /**
     * The pass applications ("Licm on f") if the exception the optimized MIR ended with is that
     * known load, or the first of several; null if it is anything else.
     */
    static String explain(IllegalStateException e, Program program, String entry, List<Observed> globals, Map<String, Long> pc) {
        if (e.getMessage() == null || !e.getMessage().startsWith(MESSAGE)) {
            return null;
        }
        HoistedLoad h = new HoistedLoad(program, entry, globals, pc);
        PassLimit all = new PassLimit(Long.MAX_VALUE, "");
        Set<String> places = new LinkedHashSet<>();
        while (true) {
            Outcome o = h.run(all, places, 0);
            if (o.values != null) {
                break;
            }
            if (o.place == null || !places.add(o.place)) {
                return null;
            }
        }
        if (!pc.equals(h.run(all, places, 0).values) || !pc.equals(h.run(all, places, -1).values)) {
            return null;   // the value is used
        }
        StringJoiner passes = new StringJoiner(", ");
        for (String place : places) {
            String pass = h.pass(place, places, all.applied());
            if (pass == null || !pass.startsWith("Licm on ")) {
                return null;
            }
            passes.add(pass);
        }
        return passes.toString();
    }

    /** The pass application that brings in the load at this place, beside the others; null if there is none. */
    private String pass(String place, Set<String> places, long applications) {
        Set<String> others = new LinkedHashSet<>(places);
        others.remove(place);
        long right = 0;
        long wrong = applications;
        if (place.equals(run(new PassLimit(right, ""), others, 0).place)) {
            return null;   // the program itself
        }
        String last = null;
        while (wrong - right > 1) {
            PassLimit middle = new PassLimit((right + wrong) / 2, "");
            if (place.equals(run(middle, others, 0).place)) {
                wrong = middle.applied();
                last = middle.last();
            } else {
                right = middle.applied();
            }
        }
        return last;
    }

    /** The values after a run, or (values null) the place in the source of the load that ended it; both null: something else. */
    private record Outcome(Map<String, Long> values, String place) {}

    /**
     * Runs the MIR optimized up to the limit. A load outside its object at one of these places
     * reads inside it instead, and its users get x.
     */
    private Outcome run(PassLimit limit, Set<String> places, long x) {
        MModule m = Lower.lower(program);
        Optimizer.run(m, false, true, limit);
        while (true) {
            Interpreter in = new Interpreter(m, 200_000_000L);
            in.observe(Ranges.checker(m));
            try {
                return new Outcome(MirRunner.values(in, program, entry, globals), null);
            } catch (IllegalStateException e) {
                List<Instr.Load> loads = find(m, e.getMessage());
                if (loads.isEmpty()) {
                    return new Outcome(null, null);
                }
                String place = loads.getFirst().pos() + " " + loads.getFirst().type();
                if (!places.contains(place)) {
                    return new Outcome(null, place);
                }
                for (Instr.Load load : loads) {
                    if (!replace(m, load, x)) {
                        return new Outcome(null, place);
                    }
                }
            }
        }
    }

    /**
     * The loads of an interpreter's message. Several if a pass copied the code: then all of them are
     * replaced, and if the value of one is used, the results differ and the program fails.
     */
    private static List<Instr.Load> find(MModule m, String message) {
        List<Instr.Load> found = new ArrayList<>();
        for (MFunction f : m.functions()) {
            for (Block b : f.blocks()) {
                for (Instr i : b.instrs()) {
                    if (i instanceof Instr.Load l && l.pos() != null && message != null
                            && message.startsWith(MESSAGE + Printer.instr(l) + " at offset ") && message.endsWith("(" + l.pos() + ")")) {
                        found.add(l);
                    }
                }
            }
        }
        return found;
    }

    /** Makes the load read the start of its object and gives x to its users; false if the object is no global. */
    private static boolean replace(MModule m, Instr.Load load, long x) {
        Value object = load.op(0);
        while (object instanceof Instr.PtrAdd p) {
            object = p.op(0);
        }
        if (!(object instanceof Value.GlobalAddr)) {
            return false;
        }
        load.setOp(0, object);
        Value other = new Value.Const(load.type(), load.type().wrap(x));
        for (MFunction f : m.functions()) {
            for (Block b : f.blocks()) {
                for (Instr i : b.instrs()) {
                    for (int n = 0; n < i.operands().size(); n++) {
                        if (i.op(n) == load) {
                            i.setOp(n, other);
                        }
                    }
                }
            }
        }
        return true;
    }
}
