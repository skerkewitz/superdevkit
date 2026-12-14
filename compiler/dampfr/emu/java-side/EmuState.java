/* Runs ROMs in dampf's emulator and prints the state each one ends in, as `dampfr-emu state` does:
 * dampfrEmuDiff compares the two. Arguments: the ROMs. A program that starts the SPC700 is "sound":
 * dampfr's emulator does not have that processor.
 */

import dampf.emu.Cpu65816;
import dampf.emu.Snes;
import java.nio.file.Path;

public final class EmuState {
    private static final long LIMIT = 2_000_000_000L;

    public static void main(String[] args) throws Exception {
        for (String rom : args) {
            Snes snes = Snes.load(Path.of(rom));
            boolean[] sound = {false};
            snes.apu().onMessage((p1, p2, p3) -> sound[0] = true);   // (a message comes only after the jump)
            boolean done = snes.run(LIMIT);
            Cpu65816 cpu = snes.cpu();
            long ram = 0xCBF29CE484222325L;
            for (byte b : snes.wram()) {
                ram = (ram ^ (b & 0xFF)) * 0x100000001B3L;
            }
            System.out.println(rom + ": " + (sound[0] ? "sound" : String.format("%s clock=%d cycles=%d master=%d accesses=%d "
                    + "interrupts=%d a=%x x=%x y=%x s=%x d=%x dbr=%x pc=%x p=%x ram=%x", done ? "done" : "limit", snes.masterClock(),
                    cpu.cycles, cpu.master, cpu.accesses, cpu.interrupts, cpu.a, cpu.x, cpu.y, cpu.s, cpu.d, cpu.dbr,
                    cpu.pbr << 16 | cpu.pc, cpu.p(), ram)));
        }
    }
}
