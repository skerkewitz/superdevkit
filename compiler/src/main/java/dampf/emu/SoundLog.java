package dampf.emu;

import java.util.ArrayList;
import java.util.List;

/**
 * The lines of sound.txt from the messages the CPU sends the driver after the boot code's jump
 * ({@link Apu.MessageListener}), as the desktop's check writes them (ADR-6G3E49C5): a message with
 * port 1 below $80 is a DSP write, "RR VV"; port 1 from $80 on is a command of Krautrecker's driver
 * (port interface 1, ADR-6G3HKN6P): $80 "play", $81 "stop", $82 the address of the next load, $83
 * a load of the byte count on ports 2-3, whose bytes come three a message and make one line, "load
 * AAAA NNNN H" with the FNV-1a of each byte with its address. Other commands are "command PP QQ RR".
 */
public final class SoundLog {
    private static final long FNV_START = 2166136261L;
    private static final long FNV_PRIME = 16777619L;

    private final List<String> lines = new ArrayList<>();
    private int address;
    private int from;
    private int count;
    private int left;       /* bytes of the load still to come */
    private int at;
    private long hash;

    /** A message of the CPU, {@code when} "init" or the tick after which it came. */
    public void message(String when, int port1, int port2, int port3) {
        if (left > 0) {
            for (int b : new int[] { port1, port2, port3 }) {
                if (left > 0) {
                    hash = hashByte(hash, at, b);
                    at = (at + 1) & 0xFFFF;
                    left--;
                }
            }
            if (left == 0) {
                loaded(when);
            }
            return;
        }
        if (port1 < 0x80) {
            lines.add(String.format("%s %02x %02x", when, port1, port2));
            return;
        }
        switch (port1) {
            case 0x80 -> lines.add(when + " play");
            case 0x81 -> lines.add(when + " stop");
            case 0x82 -> address = port2 | port3 << 8;
            case 0x83 -> {
                from = address;
                at = address;
                count = port2 | port3 << 8;
                left = count;
                hash = FNV_START;
                if (count == 0) {
                    loaded(when);
                }
            }
            default -> lines.add(String.format("%s command %02x %02x %02x", when, port1, port2, port3));
        }
    }

    /** A line of its own, as the uploads' "aram H". */
    public void add(String line) {
        lines.add(line);
    }

    public List<String> lines() {
        return lines;
    }

    /** The FNV-1a step of sound.txt: the address's low and high byte, then the value. */
    static long hashByte(long h, int address, int value) {
        h = ((h ^ (address & 0xFF)) * FNV_PRIME) & 0xFFFFFFFFL;
        h = ((h ^ (address >> 8 & 0xFF)) * FNV_PRIME) & 0xFFFFFFFFL;
        return ((h ^ value) * FNV_PRIME) & 0xFFFFFFFFL;
    }

    private void loaded(String when) {
        lines.add(String.format("%s load %04x %04x %08x", when, from, count, hash));
    }
}
