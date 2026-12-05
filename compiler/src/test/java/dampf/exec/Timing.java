package dampf.exec;

import static org.junit.jupiter.api.Assertions.assertTrue;

import dampf.Compiler;
import java.io.IOException;

/**
 * Checks the static timing against the emulator: every call of every function and runtime
 * routine lies within its bounds, and test_main as a whole too.
 */
final class Timing {
    private Timing() {}

    static void check(Compiler.Result r, EmulatorRunner emulator, String what) throws IOException {
        long[] b = r.timing().get("_test_main");
        long measured = emulator.masterCyclesOf(r.rom(), "_test_main");
        assertTrue(b[0] <= measured, what + ": test_main took " + measured + " master cycles, the best case says " + b[0]);
        assertTrue(b[1] < 0 || measured <= b[1], what + ": test_main took " + measured + " master cycles, the worst case says " + b[1]);
        EmulatorRunner.CallCheck calls = emulator.checkCalls(r.rom(), r.timing(), budgets(r));
        assertTrue(calls.wrong().isEmpty(), what + ": calls outside their static bounds or over their budget: " + calls.wrong());
    }

    /** Each function's {@code DAMPF_BUDGET} in master cycles, by its assembly label, for the emulator check. */
    static java.util.Map<String, Long> budgets(Compiler.Result r) {
        java.util.Map<String, Long> out = new java.util.HashMap<>();
        for (dampf.ast.Function f : r.program().functions()) {
            if (f.budget() != null) {
                out.put(f.label(), f.budget());
            }
        }
        return out;
    }
}
