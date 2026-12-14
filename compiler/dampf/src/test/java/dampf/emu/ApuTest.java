package dampf.emu;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import org.junit.jupiter.api.Test;

/** The APU's I/O registers and timers, with small programs uploaded through the boot protocol. */
class ApuTest {
    /** Master cycles per SPC700 cycle, about 21. */
    private static final long SPC = 21;

    private long master;

    /** Uploads the program to $0200 as the kit does (lib/snes/sfx.c) and jumps to it. */
    private Apu boot(int... program) {
        Apu apu = new Apu();
        assertEquals(0xAA, apu.cpuRead(0, master));
        apu.cpuWrite(1, 1, master);
        apu.cpuWrite(2, 0x00, master);
        apu.cpuWrite(3, 0x02, master);
        apu.cpuWrite(0, 0xCC, master);
        for (int i = 0; i < program.length; i++) {
            apu.cpuWrite(1, program[i], master);
            apu.cpuWrite(0, i, master);
            assertEquals(i & 0xFF, apu.cpuRead(0, master));
        }
        apu.cpuWrite(2, 0x00, master);
        apu.cpuWrite(3, 0x02, master);
        apu.cpuWrite(1, 0, master);
        apu.cpuWrite(0, program.length + 2, master);
        return apu;
    }

    @Test
    void timerZeroCountsAtItsTarget() {
        Apu apu = boot(
                0x8F, 0x10, 0xFA,   // mov $FA,#16: timer 0 every 16 steps of 128 cycles
                0x8F, 0x01, 0xF1,   // mov $F1,#1: timer 0 on, the boot ROM off
                0xE4, 0xFD,         // loop: mov a,$FD
                0xF0, 0xFC,         //       beq loop
                0xC4, 0xF4,         // mov $F4,a: the count to port 0
                0x2F, 0xFE);        // bra *
        int kick = 14 + 2;
        // 2,048 cycles to the first count: still the kick's echo before, the count after
        assertEquals(kick, apu.cpuRead(0, master + 1900 * SPC));
        assertEquals(1, apu.cpuRead(0, master + 2200 * SPC));
        assertEquals(0x10, apu.aram()[0xFA]);   // the register's write lands in the RAM too
    }

    @Test
    void theBootCodeLeavesItsRegistersAndAddress() {
        Apu apu = boot(
                0x9D,               // mov x,sp
                0xD8, 0xF5,         // mov $F5,x
                0xE4, 0x01,         // mov a,$01: the jump address's high byte
                0xC4, 0xF6,         // mov $F6,a
                0xFC,               // inc y: 1 if the boot code left Y at 0
                0xCB, 0xF7,         // mov $F7,y
                0x2F, 0xFE);        // bra *
        assertEquals(0xEF, apu.cpuRead(1, master + 200 * SPC));
        assertEquals(0x02, apu.cpuRead(2, master + 200 * SPC));
        assertEquals(0x01, apu.cpuRead(3, master + 200 * SPC));
    }

    @Test
    void controlClearsThePortsFromTheCpu() {
        Apu apu = boot(
                0xE4, 0xF6,         // mov a,$F6: what the CPU wrote on port 2
                0xC4, 0xF5,         // mov $F5,a
                0x8F, 0x30, 0xF1,   // mov $F1,#$30: clear ports 0-3 (from the CPU)
                0xE4, 0xF6,         // mov a,$F6
                0xBC,               // inc a: 1 if the port was cleared
                0xC4, 0xF7,         // mov $F7,a
                0x2F, 0xFE);        // bra *
        apu.cpuWrite(2, 0x5A, master);
        assertEquals(0x5A, apu.cpuRead(1, master + 200 * SPC));
        assertEquals(0x01, apu.cpuRead(3, master + 200 * SPC));
    }

    @Test
    void readingTheBootRomStops() {
        Apu apu = boot(
                0xE5, 0xC0, 0xFF,   // mov a,$FFC0 with the boot ROM still mapped
                0x2F, 0xFE);
        IllegalStateException e = assertThrows(IllegalStateException.class, () -> apu.cpuRead(0, master + 200 * SPC));
        assertTrue(e.getMessage().contains("boot ROM"), e.getMessage());
    }
}
