package superdevkit;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.io.ByteArrayOutputStream;
import java.io.PrintStream;
import org.junit.jupiter.api.Test;

/** The command's version is the kit's, and it prints a usage its new users can read. */
class MainTest {
    @Test
    void versionIsTheKits() {
        PrintStream old = System.out;
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        System.setOut(new PrintStream(out));
        try {
            Main.run(new String[] { "--version" });
        } finally {
            System.setOut(old);
        }
        assertTrue(out.toString().equals("superdevkit " + dampf.Main.version() + System.lineSeparator()), out.toString());
    }

    @Test
    void bareCommandPrintsUsageOnStdout() {
        Run r = run(new String[] {});
        assertEquals(0, r.status, r.err);
        assertTrue(r.out.contains("usage: superdevkit"), r.out);
        assertTrue(r.out.contains("init"), r.out);
        assertTrue(r.out.contains("build"), r.out);
        assertTrue(r.out.contains("run"), r.out);
        assertTrue(r.out.contains("book:"), r.out);
        assertTrue(r.err.isEmpty(), r.err);
    }

    @Test
    void helpFlagPrintsUsageOnStdout() {
        for (String flag : new String[] { "--help", "-h" }) {
            Run r = run(new String[] { flag });
            assertEquals(0, r.status, flag + ": " + r.err);
            assertTrue(r.out.contains("usage: superdevkit"), flag + ": " + r.out);
            assertTrue(r.err.isEmpty(), flag + ": " + r.err);
        }
    }

    @Test
    void unknownCommandErrorsOnStderr() {
        Run r = run(new String[] { "nope" });
        assertEquals(2, r.status);
        assertTrue(r.err.contains("usage: superdevkit"), r.err);
        assertTrue(r.out.isEmpty(), r.out);
    }

    @Test
    void subcommandHelpPrintsItsFlags() {
        Run init = run(new String[] { "init", "--help" });
        assertEquals(0, init.status, init.err);
        assertTrue(init.out.contains("--from"), init.out);
        assertTrue(init.err.isEmpty(), init.err);

        Run build = run(new String[] { "build", "--help" });
        assertEquals(0, build.status, build.err);
        assertTrue(build.out.contains("snes") && build.out.contains("linux"), build.out);

        Run runCmd = run(new String[] { "run", "-h" });
        assertEquals(0, runCmd.status, runCmd.err);
        assertTrue(runCmd.out.contains("--verbose"), runCmd.out);
        assertTrue(runCmd.out.contains("--debug"), runCmd.out);

        Run gen = run(new String[] { "gen", "--help" });
        assertEquals(0, gen.status, gen.err);
        assertTrue(gen.out.contains("build/gen"), gen.out);

        Run png = run(new String[] { "png", "--help" });
        assertEquals(0, png.status, png.err);
        assertTrue(png.out.contains("mode7"), png.out);

        Run sfx = run(new String[] { "sfx", "--help" });
        assertEquals(0, sfx.status, sfx.err);
        assertTrue(sfx.out.contains("BRR"), sfx.out);

        Run studio = run(new String[] { "studio", "--help" });
        assertEquals(0, studio.status, studio.err);
        assertTrue(studio.out.contains("usage: superdevkit studio") && studio.out.contains("--no-open"), studio.out);
    }

    @Test
    void subcommandHelpDoesNotRunTheCommand() {
        // init with --help must not create a folder, even with a NAME.
        Run r = run(new String[] { "init", "would-be-created", "--help" });
        assertEquals(0, r.status, r.err);
        assertTrue(r.out.contains("usage: superdevkit init"), r.out);
        assertFalse(java.nio.file.Files.exists(java.nio.file.Path.of("would-be-created")),
                "init --help must not create the folder");
    }

    private static Run run(String[] args) {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        ByteArrayOutputStream err = new ByteArrayOutputStream();
        int status = Main.run(args, new PrintStream(out), new PrintStream(err));
        return new Run(status, out.toString(), err.toString());
    }

    private record Run(int status, String out, String err) {
    }
}
