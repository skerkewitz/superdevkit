import dampf.frontend.CompileError;
import dampf.frontend.Preprocessor;
import dampf.frontend.SystemHeaders;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.stream.Stream;

/**
 * Prints what dampf's preprocessor gives for every case of compiler/dampfr/frontend/fixtures/preprocess/cases.txt,
 * the record that frontend/tests/preprocess_cases.rs holds dampfr's preprocessor to once dampf is gone
 * (ADR-6HK7SJB9): for each case a line {@code //// name}, then the text, or the error as dampf prints it, with
 * the case's folder written {@code <dir>} and the folder of dampf's own headers {@code <headers>}. A case where
 * dampf's preprocessor itself crashes gets no entry: the test holds those to dampfr's error. Run once while dampf
 * exists, from the repository's top folder, after ./gradlew :dampf:classes:
 *
 *   java -Ddampf.include=compiler/dampf/src/main/resources/dampf/include \
 *       -cp compiler/dampf/build/classes/java/main:compiler/dampf/build/resources/main \
 *       compiler/dampfr/codegen/java-side/PreprocessCases.java > compiler/dampfr/frontend/fixtures/preprocess/expected.txt
 *
 * Each case is written into a folder of its own next to a copy of fixtures/preprocess/files, with LF line ends,
 * and gets its {@code inc} folder as the one include folder and the definitions after its name, as
 * codegen/java-side/PreprocessDump.java does for dampfrPreprocessDiff.
 */
public class PreprocessCases {
    public static void main(String[] args) throws IOException {
        Path fixtures = Path.of("compiler/dampfr/frontend/fixtures/preprocess");
        Path headers = SystemHeaders.directory();
        Path dir = Files.createTempDirectory("preprocess-cases");
        try (Stream<Path> s = Files.walk(fixtures.resolve("files"))) {
            for (Path f : s.filter(Files::isRegularFile).toList()) {
                Path to = dir.resolve(fixtures.resolve("files").relativize(f).toString());
                Files.createDirectories(to.getParent());
                Files.write(to, Files.readAllBytes(f));
            }
        }
        StringBuilder out = new StringBuilder("""
                # What dampf's preprocessor gives for each case of cases.txt, as dampfr's must give it (ADR-6HK7SJB9): the
                # text, or the error, with the case's folder as <dir> and that of dampf's own headers as <headers>. Written
                # once from dampf by codegen/java-side/PreprocessCases.java; never edit it by hand.
                """);
        String[] parts = Files.readString(fixtures.resolve("cases.txt")).split("(?m)^//// ");
        for (int k = 1; k < parts.length; k++) {
            int end = parts[k].indexOf('\n');
            String[] head = parts[k].substring(0, end).split(" \\| ");
            String name = head[0].strip();
            Path source = dir.resolve(name + ".c");
            Files.writeString(source, parts[k].substring(end + 1));
            String text;
            try {
                text = new Preprocessor(headers, List.of(dir.resolve("inc")), Stream.of(head).skip(1).toList()).run(source);
            } catch (CompileError e) {
                text = e.diagnostics().getFirst() + "\n";
            } catch (RuntimeException e) {
                System.err.println(name + ": dampf's preprocessor crashes (" + e + "); no entry");
                continue;
            }
            out.append("//// ").append(name).append('\n')
                    .append(text.replace(dir.toString(), "<dir>").replace(headers.toString(), "<headers>"));
        }
        System.out.print(out);
    }
}
