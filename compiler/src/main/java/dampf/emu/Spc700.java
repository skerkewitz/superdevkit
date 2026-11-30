package dampf.emu;

/**
 * The SPC700, the SNES's sound CPU: all 256 opcodes, cycle by cycle. Every bus call is one cycle:
 * a read, a write or an idle cycle, in the order the chip makes them, dummy reads included (a read
 * of a timer's counter clears it, so they matter). Checked opcode by opcode against the
 * SingleStepTests SPC700 suite ({@code Spc700SingleStepTest}).
 *
 * <p>The cycle sequences follow those of ares (byuu's emulator, ISC licence), which the suite
 * confirms; the code here is written for dampf.
 */
public final class Spc700 {
    /** What the SPC700 is connected to: 16-bit addresses, one cycle per call. */
    public interface SpcBus {
        int read(int address);

        void write(int address, int value);

        /** A cycle without a memory access. */
        void idle();
    }

    private static final int C = 0x01;
    private static final int Z = 0x02;
    private static final int I = 0x04;
    private static final int H = 0x08;
    private static final int B = 0x10;
    private static final int P = 0x20;
    private static final int V = 0x40;
    private static final int N = 0x80;

    public int a;
    public int x;
    public int y;
    public int sp;
    public int pc;
    private boolean cf;
    private boolean zf;
    private boolean iflag;
    private boolean hf;
    private boolean bf;
    private boolean pf;
    private boolean vf;
    private boolean nf;
    /** Set by SLEEP or STOP: the chip only waits from then on (nothing wakes it on the SNES). */
    public boolean stopped;
    /** Cycles so far. */
    public long cycles;

    private final SpcBus bus;

    public Spc700(SpcBus bus) {
        this.bus = bus;
    }

    public int psw() {
        return (cf ? C : 0) | (zf ? Z : 0) | (iflag ? I : 0) | (hf ? H : 0) | (bf ? B : 0) | (pf ? P : 0)
                | (vf ? V : 0) | (nf ? N : 0);
    }

    public void setPsw(int v) {
        cf = (v & C) != 0;
        zf = (v & Z) != 0;
        iflag = (v & I) != 0;
        hf = (v & H) != 0;
        bf = (v & B) != 0;
        pf = (v & P) != 0;
        vf = (v & V) != 0;
        nf = (v & N) != 0;
    }

    // ------------------------------------------------------------------ bus cycles

    private int read(int address) {
        cycles++;
        return bus.read(address & 0xFFFF) & 0xFF;
    }

    private void write(int address, int value) {
        cycles++;
        bus.write(address & 0xFFFF, value & 0xFF);
    }

    private void idle() {
        cycles++;
        bus.idle();
    }

    private int fetch() {
        int v = read(pc);
        pc = (pc + 1) & 0xFFFF;
        return v;
    }

    /** A direct-page address: page 0, or page 1 with P set. */
    private int dp(int address) {
        return (pf ? 0x100 : 0) | (address & 0xFF);
    }

    private int load(int address) {
        return read(dp(address));
    }

    private void store(int address, int value) {
        write(dp(address), value);
    }

    private int pull() {
        sp = (sp + 1) & 0xFF;
        return read(0x100 | sp);
    }

    private void push(int value) {
        write(0x100 | sp, value);
        sp = (sp - 1) & 0xFF;
    }

    private int absolute() {
        int lo = fetch();
        return lo | fetch() << 8;
    }

    // ------------------------------------------------------------------ the ALU

    private interface Op2 {
        int apply(int x, int y);
    }

    private interface Op1 {
        int apply(int x);
    }

    private int nz(int v) {
        v &= 0xFF;
        zf = v == 0;
        nf = (v & 0x80) != 0;
        return v;
    }

    private int adc(int x, int y) {
        int z = x + y + (cf ? 1 : 0);
        cf = z > 0xFF;
        hf = ((x ^ y ^ z) & 0x10) != 0;
        vf = (~(x ^ y) & (x ^ z) & 0x80) != 0;
        return nz(z);
    }

    private int sbc(int x, int y) {
        return adc(x, ~y & 0xFF);
    }

    private int and(int x, int y) {
        return nz(x & y);
    }

    private int or(int x, int y) {
        return nz(x | y);
    }

    private int eor(int x, int y) {
        return nz(x ^ y);
    }

    private int cmp(int x, int y) {
        int z = x - y;
        cf = z >= 0;
        nz(z);
        return x;
    }

    private int ld(int x, int y) {
        return nz(y);
    }

    private int asl(int x) {
        cf = (x & 0x80) != 0;
        return nz(x << 1);
    }

    private int lsr(int x) {
        cf = (x & 1) != 0;
        return nz(x >> 1);
    }

    private int rol(int x) {
        int carry = cf ? 1 : 0;
        cf = (x & 0x80) != 0;
        return nz(x << 1 | carry);
    }

    private int ror(int x) {
        int carry = cf ? 0x80 : 0;
        cf = (x & 1) != 0;
        return nz(carry | x >> 1);
    }

    private int inc(int x) {
        return nz(x + 1);
    }

    private int dec(int x) {
        return nz(x - 1);
    }

    private int ya() {
        return y << 8 | a;
    }

    private void setYa(int v) {
        a = v & 0xFF;
        y = (v >> 8) & 0xFF;
    }

    // ------------------------------------------------------------------ addressing modes

    private void absoluteRead(Op2 op, int reg) {
        int address = absolute();
        int data = read(address);
        setReg(reg, op.apply(reg(reg), data));
    }

    private void absoluteModify(Op1 op) {
        int address = absolute();
        int data = read(address);
        write(address, op.apply(data));
    }

    private void absoluteWrite(int data) {
        int address = absolute();
        read(address);
        write(address, data);
    }

    private void absoluteIndexedRead(Op2 op, int index) {
        int address = absolute();
        idle();
        int data = read(address + index);
        a = op.apply(a, data);
    }

    private void absoluteIndexedWrite(int index) {
        int address = absolute();
        idle();
        read(address + index);
        write(address + index, a);
    }

    private void directRead(Op2 op, int reg) {
        int address = fetch();
        int data = load(address);
        setReg(reg, op.apply(reg(reg), data));
    }

    private void directModify(Op1 op) {
        int address = fetch();
        int data = load(address);
        store(address, op.apply(data));
    }

    private void directWrite(int data) {
        int address = fetch();
        load(address);
        store(address, data);
    }

    private void directIndexedRead(Op2 op, int reg, int index) {
        int address = fetch();
        idle();
        int data = load(address + index);
        setReg(reg, op.apply(reg(reg), data));
    }

    private void directIndexedModify(Op1 op, int index) {
        int address = fetch();
        idle();
        int data = load(address + index);
        store(address + index, op.apply(data));
    }

    private void directIndexedWrite(int data, int index) {
        int address = fetch();
        idle();
        load(address + index);
        store(address + index, data);
    }

    private void directDirectModify(Op2 op, boolean compare) {
        int source = fetch();
        int rhs = load(source);
        int target = fetch();
        int lhs = load(target);
        lhs = op.apply(lhs, rhs);
        if (compare) {
            idle();
        } else {
            store(target, lhs);
        }
    }

    private void directImmediateModify(Op2 op, boolean compare) {
        int immediate = fetch();
        int address = fetch();
        int data = load(address);
        data = op.apply(data, immediate);
        if (compare) {
            idle();
        } else {
            store(address, data);
        }
    }

    private void immediateRead(Op2 op, int reg) {
        int data = fetch();
        setReg(reg, op.apply(reg(reg), data));
    }

    private void impliedModify(Op1 op, int reg) {
        read(pc);
        setReg(reg, op.apply(reg(reg)));
    }

    private void indexedIndirectRead(Op2 op) {
        int indirect = fetch();
        idle();
        int address = load(indirect + x);
        address |= load(indirect + x + 1) << 8;
        int data = read(address);
        a = op.apply(a, data);
    }

    private void indexedIndirectWrite() {
        int indirect = fetch();
        idle();
        int address = load(indirect + x);
        address |= load(indirect + x + 1) << 8;
        read(address);
        write(address, a);
    }

    private void indirectIndexedRead(Op2 op) {
        int indirect = fetch();
        idle();
        int address = load(indirect);
        address |= load(indirect + 1) << 8;
        int data = read(address + y);
        a = op.apply(a, data);
    }

    private void indirectIndexedWrite() {
        int indirect = fetch();
        int address = load(indirect);
        address |= load(indirect + 1) << 8;
        idle();
        read(address + y);
        write(address + y, a);
    }

    private void indirectXRead(Op2 op) {
        read(pc);
        int data = load(x);
        a = op.apply(a, data);
    }

    private void indirectXIndirectY(Op2 op, boolean compare) {
        read(pc);
        int rhs = load(y);
        int lhs = load(x);
        lhs = op.apply(lhs, rhs);
        if (compare) {
            idle();
        } else {
            store(x, lhs);
        }
    }

    // registers by number, for the shared addressing modes
    private static final int RA = 0;
    private static final int RX = 1;
    private static final int RY = 2;

    private int reg(int r) {
        return r == RA ? a : r == RX ? x : y;
    }

    private void setReg(int r, int v) {
        v &= 0xFF;
        switch (r) {
            case RA -> a = v;
            case RX -> x = v;
            default -> y = v;
        }
    }

    // ------------------------------------------------------------------ control flow

    private void branch(boolean take) {
        int displacement = (byte) fetch();
        if (!take) {
            return;
        }
        idle();
        idle();
        pc = (pc + displacement) & 0xFFFF;
    }

    private void branchBit(int bit, boolean set) {
        int address = fetch();
        int data = load(address);
        idle();
        int displacement = (byte) fetch();
        if (((data >> bit) & 1) != (set ? 1 : 0)) {
            return;
        }
        idle();
        idle();
        pc = (pc + displacement) & 0xFFFF;
    }

    private void call(int address) {
        push(pc >> 8);
        push(pc & 0xFF);
        pc = address & 0xFFFF;
    }

    private void absoluteBit(int mode) {
        int address = absolute();
        int bit = address >> 13;
        address &= 0x1FFF;
        int data = read(address);
        boolean b = ((data >> bit) & 1) != 0;
        switch (mode) {
            case 0 -> {             // or1 c,m.b
                idle();
                cf |= b;
            }
            case 1 -> {             // or1 c,/m.b
                idle();
                cf |= !b;
            }
            case 2 -> cf &= b;      // and1 c,m.b
            case 3 -> cf &= !b;     // and1 c,/m.b
            case 4 -> {             // eor1 c,m.b
                idle();
                cf ^= b;
            }
            case 5 -> cf = b;       // mov1 c,m.b
            case 6 -> {             // mov1 m.b,c
                idle();
                write(address, cf ? data | 1 << bit : data & ~(1 << bit));
            }
            default -> write(address, data ^ 1 << bit);     // not1 m.b
        }
    }

    // ------------------------------------------------------------------ one instruction

    /** Runs one instruction (or, stopped, two cycles of waiting). */
    public void step() {
        if (stopped) {
            read(pc);
            idle();
            return;
        }
        int op = fetch();
        // the bit operations and TCALL share a column: the bit or vector is the high nibble
        int hi = op >> 4;
        switch (op & 0x1F) {
            case 0x01, 0x11 -> {    // tcall n
                read(pc);
                idle();
                push(pc >> 8);
                push(pc & 0xFF);
                idle();
                int vector = 0xFFDE - 2 * hi;
                int lo = read(vector);
                pc = lo | read(vector + 1) << 8;
                return;
            }
            case 0x02 -> {          // set1 d.b
                int address = fetch();
                int data = load(address);
                store(address, data | 1 << (hi >> 1));
                return;
            }
            case 0x12 -> {          // clr1 d.b
                int address = fetch();
                int data = load(address);
                store(address, data & ~(1 << (hi >> 1)));
                return;
            }
            case 0x03 -> {          // bbs d.b,r
                branchBit(hi >> 1, true);
                return;
            }
            case 0x13 -> {          // bbc d.b,r
                branchBit(hi >> 1, false);
                return;
            }
            default -> { }
        }
        switch (op) {
            case 0x00 -> read(pc);                                  // nop
            case 0x04 -> directRead(this::or, RA);
            case 0x05 -> absoluteRead(this::or, RA);
            case 0x06 -> indirectXRead(this::or);
            case 0x07 -> indexedIndirectRead(this::or);
            case 0x08 -> immediateRead(this::or, RA);
            case 0x09 -> directDirectModify(this::or, false);
            case 0x0A -> absoluteBit(0);
            case 0x0B -> directModify(this::asl);
            case 0x0C -> absoluteModify(this::asl);
            case 0x0D -> {                                          // push psw
                read(pc);
                push(psw());
                idle();
            }
            case 0x0E, 0x4E -> {                                    // tset1 / tclr1 !a
                int address = absolute();
                int data = read(address);
                nz(a - data);
                read(address);
                write(address, op == 0x0E ? data | a : data & ~a);
            }
            case 0x0F -> {                                          // brk
                read(pc);
                push(pc >> 8);
                push(pc & 0xFF);
                push(psw());
                idle();
                int lo = read(0xFFDE);
                pc = lo | read(0xFFDF) << 8;
                iflag = false;
                bf = true;
            }
            case 0x10 -> branch(!nf);                               // bpl
            case 0x14 -> directIndexedRead(this::or, RA, x);
            case 0x15 -> absoluteIndexedRead(this::or, x);
            case 0x16 -> absoluteIndexedRead(this::or, y);
            case 0x17 -> indirectIndexedRead(this::or);
            case 0x18 -> directImmediateModify(this::or, false);
            case 0x19 -> indirectXIndirectY(this::or, false);
            case 0x1A, 0x3A -> {                                    // decw / incw d
                int address = fetch();
                int adjust = op == 0x1A ? -1 : 1;
                int data = (load(address) + adjust) & 0xFFFF;
                store(address, data);
                data = (data + (load(address + 1) << 8)) & 0xFFFF;
                store(address + 1, data >> 8);
                zf = data == 0;
                nf = (data & 0x8000) != 0;
            }
            case 0x1B -> directIndexedModify(this::asl, x);
            case 0x1C -> impliedModify(this::asl, RA);
            case 0x1D -> impliedModify(this::dec, RX);
            case 0x1E -> absoluteRead(this::cmp, RX);
            case 0x1F -> {                                          // jmp [!a+x]
                int address = absolute();
                idle();
                int lo = read(address + x);
                pc = lo | read(address + x + 1) << 8;
            }
            case 0x20 -> {                                          // clrp
                read(pc);
                pf = false;
            }
            case 0x24 -> directRead(this::and, RA);
            case 0x25 -> absoluteRead(this::and, RA);
            case 0x26 -> indirectXRead(this::and);
            case 0x27 -> indexedIndirectRead(this::and);
            case 0x28 -> immediateRead(this::and, RA);
            case 0x29 -> directDirectModify(this::and, false);
            case 0x2A -> absoluteBit(1);
            case 0x2B -> directModify(this::rol);
            case 0x2C -> absoluteModify(this::rol);
            case 0x2D -> {                                          // push a
                read(pc);
                push(a);
                idle();
            }
            case 0x2E -> {                                          // cbne d,r
                int address = fetch();
                int data = load(address);
                idle();
                int displacement = (byte) fetch();
                if (a != data) {
                    idle();
                    idle();
                    pc = (pc + displacement) & 0xFFFF;
                }
            }
            case 0x2F -> branch(true);                              // bra
            case 0x30 -> branch(nf);                                // bmi
            case 0x34 -> directIndexedRead(this::and, RA, x);
            case 0x35 -> absoluteIndexedRead(this::and, x);
            case 0x36 -> absoluteIndexedRead(this::and, y);
            case 0x37 -> indirectIndexedRead(this::and);
            case 0x38 -> directImmediateModify(this::and, false);
            case 0x39 -> indirectXIndirectY(this::and, false);
            case 0x3B -> directIndexedModify(this::rol, x);
            case 0x3C -> impliedModify(this::rol, RA);
            case 0x3D -> impliedModify(this::inc, RX);
            case 0x3E -> directRead(this::cmp, RX);
            case 0x3F -> {                                          // call !a
                int address = absolute();
                idle();
                push(pc >> 8);
                push(pc & 0xFF);
                idle();
                idle();
                pc = address;
            }
            case 0x40 -> {                                          // setp
                read(pc);
                pf = true;
            }
            case 0x44 -> directRead(this::eor, RA);
            case 0x45 -> absoluteRead(this::eor, RA);
            case 0x46 -> indirectXRead(this::eor);
            case 0x47 -> indexedIndirectRead(this::eor);
            case 0x48 -> immediateRead(this::eor, RA);
            case 0x49 -> directDirectModify(this::eor, false);
            case 0x4A -> absoluteBit(2);
            case 0x4B -> directModify(this::lsr);
            case 0x4C -> absoluteModify(this::lsr);
            case 0x4D -> {                                          // push x
                read(pc);
                push(x);
                idle();
            }
            case 0x4F -> {                                          // pcall u
                int address = fetch();
                idle();
                push(pc >> 8);
                push(pc & 0xFF);
                idle();
                pc = 0xFF00 | address;
            }
            case 0x50 -> branch(!vf);                               // bvc
            case 0x54 -> directIndexedRead(this::eor, RA, x);
            case 0x55 -> absoluteIndexedRead(this::eor, x);
            case 0x56 -> absoluteIndexedRead(this::eor, y);
            case 0x57 -> indirectIndexedRead(this::eor);
            case 0x58 -> directImmediateModify(this::eor, false);
            case 0x59 -> indirectXIndirectY(this::eor, false);
            case 0x5A -> {                                          // cmpw ya,d
                int address = fetch();
                int data = load(address);
                data |= load(address + 1) << 8;
                int z = ya() - data;
                cf = z >= 0;
                zf = (z & 0xFFFF) == 0;
                nf = (z & 0x8000) != 0;
            }
            case 0x5B -> directIndexedModify(this::lsr, x);
            case 0x5C -> impliedModify(this::lsr, RA);
            case 0x5D -> {                                          // mov x,a
                read(pc);
                x = nz(a);
            }
            case 0x5E -> absoluteRead(this::cmp, RY);
            case 0x5F -> pc = absolute();                           // jmp !a
            case 0x60 -> {                                          // clrc
                read(pc);
                cf = false;
            }
            case 0x64 -> directRead(this::cmp, RA);
            case 0x65 -> absoluteRead(this::cmp, RA);
            case 0x66 -> indirectXRead(this::cmp);
            case 0x67 -> indexedIndirectRead(this::cmp);
            case 0x68 -> immediateRead(this::cmp, RA);
            case 0x69 -> directDirectModify(this::cmp, true);
            case 0x6A -> absoluteBit(3);
            case 0x6B -> directModify(this::ror);
            case 0x6C -> absoluteModify(this::ror);
            case 0x6D -> {                                          // push y
                read(pc);
                push(y);
                idle();
            }
            case 0x6E -> {                                          // dbnz d,r
                int address = fetch();
                int data = (load(address) - 1) & 0xFF;
                store(address, data);
                int displacement = (byte) fetch();
                if (data != 0) {
                    idle();
                    idle();
                    pc = (pc + displacement) & 0xFFFF;
                }
            }
            case 0x6F -> {                                          // ret
                read(pc);
                idle();
                int lo = pull();
                pc = lo | pull() << 8;
            }
            case 0x70 -> branch(vf);                                // bvs
            case 0x74 -> directIndexedRead(this::cmp, RA, x);
            case 0x75 -> absoluteIndexedRead(this::cmp, x);
            case 0x76 -> absoluteIndexedRead(this::cmp, y);
            case 0x77 -> indirectIndexedRead(this::cmp);
            case 0x78 -> directImmediateModify(this::cmp, true);
            case 0x79 -> indirectXIndirectY(this::cmp, true);
            case 0x7A, 0x9A -> {                                    // addw / subw ya,d
                int address = fetch();
                int data = load(address);
                idle();
                data |= load(address + 1) << 8;
                int x16 = ya();
                int lo;
                int hi16;
                if (op == 0x7A) {
                    cf = false;
                    lo = adc(x16 & 0xFF, data & 0xFF);
                    hi16 = adc(x16 >> 8, data >> 8);
                } else {
                    cf = true;
                    lo = sbc(x16 & 0xFF, data & 0xFF);
                    hi16 = sbc(x16 >> 8, data >> 8);
                }
                int z = hi16 << 8 | lo;
                setYa(z);
                zf = z == 0;
            }
            case 0x7B -> directIndexedModify(this::ror, x);
            case 0x7C -> impliedModify(this::ror, RA);
            case 0x7D -> {                                          // mov a,x
                read(pc);
                a = nz(x);
            }
            case 0x7E -> directRead(this::cmp, RY);
            case 0x7F -> {                                          // reti
                read(pc);
                idle();
                setPsw(pull());
                int lo = pull();
                pc = lo | pull() << 8;
            }
            case 0x80 -> {                                          // setc
                read(pc);
                cf = true;
            }
            case 0x84 -> directRead(this::adc, RA);
            case 0x85 -> absoluteRead(this::adc, RA);
            case 0x86 -> indirectXRead(this::adc);
            case 0x87 -> indexedIndirectRead(this::adc);
            case 0x88 -> immediateRead(this::adc, RA);
            case 0x89 -> directDirectModify(this::adc, false);
            case 0x8A -> absoluteBit(4);
            case 0x8B -> directModify(this::dec);
            case 0x8C -> absoluteModify(this::dec);
            case 0x8D -> immediateRead(this::ld, RY);               // mov y,#i
            case 0x8E -> {                                          // pop psw
                read(pc);
                idle();
                setPsw(pull());
            }
            case 0x8F -> {                                          // mov d,#i
                int immediate = fetch();
                int address = fetch();
                load(address);
                store(address, immediate);
            }
            case 0x90 -> branch(!cf);                               // bcc
            case 0x94 -> directIndexedRead(this::adc, RA, x);
            case 0x95 -> absoluteIndexedRead(this::adc, x);
            case 0x96 -> absoluteIndexedRead(this::adc, y);
            case 0x97 -> indirectIndexedRead(this::adc);
            case 0x98 -> directImmediateModify(this::adc, false);
            case 0x99 -> indirectXIndirectY(this::adc, false);
            case 0x9B -> directIndexedModify(this::dec, x);
            case 0x9C -> impliedModify(this::dec, RA);
            case 0x9D -> {                                          // mov x,sp
                read(pc);
                x = nz(sp);
            }
            case 0x9E -> divide();
            case 0x9F -> {                                          // xcn a
                read(pc);
                idle();
                idle();
                idle();
                a = nz(a >> 4 | a << 4);
            }
            case 0xA0 -> {                                          // ei
                read(pc);
                idle();
                iflag = true;
            }
            case 0xA4 -> directRead(this::sbc, RA);
            case 0xA5 -> absoluteRead(this::sbc, RA);
            case 0xA6 -> indirectXRead(this::sbc);
            case 0xA7 -> indexedIndirectRead(this::sbc);
            case 0xA8 -> immediateRead(this::sbc, RA);
            case 0xA9 -> directDirectModify(this::sbc, false);
            case 0xAA -> absoluteBit(5);
            case 0xAB -> directModify(this::inc);
            case 0xAC -> absoluteModify(this::inc);
            case 0xAD -> immediateRead(this::cmp, RY);
            case 0xAE -> {                                          // pop a
                read(pc);
                idle();
                a = pull();
            }
            case 0xAF -> {                                          // mov (x)+,a
                read(pc);
                idle();
                store(x, a);
                x = (x + 1) & 0xFF;
            }
            case 0xB0 -> branch(cf);                                // bcs
            case 0xB4 -> directIndexedRead(this::sbc, RA, x);
            case 0xB5 -> absoluteIndexedRead(this::sbc, x);
            case 0xB6 -> absoluteIndexedRead(this::sbc, y);
            case 0xB7 -> indirectIndexedRead(this::sbc);
            case 0xB8 -> directImmediateModify(this::sbc, false);
            case 0xB9 -> indirectXIndirectY(this::sbc, false);
            case 0xBA -> {                                          // movw ya,d
                int address = fetch();
                int lo = load(address);
                idle();
                int data = lo | load(address + 1) << 8;
                setYa(data);
                zf = data == 0;
                nf = (data & 0x8000) != 0;
            }
            case 0xBB -> directIndexedModify(this::inc, x);
            case 0xBC -> impliedModify(this::inc, RA);
            case 0xBD -> {                                          // mov sp,x
                read(pc);
                sp = x;
            }
            case 0xBE -> {                                          // das
                read(pc);
                idle();
                if (!cf || a > 0x99) {
                    a = (a - 0x60) & 0xFF;
                    cf = false;
                }
                if (!hf || (a & 15) > 9) {
                    a = (a - 6) & 0xFF;
                }
                nz(a);
            }
            case 0xBF -> {                                          // mov a,(x)+
                read(pc);
                a = nz(load(x));
                x = (x + 1) & 0xFF;
                idle();
            }
            case 0xC0 -> {                                          // di
                read(pc);
                idle();
                iflag = false;
            }
            case 0xC4 -> directWrite(a);
            case 0xC5 -> absoluteWrite(a);
            case 0xC6 -> {                                          // mov (x),a
                read(pc);
                load(x);
                store(x, a);
            }
            case 0xC7 -> indexedIndirectWrite();
            case 0xC8 -> immediateRead(this::cmp, RX);
            case 0xC9 -> absoluteWrite(x);
            case 0xCA -> absoluteBit(6);
            case 0xCB -> directWrite(y);
            case 0xCC -> absoluteWrite(y);
            case 0xCD -> immediateRead(this::ld, RX);               // mov x,#i
            case 0xCE -> {                                          // pop x
                read(pc);
                idle();
                x = pull();
            }
            case 0xCF -> {                                          // mul ya
                read(pc);
                for (int k = 0; k < 7; k++) {
                    idle();
                }
                setYa(y * a);
                nz(y);
            }
            case 0xD0 -> branch(!zf);                               // bne
            case 0xD4 -> directIndexedWrite(a, x);
            case 0xD5 -> absoluteIndexedWrite(x);
            case 0xD6 -> absoluteIndexedWrite(y);
            case 0xD7 -> indirectIndexedWrite();
            case 0xD8 -> directWrite(x);
            case 0xD9 -> directIndexedWrite(x, y);
            case 0xDA -> {                                          // movw d,ya
                int address = fetch();
                load(address);
                store(address, a);
                store(address + 1, y);
            }
            case 0xDB -> directIndexedWrite(y, x);
            case 0xDC -> impliedModify(this::dec, RY);
            case 0xDD -> {                                          // mov a,y
                read(pc);
                a = nz(y);
            }
            case 0xDE -> {                                          // cbne d+x,r
                int address = fetch();
                idle();
                int data = load(address + x);
                idle();
                int displacement = (byte) fetch();
                if (a != data) {
                    idle();
                    idle();
                    pc = (pc + displacement) & 0xFFFF;
                }
            }
            case 0xDF -> {                                          // daa
                read(pc);
                idle();
                if (cf || a > 0x99) {
                    a = (a + 0x60) & 0xFF;
                    cf = true;
                }
                if (hf || (a & 15) > 9) {
                    a = (a + 6) & 0xFF;
                }
                nz(a);
            }
            case 0xE0 -> {                                          // clrv
                read(pc);
                vf = false;
                hf = false;
            }
            case 0xE4 -> directRead(this::ld, RA);
            case 0xE5 -> absoluteRead(this::ld, RA);
            case 0xE6 -> indirectXRead(this::ld);
            case 0xE7 -> indexedIndirectRead(this::ld);
            case 0xE8 -> immediateRead(this::ld, RA);
            case 0xE9 -> absoluteRead(this::ld, RX);
            case 0xEA -> absoluteBit(7);
            case 0xEB -> directRead(this::ld, RY);
            case 0xEC -> absoluteRead(this::ld, RY);
            case 0xED -> {                                          // notc
                read(pc);
                idle();
                cf = !cf;
            }
            case 0xEE -> {                                          // pop y
                read(pc);
                idle();
                y = pull();
            }
            case 0xEF, 0xFF -> {                                    // sleep, stop: then it waits
                for (int k = 0; k < 3; k++) {
                    read(pc);
                    idle();
                }
                stopped = true;
            }
            case 0xF0 -> branch(zf);                                // beq
            case 0xF4 -> directIndexedRead(this::ld, RA, x);
            case 0xF5 -> absoluteIndexedRead(this::ld, x);
            case 0xF6 -> absoluteIndexedRead(this::ld, y);
            case 0xF7 -> indirectIndexedRead(this::ld);
            case 0xF8 -> directRead(this::ld, RX);
            case 0xF9 -> directIndexedRead(this::ld, RX, y);
            case 0xFA -> {                                          // mov dd,ds
                int source = fetch();
                int data = load(source);
                int target = fetch();
                store(target, data);
            }
            case 0xFB -> directIndexedRead(this::ld, RY, x);
            case 0xFC -> impliedModify(this::inc, RY);
            case 0xFD -> {                                          // mov y,a
                read(pc);
                y = nz(a);
            }
            case 0xFE -> {                                          // dbnz y,r
                read(pc);
                idle();
                int displacement = (byte) fetch();
                y = (y - 1) & 0xFF;
                if (y != 0) {
                    idle();
                    idle();
                    pc = (pc + displacement) & 0xFFFF;
                }
            }
            default -> throw new IllegalStateException(String.format("opcode $%02X not decoded", op));
        }
    }

    /** DIV YA,X, with the chip's results where the quotient does not fit in 9 bits. */
    private void divide() {
        read(pc);
        for (int k = 0; k < 10; k++) {
            idle();
        }
        int ya = ya();
        hf = (y & 15) >= (x & 15);
        vf = y >= x;
        if (y < x << 1) {
            a = (ya / x) & 0xFF;
            y = (ya % x) & 0xFF;
        } else {
            a = (255 - (ya - (x << 9)) / (256 - x)) & 0xFF;
            y = (x + (ya - (x << 9)) % (256 - x)) & 0xFF;
        }
        nz(a);
    }
}
