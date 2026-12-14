package dampf.emu;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;
import static org.junit.jupiter.api.Assumptions.assumeTrue;

import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import dampf.util.Processes;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Random;
import java.util.TreeSet;
import java.util.concurrent.TimeUnit;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

/**
 * Rachael's SPC700 (lib/rachael/spc700.c, ADR-6G3QXFJ0), built by the host's C compiler, runs the
 * same instructions as dampf's ({@link Spc700}), which the SingleStepTests suite checks: on random
 * states, 200 per opcode, the registers, the flags, the memory and every bus cycle must be the same.
 * With {@code -PcpuTests} it runs the suite itself too, as {@link Spc700SingleStepTest} does. And
 * her APU (lib/rachael/apu.c) runs small programs: timer 0 counts at its target, the DSP takes
 * $F2/$F3, CONTROL clears the ports from the CPU, and the boot ROM's area counts its reads.
 */
class RachaelSpc700Test {
    private static final int PER_OPCODE = 200;

    @TempDir
    Path tmp;

    private Path runner() throws IOException {
        Path exe = tmp.resolve("spc700_run");
        Processes.check(Path.of("."), Duration.ofMinutes(1), List.of("cc", "-std=c99", "-O1", "-Wall", "-Wextra", "-Werror",
                "-I", "lib/include", "-I", "lib/rachael", "compiler/dampf/src/test/resources/rachael/spc700_run.c",
                "lib/rachael/spc700.c", "-o", exe.toString()));
        return exe;
    }

    /** The runner's output for these input lines, one line each. */
    private List<String> run(Path exe, List<String> input) throws IOException, InterruptedException {
        Path in = tmp.resolve("tests.txt");
        Files.write(in, input);
        Path out = tmp.resolve("results.txt");
        Process p = new ProcessBuilder(exe.toString()).redirectInput(in.toFile()).redirectOutput(out.toFile())
                .redirectErrorStream(false).start();
        assertTrue(p.waitFor(5, TimeUnit.MINUTES), "the runner did not finish");
        assertEquals(0, p.exitValue(), "the runner's exit status");
        return Files.readAllLines(out, StandardCharsets.UTF_8);
    }

    /** A bus of 64 KB whose cells take a random value when first touched; it notes them and the cycles. */
    private static final class RandomBus implements Spc700.SpcBus {
        final Map<Integer, Integer> initial = new LinkedHashMap<>();
        final Map<Integer, Integer> ram = new LinkedHashMap<>();
        final List<String> cycles = new ArrayList<>();
        final Random random;

        RandomBus(Random random) {
            this.random = random;
        }

        private int cell(int address) {
            return ram.computeIfAbsent(address, a -> {
                int v = random.nextInt(256);
                initial.put(a, v);
                return v;
            });
        }

        @Override
        public int read(int address) {
            cycles.add("r " + address);
            return cell(address);
        }

        @Override
        public void write(int address, int value) {
            cycles.add("w " + address);
            cell(address);
            ram.put(address, value);
        }

        @Override
        public void idle() {
            cycles.add("i");
        }
    }

    private static String input(int a, int x, int y, int sp, int pc, int psw, Map<Integer, Integer> cells, Iterable<Integer> report) {
        StringBuilder b = new StringBuilder();
        b.append(a).append(' ').append(x).append(' ').append(y).append(' ').append(sp).append(' ').append(pc).append(' ').append(psw);
        b.append(' ').append(cells.size());
        cells.forEach((k, v) -> b.append(' ').append(k).append(' ').append(v));
        List<Integer> r = new ArrayList<>();
        report.forEach(r::add);
        b.append(' ').append(r.size());
        r.forEach(k -> b.append(' ').append(k));
        return b.toString();
    }

    private static String output(int a, int x, int y, int sp, int pc, int psw, long cycles, List<Integer> values, List<String> trace) {
        StringBuilder b = new StringBuilder();
        b.append(a).append(' ').append(x).append(' ').append(y).append(' ').append(sp).append(' ').append(pc).append(' ').append(psw)
                .append(' ').append(cycles).append(';');
        for (int i = 0; i < values.size(); i++) {
            b.append(i == 0 ? "" : " ").append(values.get(i));
        }
        return b.append(';').append(String.join(",", trace)).toString();
    }

    @Test
    void runsAsDampfsSpc700OnRandomStates() throws Exception {
        Path exe = runner();
        List<String> input = new ArrayList<>();
        List<String> expected = new ArrayList<>();
        List<Integer> opcodes = new ArrayList<>();
        for (int op = 0; op < 256; op++) {
            Random random = new Random(0x5C700L * 256 + op);
            for (int t = 0; t < PER_OPCODE; t++) {
                RandomBus bus = new RandomBus(random);
                int pc = random.nextInt(0x10000);
                bus.initial.put(pc, op);
                bus.ram.put(pc, op);
                Spc700 cpu = new Spc700(bus);
                int a = random.nextInt(256), x = random.nextInt(256), y = random.nextInt(256), sp = random.nextInt(256);
                int psw = random.nextInt(256);
                cpu.a = a;
                cpu.x = x;
                cpu.y = y;
                cpu.sp = sp;
                cpu.pc = pc;
                cpu.setPsw(psw);
                cpu.step();
                TreeSet<Integer> touched = new TreeSet<>(bus.ram.keySet());
                List<Integer> values = touched.stream().map(bus.ram::get).toList();
                input.add(input(a, x, y, sp, pc, psw, bus.initial, touched));
                expected.add(output(cpu.a, cpu.x, cpu.y, cpu.sp, cpu.pc, cpu.psw(), cpu.cycles, values, bus.cycles));
                opcodes.add(op);
            }
        }
        List<String> got = run(exe, input);
        assertEquals(expected.size(), got.size(), "a line per test");
        Map<Integer, String> failures = new LinkedHashMap<>();
        for (int i = 0; i < expected.size(); i++) {
            if (!expected.get(i).equals(got.get(i))) {
                failures.putIfAbsent(opcodes.get(i), String.format("%02X: %s%n  dampf:   %s%n  Rachael: %s", opcodes.get(i),
                        input.get(i), expected.get(i), got.get(i)));
            }
        }
        assertTrue(failures.isEmpty(), failures.size() + " opcode(s) differ, the first test of each:\n"
                + String.join("\n", failures.values()));
    }

    @Test
    void everyOpcodeMatchesTheSuite() throws Exception {
        String count = System.getProperty("dampf.cpuTests");
        assumeTrue(count != null, "set -PcpuTests to run");
        int perOpcode = Integer.parseInt(count);
        ObjectMapper json = new ObjectMapper();
        List<String> input = new ArrayList<>();
        List<String> expected = new ArrayList<>();
        List<String> names = new ArrayList<>();
        for (int op = 0; op < 256; op++) {
            List<String> tests = Spc700SingleStepTest.tests(op);
            for (int t = 0; t < Math.min(perOpcode, tests.size()); t++) {
                JsonNode test = json.readTree(tests.get(t));
                JsonNode in = test.get("initial");
                JsonNode out = test.get("final");
                Map<Integer, Integer> cells = new LinkedHashMap<>();
                in.get("ram").forEach(c -> cells.put(c.get(0).asInt(), c.get(1).asInt()));
                List<Integer> report = new ArrayList<>();
                List<Integer> values = new ArrayList<>();
                out.get("ram").forEach(c -> {
                    report.add(c.get(0).asInt());
                    values.add(c.get(1).asInt());
                });
                List<String> trace = new ArrayList<>();
                test.get("cycles").forEach(c -> {
                    String kind = c.get(2).asText();
                    trace.add(kind.equals("wait") ? "i" : kind.charAt(0) + " " + c.get(0).asInt());
                });
                input.add(input(in.get("a").asInt(), in.get("x").asInt(), in.get("y").asInt(), in.get("sp").asInt(),
                        in.get("pc").asInt(), in.get("psw").asInt(), cells, report));
                expected.add(output(out.get("a").asInt(), out.get("x").asInt(), out.get("y").asInt(), out.get("sp").asInt(),
                        out.get("pc").asInt(), out.get("psw").asInt(), trace.size(), values, trace));
                names.add(test.get("name").asText());
            }
        }
        List<String> got = run(runner(), input);
        assertEquals(expected.size(), got.size(), "a line per test");
        List<String> failures = new ArrayList<>();
        for (int i = 0; i < expected.size(); i++) {
            if (!expected.get(i).equals(got.get(i))) {
                failures.add(names.get(i) + "\n  suite:   " + expected.get(i) + "\n  Rachael: " + got.get(i));
            }
        }
        System.out.println("Rachael's SPC700, suite tests run: " + expected.size() + ", failed: " + failures.size());
        assertTrue(failures.isEmpty(), failures.size() + " fail, the first:\n" + String.join("\n", failures.stream().limit(5).toList()));
    }

    /** Small programs on her APU, at $0200 after the boot ROM's jump. */
    @Test
    void theApuRunsTimersTheDspAndThePorts() throws Exception {
        Path c = tmp.resolve("apu_check.c");
        Files.writeString(c, """
                #include <stdio.h>
                #include <string.h>
                #include "rachael.h"

                static void load(const uint8_t *program, size_t size)
                {
                    sdevkit__sound_reset();
                    sdevkit__apu_reset();
                    memcpy(&sdevkit__sound.aram[0x0200], program, size);
                    sdevkit__apu_jump(0x0200);
                }

                int main(void)
                {
                    static const uint8_t timer[] = {
                        0x8F, 0x10, 0xFA,   /* mov $FA,#16: timer 0 every 16 steps of 128 cycles */
                        0x8F, 0x01, 0xF1,   /* mov $F1,#1: timer 0 on, the boot ROM off */
                        0xE4, 0xFD,         /* loop: mov a,$FD */
                        0xF0, 0xFC,         /*       beq loop */
                        0xC4, 0xF4,         /* mov $F4,a: the count to port 0 */
                        0x2F, 0xFE };       /* bra * */
                    static const uint8_t dsp[] = {
                        0x8F, 0x0C, 0xF2,   /* mov $F2,#$0C: MVOLL */
                        0x8F, 0x55, 0xF3,   /* mov $F3,#$55 */
                        0xE4, 0xF3,         /* mov a,$F3: read back */
                        0xC4, 0xF5,         /* mov $F5,a */
                        0x2F, 0xFE };
                    static const uint8_t ports[] = {
                        0xE4, 0xF6,         /* mov a,$F6: what the CPU wrote on port 2 */
                        0xC4, 0xF5,         /* mov $F5,a */
                        0x8F, 0x30, 0xF1,   /* mov $F1,#$30: clear ports 0-3 (from the CPU) */
                        0xE4, 0xF6,         /* mov a,$F6 */
                        0xBC,               /* inc a: 1 if the port was cleared */
                        0xC4, 0xF7,         /* mov $F7,a */
                        0x2F, 0xFE };
                    static const uint8_t boot[] = {
                        0xE5, 0xC0, 0xFF,   /* mov a,$FFC0 with the boot ROM still mapped */
                        0x2F, 0xFE };

                    load(timer, sizeof timer);
                    sdevkit__apu_run(1900);
                    printf("timer %u", sdevkit__apu_port_read(0));
                    sdevkit__apu_run(2200);
                    printf(" %u %u\\n", sdevkit__apu_port_read(0), sdevkit__sound.aram[0xFA]);
                    load(dsp, sizeof dsp);
                    sdevkit__apu_run(200);
                    printf("dsp %u %u\\n", sdevkit__sound.regs[0x0C], sdevkit__apu_port_read(1));
                    load(ports, sizeof ports);
                    sdevkit__apu_port_write(2, 0x5A);
                    sdevkit__apu_run(200);
                    printf("ports %u %u\\n", sdevkit__apu_port_read(1), sdevkit__apu_port_read(3));
                    load(boot, sizeof boot);
                    sdevkit__apu_run(50);
                    printf("boot %u\\n", (unsigned)sdevkit__apu.boot_rom_reads);
                    return 0;
                }
                """);
        Path exe = tmp.resolve("apu_check");
        Processes.check(Path.of("."), Duration.ofMinutes(1), List.of("cc", "-std=c99", "-Wall", "-Wextra", "-Werror",
                "-Wno-unused-parameter", "-I", "lib/include", "-I", "lib/rachael", c.toString(), "lib/rachael/spc700.c",
                "lib/rachael/apu.c", "lib/rachael/dsp.c", "-o", exe.toString()));
        String out = Processes.check(tmp, Duration.ofMinutes(1), List.of(exe.toString()));
        // 2,048 cycles to timer 0's first count: before it port 0 still says $AA, after it 1
        assertEquals(List.of("timer 170 1 16", "dsp 85 85", "ports 90 1", "boot 1"), out.lines().toList(), out);
    }
}
