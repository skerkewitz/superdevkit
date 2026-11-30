package dampf.emu;

/**
 * The SNES's sound side (docs/sound.md): the four ports between the CPU and the SPC700, its 64 KB
 * of audio RAM, its I/O registers and timers, the DSP's registers, and the SPC700 itself in two
 * parts.
 *
 * <ul>
 * <li>Its boot code (the IPL ROM) as behaviour, not as code: Nintendo's 64 bytes are not part of
 * the kit. It follows the transfer protocol fullsnes documents ("SNES APU Main CPU
 * Communication Port"): $BBAA on ports 0 and 1; a block begins with its address on ports 2 and 3, a
 * non-zero byte on port 1 and a kick on port 0, which it echoes; then byte n arrives with n on
 * port 0 (the low 8 bits), echoed; a value on port 0 that is ahead of the next index by 1 to 127
 * starts the next block (or, with 0 on port 1, jumps to the address). It answers at once, and
 * jumps with the registers its code leaves: SP $EF, A, X and Y 0, the address in $00-$01.
 * <li>After the jump, the {@link Spc700} runs the code in the audio RAM, at 1.024 MHz against the
 * CPU's master clock: the kit's forwarding driver (lib/sound/sfx_voices.h) or a music driver.
 * </ul>
 *
 * The I/O registers at $F0-$FF: CONTROL ($F1: the three timers on or off, the ports from the CPU
 * cleared, the boot ROM mapped at $FFC0), the DSP's address and data ($F2, $F3), the ports
 * ($F4-$F7), the timers' targets ($FA-$FC) and their 4-bit counters ($FD-$FF, cleared by a read).
 * Timers 0 and 1 step at 8 kHz (every 128 SPC700 cycles), timer 2 at 64 kHz (every 16); switching a
 * timer on resets it. Every write lands in the RAM too, as on the chip. A read of the boot ROM
 * stops the emulation: its code is not here.
 *
 * <p>The DSP is its registers: a write to $F3 goes to the register $F2 names. No sound is made here, and the registers the DSP itself changes (ENDX,
 * ENVX, OUTX) read as last written; Rachael's DSP (lib/rachael/dsp.c) makes the sound.
 *
 * <p>What the CPU sends is reported as the sound check records it (ADR-6G3E49C5): the bytes it
 * uploads through the boot code, in {@link #uploadHash}, and every message to the code that runs
 * after the jump, a write to port 0 with ports 1 to 3, to the {@link MessageListener}.
 */
public final class Apu {
    /** Told of every message the CPU sends to the driver: a write to port 0, after the jump. */
    public interface MessageListener {
        void message(int port1, int port2, int port3);
    }

    private static final long MASTER_HZ = 21_477_272L;
    private static final long SPC_HZ = 1_024_000L;

    private final byte[] aram = new byte[65536];
    private final int[] dsp = new int[128];
    private final int[] fromCpu = new int[4];   /* what the CPU wrote, the SPC700 reads at $F4-$F7 */
    private final int[] toCpu = new int[4];     /* what the SPC700 wrote, the CPU reads at $2140-$2143 */
    private MessageListener listener = (p1, p2, p3) -> { };
    private long uploadHash = 2166136261L;

    // the boot code's state
    private boolean booted;     /* jumped to the uploaded code */
    private boolean inBlock;    /* a block has begun: bytes are expected */
    private int dest;           /* the block's address */
    private int index;          /* the next byte's index (8 bits) */
    private int count;          /* bytes of the block so far */

    // the SPC700 (after the jump)
    private final Spc700 spc = new Spc700(new Spc700.SpcBus() {
        @Override
        public int read(int address) {
            tick();
            return Apu.this.read(address);
        }

        @Override
        public void write(int address, int value) {
            tick();
            Apu.this.write(address, value);
        }

        @Override
        public void idle() {
            tick();
        }
    });
    private long startMaster;   /* the master clock at the jump */
    private int dspAddr;
    private int control = 0xB0; /* after reset: the boot ROM mapped, the timers off */
    private int prescale;       /* SPC700 cycles, modulo 128 */
    private final int[] timerTarget = new int[3];
    private final int[] timerStage = new int[3];
    private final int[] timerOut = new int[3];

    public Apu() {
        toCpu[0] = 0xAA;
        toCpu[1] = 0xBB;
    }

    public void onMessage(MessageListener l) {
        this.listener = l;
    }

    /** The audio RAM. */
    public byte[] aram() {
        return aram;
    }

    /**
     * The FNV-1a of every byte the CPU sent through the boot code to $0200 and up, each as its
     * address (low byte, high byte) and its value, in the order sent: what the uploads brought.
     */
    public long uploadHash() {
        return uploadHash;
    }

    private void hashWrite(int address, int value) {
        if (address >= 0x0200) {
            long h = uploadHash;
            h = ((h ^ (address & 0xFF)) * 16777619L) & 0xFFFFFFFFL;
            h = ((h ^ (address >> 8)) * 16777619L) & 0xFFFFFFFFL;
            uploadHash = ((h ^ value) * 16777619L) & 0xFFFFFFFFL;
        }
    }

    /** The DSP's register, as last written. */
    public int dsp(int reg) {
        return dsp[reg & 0x7F];
    }

    /** The CPU reads port {@code p} (0..3) at this master clock. */
    public int cpuRead(int p, long master) {
        catchUp(master);
        return toCpu[p & 3];
    }

    /** The CPU writes port {@code p}. */
    public void cpuWrite(int p, int value, long master) {
        catchUp(master);
        fromCpu[p & 3] = value & 0xFF;
        if ((p & 3) == 0) {
            if (booted) {
                listener.message(fromCpu[1], fromCpu[2], fromCpu[3]);
            } else {
                boot(value & 0xFF, master);
            }
        }
    }

    /** The boot code's answer to a new value on port 0. */
    private void boot(int p0, long master) {
        if (!inBlock) {
            if (p0 == 0xCC) {
                block(p0, master);
            }
            return;
        }
        if (p0 == index) {
            aram[(dest + count) & 0xFFFF] = (byte) fromCpu[1];
            hashWrite((dest + count) & 0xFFFF, fromCpu[1]);
            toCpu[0] = p0;
            index = (index + 1) & 0xFF;
            count++;
            return;
        }
        int ahead = (p0 - index) & 0xFF;
        if (ahead >= 1 && ahead <= 127) {
            block(p0, master);
        }
        // else: a value behind the index, as while the CPU changes ports: ignored
    }

    /** A kick: the address from ports 2 and 3, the command on port 1. */
    private void block(int kick, long master) {
        int address = fromCpu[2] | fromCpu[3] << 8;
        toCpu[0] = kick;
        if (fromCpu[1] == 0) {
            booted = true;
            inBlock = false;
            // the boot code jumps with jmp [$0000+x], after movw $00,ya and mov x,a with A = 0
            aram[0] = (byte) address;
            aram[1] = (byte) (address >> 8);
            spc.pc = address;
            spc.sp = 0xEF;
            spc.a = 0;
            spc.x = 0;
            spc.y = 0;
            spc.setPsw(0x02);
            spc.cycles = 0;
            startMaster = master;
            return;
        }
        inBlock = true;
        dest = address;
        index = 0;
        count = 0;
    }

    // ------------------------------------------------------------------ the SPC700

    /** Runs the SPC700 up to the CPU's master clock. */
    private void catchUp(long master) {
        if (!booted) {
            return;
        }
        long target = (master - startMaster) * SPC_HZ / MASTER_HZ;
        while (spc.cycles < target) {
            spc.step();
        }
    }

    /** One SPC700 cycle for the timers. */
    private void tick() {
        prescale = (prescale + 1) & 127;
        if ((prescale & 15) == 0) {
            timerStep(2);
            if (prescale == 0) {
                timerStep(0);
                timerStep(1);
            }
        }
    }

    private void timerStep(int t) {
        if ((control >> t & 1) == 0) {
            return;
        }
        int target = timerTarget[t] == 0 ? 256 : timerTarget[t];
        if (++timerStage[t] >= target) {
            timerStage[t] = 0;
            timerOut[t] = (timerOut[t] + 1) & 15;
        }
    }

    private int read(int address) {
        if (address >= 0xF0 && address <= 0xFF) {
            return switch (address) {
                case 0xF2 -> dspAddr;
                case 0xF3 -> dsp[dspAddr & 0x7F];
                case 0xF4, 0xF5, 0xF6, 0xF7 -> fromCpu[address - 0xF4];
                case 0xF8, 0xF9 -> aram[address] & 0xFF;
                case 0xFD, 0xFE, 0xFF -> {
                    int v = timerOut[address - 0xFD];
                    timerOut[address - 0xFD] = 0;
                    yield v;
                }
                default -> 0;   // $F0, $F1, $FA-$FC are write-only
            };
        }
        if (address >= 0xFFC0 && (control & 0x80) != 0) {
            throw new IllegalStateException(String.format(
                    "the SPC700 read $%04X in the boot ROM, which dampf's emulator does not have "
                            + "(a driver maps it out with bit 7 of CONTROL, $F1)", address));
        }
        return aram[address] & 0xFF;
    }

    private void write(int address, int value) {
        aram[address] = (byte) value;       /* the RAM under the registers takes the write too */
        if (address < 0xF0 || address > 0xFF) {
            return;
        }
        switch (address) {
            case 0xF1 -> {
                for (int t = 0; t < 3; t++) {
                    if ((value >> t & 1) != 0 && (control >> t & 1) == 0) {
                        timerStage[t] = 0;
                        timerOut[t] = 0;
                    }
                }
                if ((value & 0x10) != 0) {
                    fromCpu[0] = 0;
                    fromCpu[1] = 0;
                }
                if ((value & 0x20) != 0) {
                    fromCpu[2] = 0;
                    fromCpu[3] = 0;
                }
                control = value;
            }
            case 0xF2 -> dspAddr = value;
            case 0xF3 -> {
                if (dspAddr < 0x80) {
                    dsp[dspAddr] = value;
                }
            }
            case 0xF4, 0xF5, 0xF6, 0xF7 -> toCpu[address - 0xF4] = value;
            case 0xFA, 0xFB, 0xFC -> timerTarget[address - 0xFA] = value;
            default -> { }
        }
    }
}
