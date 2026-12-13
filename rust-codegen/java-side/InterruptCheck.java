/* For LirRun: what an interrupt may not touch, checked while a ROM runs in dampf's emulator.
 *
 * An interrupt comes anywhere in the main code, so its handler must leave alone what the main code
 * holds (ADR-6FM9TXV4). At every interrupt this keeps low RAM as it was, and compares it at the end
 * of its RTI: the frames, direct page and scratch registers of the main code and of the other
 * context, and the stack above the interrupt must be the same. Only the context's own pages may
 * differ (and the NMI's, where one came during the IRQ). And no instruction that runs in an
 * interrupt may name a register of the CPU's multiplier and divider.
 *
 * With ANYWHERE the interrupts do not wait for the hardware: between dampf_entry and dampf_done one
 * is taken before every instruction of the main code, IRQ and NMI in turn, and an NMI in each IRQ,
 * one instruction later each time. Two runs, so that both come before every instruction. A longer
 * program takes one only before every {@code stride}th instruction, or it would run for minutes.
 */

package dampf.exec;

import dampf.emu.Cpu65816;
import dampf.emu.Snes;
import dampf.snes.RomBuilder;
import dampf.target.SnesTarget;
import java.io.IOException;
import java.nio.file.Files;
import java.util.ArrayDeque;
import java.util.Arrays;
import java.util.Deque;
import java.util.HashMap;
import java.util.Map;

final class InterruptCheck {
    /** HARDWARE: the interrupts the program switches on; the others: before every instruction, starting with that one. */
    enum Mode { HARDWARE, ANYWHERE_IRQ, ANYWHERE_NMI }

    private static final int LOW_RAM = 0x2000;
    private static final int NMI_VECTOR = 0xFFEA;
    private static final int IRQ_VECTOR = 0xFFEE;
    private static final long LIMIT = 20_000L * 357_366;

    /** An interrupt being handled: which, the stack pointer before it, and low RAM as it was. */
    private static final class Taken {
        final boolean nmi;
        final int stack;
        final byte[] before;
        boolean nested;
        long steps;

        Taken(boolean nmi, int stack, byte[] before) {
            this.nmi = nmi;
            this.stack = stack;
            this.before = before;
        }
    }

    private final Mode mode;
    private final int stride;
    private final Snes snes;
    private final Cpu65816 cpu;
    private final Map<String, Integer> labels;
    private final int nmiPage;
    private final int irqPage;
    private final Deque<Taken> open = new ArrayDeque<>();
    private long seen;
    private long mainSteps;
    private long irqs;
    private boolean inMain;
    private final long[] taken = new long[3];   // NMIs, IRQs, NMIs in an IRQ
    private String wrong;

    private InterruptCheck(RomBuilder.Rom rom, Mode mode, int stride) throws IOException {
        this.mode = mode;
        this.stride = stride;
        this.snes = Snes.load(rom.rom());
        this.cpu = snes.cpu();
        this.labels = new HashMap<>();
        for (String line : Files.readAllLines(rom.labels())) {
            String[] parts = line.trim().split("\\s+");
            if (parts.length == 3 && parts[0].equals("al")) {
                labels.put(parts[2].substring(1), Integer.parseInt(parts[1], 16));
            }
        }
        this.nmiPage = labels.getOrDefault("dampf_nmi_dp", SnesTarget.STACK);
        this.irqPage = labels.getOrDefault("dampf_irq_dp", nmiPage);
    }

    /** The memory after the program, and what an interrupt did that it may not, or null. */
    record Result(byte[] wram, Map<String, Integer> labels, String wrong) {}

    static Result run(RomBuilder.Rom rom, Mode mode, int stride) throws IOException {
        InterruptCheck c = new InterruptCheck(rom, mode, stride);
        if (!c.snes.run(LIMIT, c::before)) {
            throw new IOException("did not end with interrupts (" + mode + ")");
        }
        boolean both = c.taken[0] > 0 && c.taken[1] > 0 || c.irqPage == c.nmiPage || c.nmiPage == SnesTarget.STACK;
        if (c.wrong == null && (!both || mode != Mode.HARDWARE && c.taken[2] == 0)) {
            c.wrong = "proves nothing: " + c.taken[0] + " NMIs, " + c.taken[1] + " IRQs, " + c.taken[2] + " NMIs in an IRQ";
        }
        return new Result(c.snes.wram(), c.labels, c.wrong);
    }

    private void before(int address) {
        boolean another = cpu.interrupts != seen;
        boolean back = false;
        while (open.size() > (another ? cpu.depth - 1 : cpu.depth)) {
            finished(open.pop());
            back = true;
        }
        if (another) {
            take((address | 0x800000) == labels.getOrDefault("dampf_nmi", -1));
        }
        if (cpu.depth > 0) {
            multiplier(address);
        }
        inMain = (inMain || address == labels.get("dampf_entry")) && address != labels.get("dampf_done");
        if (mode == Mode.HARDWARE || !inMain) {
            return;
        }
        if (open.isEmpty() && !back) {   // (after an interrupt the instruction it came before runs)
            long step = mainSteps++;
            boolean nmi = step / stride % 2 == 0 == (mode == Mode.ANYWHERE_NMI);
            if (step % stride == 0 && (nmi || !cpu.i)) {
                cpu.interrupt(nmi ? NMI_VECTOR : IRQ_VECTOR);
                take(nmi);
            }
        } else if (open.size() == 1 && !back && !open.peek().nmi && !open.peek().nested && open.peek().steps++ == irqs % 1500) {
            cpu.interrupt(NMI_VECTOR);
            take(true);
        }
    }

    private void take(boolean nmi) {
        seen = cpu.interrupts;
        if (!open.isEmpty()) {
            open.peek().nested = true;
            taken[2]++;
        } else if (!nmi) {
            irqs++;
        }
        taken[nmi ? 0 : 1]++;
        open.push(new Taken(nmi, cpu.s + 4, Arrays.copyOf(snes.wram(), LOW_RAM)));
    }

    /** After the RTI of {@code t}: nothing but its own pages may have changed. */
    private void finished(Taken t) {
        byte[] now = snes.wram();
        for (int a = 0; a < LOW_RAM && wrong == null; a++) {
            boolean own = t.nmi ? a >= nmiPage && a < SnesTarget.STACK
                    : a >= irqPage && a < nmiPage || t.nested && a >= nmiPage && a < SnesTarget.STACK;
            boolean freeStack = a >= SnesTarget.STACK && a <= t.stack;
            if (!own && !freeStack && now[a] != t.before[a]) {
                wrong = String.format("an %s changed $%04X from $%02X to $%02X, which is not its own (NMI $%04X, IRQ $%04X)",
                        t.nmi ? "NMI" : "IRQ", a, t.before[a], now[a], nmiPage, irqPage);
            }
        }
    }

    /** An instruction with a long address (opcodes $xF) that names the multiplier or the divider. */
    private void multiplier(int address) {
        if ((snes.peek(address) & 0x0F) != 0x0F) {
            return;   // (16-bit addresses go through the data bank, which is RAM)
        }
        int offset = snes.peek(address + 1) | snes.peek(address + 2) << 8;
        int bank = snes.peek(address + 3);
        if ((bank & 0x40) == 0 && (offset >= 0x4202 && offset <= 0x4206 || offset >= 0x4214 && offset <= 0x4217) && wrong == null) {
            wrong = String.format("interrupt code at $%06X uses the CPU's multiplier ($%04X)", address, offset);
        }
    }
}
