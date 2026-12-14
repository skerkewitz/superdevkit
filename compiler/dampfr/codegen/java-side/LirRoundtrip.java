/* Java-side driver for the dampfrLirTextDiff harness.
 *
 * Reads one .s file of LIR text, parses it with `dampf.lir.LParser`, prints it back with
 * `dampf.lir.LPrinter`, and writes the result to stdout. dampfr does the same with its
 * own parser/printer; a byte-for-byte diff decides.
 *
 * Exit codes:
 *   0   success, LIR text on stdout
 *   1   hard failure (parse error on this sample — a bug or an unsupported directive)
 *
 * Compiled once by the harness against compiler/dampf/build/classes/java/main and the antlr4-runtime
 * jar; invoked once per sample.
 */

import dampf.lir.LParser;
import dampf.lir.LPrinter;
import dampf.lir.LUnit;

import java.nio.file.Files;
import java.nio.file.Path;

public final class LirRoundtrip {
    public static void main(String[] args) {
        if (args.length < 1) {
            System.err.println("usage: LirRoundtrip <file.s>");
            System.exit(1);
            return;
        }
        Path source = Path.of(args[0]);
        String text;
        try {
            text = Files.readString(source);
        } catch (Exception e) {
            System.err.println("read " + source + ": " + e);
            System.exit(1);
            return;
        }
        LUnit unit;
        try {
            unit = LParser.parse(text);
        } catch (Exception e) {
            System.err.println("parse " + source + ": " + e.getMessage());
            System.exit(1);
            return;
        }
        System.out.print(LPrinter.print(unit));
    }
}
