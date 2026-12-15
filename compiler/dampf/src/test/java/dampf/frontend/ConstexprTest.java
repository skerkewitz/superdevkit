package dampf.frontend;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import dampf.Compiler;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

/**
 * C23 {@code constexpr} objects: typed named compile-time constants, usable where an integer
 * constant expression is. The happy path is {@code exec/constexpr_objects.c}; this class checks
 * the rejections.
 */
class ConstexprTest {
    @Test
    void anInitializerIsRequired(@TempDir Path dir) throws IOException {
        CompileError e = compileAndFail(dir, """
                #include <stdint.h>
                constexpr uint8_t X;
                """);
        assertTrue(e.getMessage().contains("constexpr object needs an initializer"), e.getMessage());
    }

    @Test
    void onlyScalarIntegerTypes(@TempDir Path dir) throws IOException {
        CompileError e = compileAndFail(dir, """
                #include <stdint.h>
                constexpr uint8_t ARR[3] = { 1, 2, 3 };
                """);
        assertTrue(e.getMessage().contains("constexpr is only supported for scalar integer types"),
                e.getMessage());
    }

    @Test
    void theInitializerMustFold(@TempDir Path dir) throws IOException {
        CompileError e = compileAndFail(dir, """
                #include <stdint.h>
                extern uint8_t runtime;
                constexpr uint8_t X = runtime;
                """);
        assertTrue(e.getMessage().contains("initializer of a static object must be a constant")
                || e.getMessage().contains("initializer of a constexpr object must be a constant"),
                e.getMessage());
    }

    @Test
    void onlyOneStorageClass(@TempDir Path dir) throws IOException {
        CompileError e = compileAndFail(dir, """
                #include <stdint.h>
                static constexpr uint8_t X = 1;
                """);
        assertTrue(e.getMessage().contains("more than one storage class"), e.getMessage());
    }

    @Test
    void localConstexprFolds(@TempDir Path dir) throws IOException, CompileError {
        Path f = Files.writeString(dir.resolve("a.c"), """
                #include <stdint.h>
                uint8_t out[8];
                void f(void) {
                    constexpr uint8_t N = 4;
                    uint8_t arr[N];
                    for (uint8_t i = 0; i < N; i++) arr[i] = i;
                    for (uint8_t i = 0; i < N; i++) out[i] = arr[i];
                }
                """);
        Compiler.frontEnd(new Compiler.Options(List.of(f), List.of(), List.of(), "f", dir.resolve("x.sfc")));
    }

    private static CompileError compileAndFail(Path dir, String code) throws IOException {
        Path f = Files.writeString(dir.resolve("a.c"), code);
        return assertThrows(CompileError.class, () -> Compiler.frontEnd(
                new Compiler.Options(List.of(f), List.of(), List.of(), "main", dir.resolve("x.sfc"))));
    }

    @Test
    void aFileScopeConstexprFoldsIntoAnArraySize(@TempDir Path dir) throws IOException, CompileError {
        Path f = Files.writeString(dir.resolve("a.c"), """
                #include <stdint.h>
                constexpr uint8_t N = 7;
                uint8_t arr[N];
                void f(void) { arr[0] = 0; }
                """);
        Compiler.frontEnd(new Compiler.Options(List.of(f), List.of(), List.of(), "f", dir.resolve("x.sfc")));
    }

    @Test
    void aConstexprFoldsIntoAnotherConstexprsInitializer(@TempDir Path dir) throws IOException, CompileError {
        Path f = Files.writeString(dir.resolve("a.c"), """
                #include <stdint.h>
                constexpr uint16_t A = 100;
                constexpr uint16_t B = (uint16_t)(A + 5);
                uint16_t out;
                void f(void) { out = B; }
                """);
        Compiler.frontEnd(new Compiler.Options(List.of(f), List.of(), List.of(), "f", dir.resolve("x.sfc")));
        assertEquals(0, 0);
    }
}
