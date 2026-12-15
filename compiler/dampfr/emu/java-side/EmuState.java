/* Runs ROMs in dampf's emulator and prints the state each one ends in, as `dampfr-emu state` does:
 * dampfrEmuDiff compares the two. Arguments: the ROMs. The state: the clocks, the registers, and the
 * FNV-1a of the RAM and of the audio RAM.
 */

import dampf.emu.Cpu65816;
import dampf.emu.Snes;
import java.nio.file.Path;

public final class EmuState {
    private static final long LIMIT = 2_000_000_000L;

    public static void main(String[] args) throws Exception {
        for (String rom : args) {
            Snes snes = Snes.load(Path.of(rom));
            boolean done = snes.run(LIMIT);
            Cpu65816 cpu = snes.cpu();
            System.out.println(rom + ": " + String.format("%s clock=%d cycles=%d master=%d accesses=%d "
                    + "interrupts=%d a=%x x=%x y=%x s=%x d=%x dbr=%x pc=%x p=%x ram=%x aram=%x", done ? "done" : "limit",
                    snes.masterClock(), cpu.cycles, cpu.master, cpu.accesses, cpu.interrupts, cpu.a, cpu.x, cpu.y, cpu.s, cpu.d,
                    cpu.dbr, cpu.pbr << 16 | cpu.pc, cpu.p(), fnv(snes.wram()), fnv(snes.apu().aram())));
        }
    }

    private static long fnv(byte[] bytes) {
        long h = 0xCBF29CE484222325L;
        for (byte b : bytes) {
            h = (h ^ (b & 0xFF)) * 0x100000001B3L;
        }
        return h;
    }
}
