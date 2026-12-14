package dampf.lir;

import java.util.ArrayDeque;
import java.util.IdentityHashMap;
import java.util.Map;

/**
 * How many bytes the block moves of a function copy. MVN and MVP move A + 1 bytes (A as 16 bits,
 * whatever its width) and cost their cycles once per byte, so the timing needs A there. A data flow
 * analysis over the blocks follows the constants in A, X and Y, A as two bytes: the passes may load
 * only its low byte where its high byte is zero already, or take a constant from X or Y. Where ways
 * meet, what all of them bring holds.
 */
public final class BlockMoves {
    private static final int UNKNOWN = -1;

    /** The low and the high byte of A, and X and Y: a constant, or {@link #UNKNOWN}. */
    private record State(int lo, int hi, int x, int y) {
        static final State NONE = new State(UNKNOWN, UNKNOWN, UNKNOWN, UNKNOWN);

        State meet(State o) {
            return new State(both(lo, o.lo), both(hi, o.hi), both(x, o.x), both(y, o.y));
        }

        private static int both(int p, int q) {
            return p == q ? p : UNKNOWN;
        }

        int a() {
            return lo == UNKNOWN || hi == UNKNOWN ? UNKNOWN : hi << 8 | lo;
        }

        /** A of 16 bits, or only its low byte. */
        State withA(int value, boolean m16) {
            int low = value == UNKNOWN ? UNKNOWN : value & 0xFF;
            int high = value == UNKNOWN ? UNKNOWN : value >> 8 & 0xFF;
            return new State(low, m16 ? high : hi, x, y);
        }

        State withX(int value) {
            return new State(lo, hi, value, y);
        }

        State withY(int value) {
            return new State(lo, hi, x, value);
        }
    }

    private BlockMoves() {}

    public static boolean isMove(LInstr i) {
        return i.mnemonic().equals("mvn") || i.mnemonic().equals("mvp");
    }

    /** The bytes every block move of f copies, by instruction; a move whose length is not known is missing. */
    public static Map<LInstr, Integer> bytes(LFunction f) {
        Map<LInstr, Integer> out = new IdentityHashMap<>();
        if (f.blocks().stream().noneMatch(b -> b.instrs().stream().anyMatch(BlockMoves::isMove))) {
            return out;
        }
        Map<LBlock, State> in = new IdentityHashMap<>();
        ArrayDeque<LBlock> work = new ArrayDeque<>();
        in.put(f.blocks().getFirst(), State.NONE);
        work.add(f.blocks().getFirst());
        while (!work.isEmpty()) {
            LBlock b = work.removeFirst();
            State s = in.get(b);
            for (LInstr i : b.instrs()) {
                s = after(i, s);
            }
            for (LBlock t : b.successors()) {
                State was = in.get(t);
                State now = was == null ? s : was.meet(s);
                if (!now.equals(was)) {
                    in.put(t, now);
                    if (!work.contains(t)) {
                        work.add(t);
                    }
                }
            }
        }
        in.forEach((b, entry) -> {
            State s = entry;
            for (LInstr i : b.instrs()) {
                if (isMove(i) && s.a() != UNKNOWN) {
                    out.put(i, s.a() + 1);
                }
                s = after(i, s);
            }
        });
        return out;
    }

    private static State after(LInstr i, State s) {
        boolean m16 = i.m16();
        if (!i.x16()) {
            return State.NONE;   // (never in dampf's code)
        }
        return switch (i.mnemonic()) {
            case "lda" -> s.withA(immediate(i), m16);
            case "and" -> {
                int k = immediate(i);
                // AND #$00FF: the high byte is zero, the low one as it was
                yield m16 && k == 0xFF ? new State(s.lo(), 0, s.x(), s.y()) : s.withA(UNKNOWN, m16);
            }
            case "txa" -> s.withA(s.x(), m16);
            case "tya" -> s.withA(s.y(), m16);
            case "adc", "sbc", "ora", "eor", "pla" -> s.withA(UNKNOWN, m16);
            case "asl", "lsr", "rol", "ror", "inc", "dec" ->
                    i.op() == null || i.op() instanceof LOperand.Acc ? s.withA(UNKNOWN, m16) : s;
            case "xba" -> new State(s.hi(), s.lo(), s.x(), s.y());
            case "ldx" -> s.withX(immediate(i));
            case "ldy" -> s.withY(immediate(i));
            case "tax" -> s.withX(s.a());   // (all of A, in either width)
            case "tay" -> s.withY(s.a());
            case "txy" -> s.withY(s.x());
            case "tyx" -> s.withX(s.y());
            case "inx", "dex", "plx", "tsx" -> s.withX(UNKNOWN);
            case "iny", "dey", "ply" -> s.withY(UNKNOWN);
            case "mvn", "mvp" -> new State(0xFF, 0xFF, UNKNOWN, UNKNOWN);
            case "sta", "stx", "sty", "stz", "tsb", "trb", "cmp", "cpx", "cpy", "bit", "pha", "phx", "phy", "php",
                 "sep", "rep", "clc", "sec", "clv", "nop",
                 "bcc", "bcs", "beq", "bne", "bmi", "bpl", "bvc", "bvs", "bra", "brl", "jmp", "jml" -> s;
            default -> State.NONE;   // a call, or anything else
        };
    }

    /** The operand if it is a number ({@code #$0027}), else UNKNOWN. */
    private static int immediate(LInstr i) {
        Long v = i.op() instanceof LOperand.Imm k ? k.value() : null;
        return v == null ? UNKNOWN : (int) (v & 0xFFFF);
    }
}
