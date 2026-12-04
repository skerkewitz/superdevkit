package superdevkit.explorer;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * A tiny JSON helper, enough for the explorer's one request shape and its response: a parser that
 * reads one object of strings, numbers, booleans and null (no nested objects or arrays), and
 * encoders for strings and lists of strings.
 */
final class Json {
    private Json() {}

    static String escape(String s) {
        if (s == null) return "";
        StringBuilder b = new StringBuilder(s.length() + 2);
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            switch (c) {
                case '"' -> b.append("\\\"");
                case '\\' -> b.append("\\\\");
                case '\n' -> b.append("\\n");
                case '\r' -> b.append("\\r");
                case '\t' -> b.append("\\t");
                case '\b' -> b.append("\\b");
                case '\f' -> b.append("\\f");
                default -> {
                    if (c < 0x20) b.append(String.format("\\u%04x", (int) c));
                    else b.append(c);
                }
            }
        }
        return b.toString();
    }

    static String string(String s) { return "\"" + escape(s) + "\""; }

    static String array(List<String> items) {
        StringBuilder b = new StringBuilder().append('[');
        for (int i = 0; i < items.size(); i++) {
            if (i > 0) b.append(',');
            b.append(string(items.get(i)));
        }
        return b.append(']').toString();
    }

    /** One flat JSON object: {@code {"a": "x", "b": 3, "c": true}}. */
    static Map<String, Object> parseObject(String text) {
        Parser p = new Parser(text);
        p.skip();
        p.expect('{');
        Map<String, Object> out = new LinkedHashMap<>();
        p.skip();
        if (p.peek() == '}') { p.pos++; return out; }
        while (true) {
            p.skip();
            String key = p.readString();
            p.skip();
            p.expect(':');
            p.skip();
            out.put(key, p.readValue());
            p.skip();
            char c = p.peek();
            if (c == ',') { p.pos++; continue; }
            if (c == '}') { p.pos++; return out; }
            throw new RuntimeException("expected ',' or '}' at " + p.pos);
        }
    }

    private static final class Parser {
        final String s;
        int pos;
        Parser(String s) { this.s = s; }

        char peek() {
            if (pos >= s.length()) throw new RuntimeException("end of input");
            return s.charAt(pos);
        }

        void expect(char c) {
            if (peek() != c) throw new RuntimeException("expected '" + c + "' at " + pos);
            pos++;
        }

        void skip() {
            while (pos < s.length() && Character.isWhitespace(s.charAt(pos))) pos++;
        }

        String readString() {
            expect('"');
            StringBuilder b = new StringBuilder();
            while (pos < s.length()) {
                char c = s.charAt(pos++);
                if (c == '"') return b.toString();
                if (c == '\\' && pos < s.length()) {
                    char e = s.charAt(pos++);
                    switch (e) {
                        case '"', '\\', '/' -> b.append(e);
                        case 'n' -> b.append('\n');
                        case 'r' -> b.append('\r');
                        case 't' -> b.append('\t');
                        case 'b' -> b.append('\b');
                        case 'f' -> b.append('\f');
                        case 'u' -> {
                            if (pos + 4 > s.length()) throw new RuntimeException("bad \\u at " + pos);
                            b.append((char) Integer.parseInt(s.substring(pos, pos + 4), 16));
                            pos += 4;
                        }
                        default -> throw new RuntimeException("bad escape \\" + e);
                    }
                } else {
                    b.append(c);
                }
            }
            throw new RuntimeException("unterminated string");
        }

        Object readValue() {
            char c = peek();
            if (c == '"') return readString();
            if (c == 't') { expectLiteral("true"); return Boolean.TRUE; }
            if (c == 'f') { expectLiteral("false"); return Boolean.FALSE; }
            if (c == 'n') { expectLiteral("null"); return null; }
            if (c == '[') return readArray();
            if (c == '{') throw new RuntimeException("nested objects not supported");
            return readNumber();
        }

        void expectLiteral(String word) {
            if (pos + word.length() > s.length() || !s.startsWith(word, pos)) {
                throw new RuntimeException("expected '" + word + "' at " + pos);
            }
            pos += word.length();
        }

        List<Object> readArray() {
            expect('[');
            List<Object> out = new ArrayList<>();
            skip();
            if (peek() == ']') { pos++; return out; }
            while (true) {
                skip();
                out.add(readValue());
                skip();
                char c = peek();
                if (c == ',') { pos++; continue; }
                if (c == ']') { pos++; return out; }
                throw new RuntimeException("expected ',' or ']' at " + pos);
            }
        }

        Number readNumber() {
            int start = pos;
            if (peek() == '-') pos++;
            while (pos < s.length() && "0123456789.eE+-".indexOf(s.charAt(pos)) >= 0) pos++;
            String n = s.substring(start, pos);
            if (n.contains(".") || n.contains("e") || n.contains("E")) return Double.parseDouble(n);
            return Long.parseLong(n);
        }
    }
}
