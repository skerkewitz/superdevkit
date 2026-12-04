package superdevkit.explorer;

import com.sun.net.httpserver.HttpExchange;
import com.sun.net.httpserver.HttpHandler;
import com.sun.net.httpserver.HttpServer;
import java.io.IOException;
import java.io.InputStream;
import java.net.InetSocketAddress;
import java.nio.charset.StandardCharsets;
import java.util.Map;
import java.util.concurrent.Executors;

/**
 * The HTTP layer: static assets of the UI from the class path (under {@code /}) and the
 * {@code POST /api/compile} endpoint that compiles source with {@link CompileService}.
 */
public final class ExplorerServer {
    private final HttpServer server;

    public ExplorerServer(String host, int port) throws IOException {
        server = HttpServer.create(new InetSocketAddress(host, port), 0);
        server.setExecutor(Executors.newFixedThreadPool(4));
        server.createContext("/api/compile", new CompileHandler());
        server.createContext("/", new StaticHandler());
    }

    public void start() { server.start(); }
    public void stop() { server.stop(0); }
    public int port() { return server.getAddress().getPort(); }

    private static final class StaticHandler implements HttpHandler {
        private static final Map<String, String> TYPES = Map.of(
                ".html", "text/html; charset=utf-8",
                ".js", "application/javascript; charset=utf-8",
                ".css", "text/css; charset=utf-8",
                ".svg", "image/svg+xml",
                ".ico", "image/x-icon");

        @Override public void handle(HttpExchange ex) throws IOException {
            String path = ex.getRequestURI().getPath();
            if (path.equals("/")) path = "/index.html";
            // keep it inside the resource folder: no .. tricks, no absolute path
            if (path.contains("..") || !path.startsWith("/")) { send(ex, 400, "bad path"); return; }
            String resource = "superdevkit/explorer/web" + path;
            try (InputStream in = ExplorerServer.class.getClassLoader().getResourceAsStream(resource)) {
                if (in == null) { send(ex, 404, "not found: " + path); return; }
                byte[] body = in.readAllBytes();
                String type = "application/octet-stream";
                int dot = path.lastIndexOf('.');
                if (dot >= 0) type = TYPES.getOrDefault(path.substring(dot), type);
                ex.getResponseHeaders().set("Content-Type", type);
                ex.getResponseHeaders().set("Cache-Control", "no-store");
                ex.sendResponseHeaders(200, body.length);
                ex.getResponseBody().write(body);
                ex.getResponseBody().close();
            }
        }
    }

    private static final class CompileHandler implements HttpHandler {
        private final CompileService service = new CompileService();

        @Override public void handle(HttpExchange ex) throws IOException {
            if (!"POST".equals(ex.getRequestMethod())) { send(ex, 405, "POST only"); return; }
            String body;
            try (InputStream in = ex.getRequestBody()) {
                body = new String(in.readAllBytes(), StandardCharsets.UTF_8);
            }
            Map<String, Object> req;
            try {
                req = Json.parseObject(body);
            } catch (RuntimeException e) {
                send(ex, 400, "{\"error\":\"bad JSON: " + Json.escape(e.getMessage()) + "\"}");
                return;
            }
            String source = (String) req.getOrDefault("source", "");
            String backend = (String) req.getOrDefault("backend", "mir");
            boolean keepInlined = Boolean.TRUE.equals(req.get("keepInlined"));
            boolean fastRom = !Boolean.FALSE.equals(req.get("fastRom"));
            CompileService.Response resp = service.compile(source, backend, keepInlined, fastRom);
            byte[] payload = resp.toJson().getBytes(StandardCharsets.UTF_8);
            ex.getResponseHeaders().set("Content-Type", "application/json; charset=utf-8");
            ex.sendResponseHeaders(200, payload.length);
            ex.getResponseBody().write(payload);
            ex.getResponseBody().close();
        }
    }

    private static void send(HttpExchange ex, int code, String body) throws IOException {
        byte[] b = body.getBytes(StandardCharsets.UTF_8);
        ex.sendResponseHeaders(code, b.length);
        ex.getResponseBody().write(b);
        ex.getResponseBody().close();
    }
}
