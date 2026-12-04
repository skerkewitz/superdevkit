package superdevkit.explorer;

import java.io.IOException;

/**
 * The dampf explorer: a local web UI with C source on the left and the assembly dampf writes on the
 * right. Starts a small HTTP server that serves the static UI and a {@code POST /api/compile}
 * endpoint which calls dampf's compiler in-process.
 *
 * <pre>
 * dampf-explorer                         listens on 127.0.0.1:17272
 * dampf-explorer --port 8080             listens on 127.0.0.1:8080
 * dampf-explorer --host 0.0.0.0          listens on all interfaces (LAN access)
 * dampf-explorer --version               prints the version
 * </pre>
 *
 * Future: a Compiler Explorer (godbolt.org) adapter can wrap {@link CompileService} to speak the
 * standard /api/compiler/&lt;id&gt;/compile protocol so dampf plugs into the real site.
 */
public final class Main {
    private Main() {}

    public static void main(String[] args) throws IOException {
        String host = "127.0.0.1";
        int port = 17272;
        for (int i = 0; i < args.length; i++) {
            switch (args[i]) {
                case "--version" -> { System.out.println("dampf-explorer " + dampf.Main.version()); return; }
                case "--port" -> port = Integer.parseInt(args[++i]);
                case "--host" -> host = args[++i];
                case "--help", "-h" -> { usage(); return; }
                default -> { System.err.println("unknown option: " + args[i]); usage(); System.exit(2); }
            }
        }
        ExplorerServer server = new ExplorerServer(host, port);
        server.start();
        System.out.println("dampf-explorer listening on http://" + host + ":" + port + "  (Ctrl+C to stop)");
    }

    private static void usage() {
        System.err.println("usage: dampf-explorer [--host HOST] [--port PORT]");
        System.err.println("       dampf-explorer --version");
    }
}
