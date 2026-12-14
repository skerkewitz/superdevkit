/* The functions written in assembly (DAMPF_ASM) of a program, for LirDump: what dampf.Compiler hands
 * from them to Lower, Reachable, VariableBanks and MirCodeGen. Lives in `dampf` because AsmFunctions
 * is package-private. The roots and the names in the assembly come from dampf.Compiler's own private
 * methods, so the dump cannot drift away from what dampf does.
 */

package dampf;

import dampf.ast.Function;
import dampf.ast.Program;
import dampf.backend.MirCodeGen;
import java.lang.reflect.Method;
import java.nio.file.Path;
import java.util.Collection;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.Set;

public final class AsmPrograms {
    private final Function entry;
    private final Collection<AsmFunctions.Asm> functions;

    private AsmPrograms(Function entry, Collection<AsmFunctions.Asm> functions) {
        this.entry = entry;
        this.functions = functions;
    }

    public static AsmPrograms of(Program program, Function entry) throws Exception {
        Compiler.Options options = new Compiler.Options(List.of(), List.of(), List.of(), entry.name(), Path.of("unused.sfc"));
        return new AsmPrograms(entry, AsmFunctions.collect(program, options, entry).values());
    }

    /** The bytes of locals of each function, by label, for Lower. */
    public Map<String, Integer> locals() {
        Map<String, Integer> out = new HashMap<>();
        functions.forEach(a -> out.put(a.function().label(), a.result().localsBytes()));
        return out;
    }

    /** What Reachable starts from; {@code handlers}: the labels of the interrupt handlers. */
    public Set<String> roots(Collection<String> handlers) throws Exception {
        Method m = Compiler.class.getDeclaredMethod("roots", Function.class, Collection.class, Collection.class);
        return strings(m, entry, handlers, functions);
    }

    /** The C symbols the assembly names: those variables stay in bank $7E. */
    public Set<String> named() throws Exception {
        return strings(Compiler.class.getDeclaredMethod("asmSymbols", Collection.class), functions);
    }

    @SuppressWarnings("unchecked")
    private static Set<String> strings(Method m, Object... arguments) throws Exception {
        m.setAccessible(true);
        return (Set<String>) m.invoke(null, arguments);
    }

    public void tell(MirCodeGen gen) {
        functions.forEach(a -> gen.asm(a.function().label(), a.paramSymbols(), a.result().best(), a.result().worst()));
    }

    /** The assembly files' texts, each a module for the linker. */
    public List<String> texts() {
        return functions.stream().map(AsmFunctions.Asm::text).filter(Objects::nonNull).toList();
    }
}
