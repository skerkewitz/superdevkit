package dampf.emu;

import static org.junit.jupiter.api.Assertions.assertTrue;
import static org.junit.jupiter.api.Assumptions.assumeTrue;

import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import java.io.IOException;
import java.io.InputStream;
import java.net.URI;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import org.junit.jupiter.api.Test;

/**
 * The SPC700 against the SingleStepTests SPC700 suite (https://github.com/SingleStepTests/spc700,
 * MIT licence): per opcode, random starting states, one instruction each, with the state after it
 * and every bus cycle.
 *
 * <p>Checked: registers, flags and memory after the instruction, and every cycle in order: a read
 * or a write and its address, or an idle cycle. Dummy reads are in that, which the timers need (a
 * read of a counter clears it).
 *
 * <p>Runs with {@code ./gradlew test -PcpuTests} (or {@code -PcpuTests=N}: N tests per opcode,
 * default 300), as {@link CpuSingleStepTest}. The first ~200 KB of each opcode's file are
 * downloaded once into ~/.cache/dampf/spc700-tests.
 */
class Spc700SingleStepTest {
    private static final String URL = "https://raw.githubusercontent.com/SingleStepTests/spc700/main/v1/";
    private static final Path CACHE = Path.of(System.getProperty("user.home"), ".cache", "dampf", "spc700-tests");

    /** 64 KB of RAM; the cycles as "r addr", "w addr" or "i". */
    private static final class TestBus implements Spc700.SpcBus {
        final Map<Integer, Integer> ram = new HashMap<>();
        final List<String> cycles = new ArrayList<>();

        @Override
        public int read(int address) {
            cycles.add("r " + address);
            return ram.getOrDefault(address, 0);
        }

        @Override
        public void write(int address, int value) {
            cycles.add("w " + address);
            ram.put(address, value);
        }

        @Override
        public void idle() {
            cycles.add("i");
        }
    }

    @Test
    void everyOpcodeMatchesTheSuite() throws Exception {
        String count = System.getProperty("dampf.cpuTests");
        assumeTrue(count != null, "set -PcpuTests to run");
        int perOpcode = Integer.parseInt(count);
        ObjectMapper json = new ObjectMapper();
        List<String> failures = new ArrayList<>();
        int run = 0;
        for (int op = 0; op < 256; op++) {
            List<String> lines = tests(op);
            int failed = 0;
            String first = null;
            for (int t = 0; t < Math.min(perOpcode, lines.size()); t++) {
                JsonNode test = json.readTree(lines.get(t));
                String problem = runOne(test);
                run++;
                if (problem != null) {
                    failed++;
                    if (first == null) {
                        first = test.get("name").asText() + ": " + problem;
                    }
                }
            }
            if (failed > 0) {
                failures.add(String.format("%02X: %d failed, first %s", op, failed, first));
            }
        }
        System.out.println("SPC700 tests run: " + run + ", opcodes failing: " + failures.size());
        failures.forEach(System.out::println);
        assertTrue(failures.isEmpty(), failures.size() + " opcode(s) fail:\n" + String.join("\n", failures));
    }

    /** null if the test passes, otherwise what differs. */
    static String runOne(JsonNode test) {
        JsonNode in = test.get("initial");
        JsonNode out = test.get("final");
        TestBus bus = new TestBus();
        for (JsonNode cell : in.get("ram")) {
            bus.ram.put(cell.get(0).asInt(), cell.get(1).asInt());
        }
        Spc700 cpu = new Spc700(bus);
        cpu.a = in.get("a").asInt();
        cpu.x = in.get("x").asInt();
        cpu.y = in.get("y").asInt();
        cpu.sp = in.get("sp").asInt();
        cpu.pc = in.get("pc").asInt();
        cpu.setPsw(in.get("psw").asInt());
        try {
            cpu.step();
        } catch (RuntimeException e) {
            return e.toString();
        }
        StringBuilder diff = new StringBuilder();
        check(diff, "pc", cpu.pc, out.get("pc").asInt());
        check(diff, "a", cpu.a, out.get("a").asInt());
        check(diff, "x", cpu.x, out.get("x").asInt());
        check(diff, "y", cpu.y, out.get("y").asInt());
        check(diff, "sp", cpu.sp, out.get("sp").asInt());
        check(diff, "psw", cpu.psw(), out.get("psw").asInt());
        for (JsonNode cell : out.get("ram")) {
            int address = cell.get(0).asInt();
            check(diff, String.format("ram[%04X]", address), bus.ram.getOrDefault(address, 0), cell.get(1).asInt());
        }
        List<String> expected = new ArrayList<>();
        for (JsonNode cyc : test.get("cycles")) {
            String kind = cyc.get(2).asText();
            expected.add(kind.equals("wait") ? "i" : kind.charAt(0) + " " + cyc.get(0).asInt());
        }
        if (!expected.equals(bus.cycles)) {
            diff.append(" cycles=").append(bus.cycles).append(" (expected ").append(expected).append(')');
        }
        check(diff, "cycle count", (int) cpu.cycles, expected.size());
        return diff.isEmpty() ? null : diff.toString().strip();
    }

    private static void check(StringBuilder diff, String what, int got, int expected) {
        if (got != expected) {
            diff.append(String.format(" %s=%X (expected %X)", what, got, expected));
        }
    }

    /** The complete test objects from the cached start of the opcode's file. */
    private static List<String> tests(int op) throws IOException, InterruptedException {
        Files.createDirectories(CACHE);
        Path file = CACHE.resolve(String.format("%02x.part.json", op));
        if (!Files.exists(file)) {
            HttpRequest req = HttpRequest.newBuilder(URI.create(URL + String.format("%02x.json", op)))
                    .header("Range", "bytes=0-199999").build();
            HttpResponse<InputStream> r = HttpClient.newHttpClient().send(req, HttpResponse.BodyHandlers.ofInputStream());
            try (InputStream body = r.body()) {
                Files.write(file, body.readAllBytes());
            }
        }
        // the file is one JSON array on one line: split it into its objects, dropping the last
        // one, which the range cut off
        String raw = Files.readString(file, StandardCharsets.UTF_8);
        List<String> objects = new ArrayList<>();
        int depth = 0;
        int start = -1;
        boolean inString = false;
        for (int i = 0; i < raw.length(); i++) {
            char ch = raw.charAt(i);
            if (inString) {
                if (ch == '"') {
                    inString = false;
                }
                continue;
            }
            switch (ch) {
                case '"' -> inString = true;
                case '{' -> {
                    if (depth++ == 0) {
                        start = i;
                    }
                }
                case '}' -> {
                    if (--depth == 0) {
                        objects.add(raw.substring(start, i + 1));
                    }
                }
                default -> { }
            }
        }
        return objects;
    }
}
