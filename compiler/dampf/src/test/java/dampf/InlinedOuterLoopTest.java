package dampf;

import static org.junit.jupiter.api.Assertions.assertTrue;

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.Map;
import java.util.regex.Matcher;
import java.util.regex.Pattern;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

/**
 * The outer loop of a function with an inlined callee that writes a struct in an inner loop
 * keeps its induction variable in X or Y, not in the frame (ADR-6GC705EG, kit finding 20 of
 * Blubber Blasen). The reproducer runs as an execution test as well
 * ({@code exec/inlined_outer_loop.c}), which checks that the two forms compute the same result.
 */
class InlinedOuterLoopTest {
    @TempDir
    Path tmp;

    private static final Path PROGRAM = Path.of("compiler/dampf/src/test/resources/exec/inlined_outer_loop.c");

    @Test
    void theOuterLoopKeepsIndexInRegister() throws Exception {
        // predict is called twice in test_main, so the inliner keeps it. The outer-loop test
        // in predict compares the byte offset of e against SLOTS * sizeof(Enemy) - sizeof(Enemy) = 148 (= $94).
        Compiler.Result r = Compiler.compile(new Compiler.Options(List.of(PROGRAM), List.of(), List.of(), "test_main",
                tmp.resolve("io.sfc"), Map.of(), Compiler.Backend.MIR));
        String predict = body(String.join("\n", r.assembly()), "_predict");
        assertTrue(Pattern.compile("^\\s*cpy\\s+#\\$0094\\b", Pattern.MULTILINE).matcher(predict).find(),
                "expected cpy #$0094 in _predict's outer loop (ADR-6GC705EG):\n" + predict);
        // the frame reload form must not come back: "lda z:dampf_frame+N / cmp #$0094" is the
        // shape the parts plan is meant to replace
        assertTrue(!Pattern.compile("lda\\s+z:dampf_frame\\+\\d+[^\\n]*\\n\\s*cmp\\s+#\\$0094",
                        Pattern.MULTILINE).matcher(predict).find(),
                "the lda/cmp outer-loop form came back:\n" + predict);
    }

    /** The code of a function from the written assembly: from .proc <name> to .endproc. */
    private static String body(String asm, String name) {
        int start = asm.indexOf(".proc " + name);
        if (start < 0) {
            throw new AssertionError(".proc " + name + " not found");
        }
        int end = asm.indexOf(".endproc", start);
        return asm.substring(start, end < 0 ? asm.length() : end);
    }
}
