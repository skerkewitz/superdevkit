package superdevkit.map;

import java.io.IOException;
import java.math.BigDecimal;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Comparator;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import java.util.stream.Collectors;
import superdevkit.AtomicWrite;
import superdevkit.Json;
import superdevkit.Json.Value;
import superdevkit.gfx.ConvertException;
import superdevkit.gfx.Png;

/**
 * A level file ({@code *.map.json}, which the Map Lab edits; tools/map_lab.md has the format) to a
 * C header for the game ({@code superdevkit map}, ADR-6H6C4G77).
 *
 * <p>The header has macros only: the grids as initializers ({@code STAGE1_LOOKS}) and everything
 * else as lists ({@code STAGE1_WAVE_LIST(X)}, one {@code X(...)} an entry). The game makes the tables
 * it needs from them, in the types it wants, and what it does not use costs no ROM. Names go out as
 * identifiers ({@code BEERMAT}) for the game to paste to its own, so one that the game does not
 * know is an error of the compiler.
 *
 * <p>The rules that choose the look of a cell are the ones of the Map Lab (ruleFor, variant and
 * drawCell there); a test of the Lab compares the two.
 *
 * <p>server/map is this converter in Rust, for the studio (ADR-6HBMHPER): a change here is made there
 * too, and the build's task studioMapDiff fails until the two write the same header and messages.
 */
public final class MapToC {
    private static final int TILE = 8;
    private static final List<String> RULES = List.of("tiles", "edges", "blocks", "auto");
    private static final Set<String> KIND_KEYS = Set.of("char", "name", "sheet", "tiles", "edges", "blocks", "auto", "joins", "unique", "palette");

    private final Path file;
    private final Path root;
    private final String prefix;
    private final Map<String, Integer> blocksOf = new HashMap<>();   // sheet -> how many blocks it has
    private final Map<String, int[]> colours = new HashMap<>();      // palette, or sheet with one of its own -> 16 colours of 15 bits
    private final Set<String> palettes = new LinkedHashSet<>();       // the names in "palettes"
    private final Set<String> paletteIds = new LinkedHashSet<>(Set.of("NONE"));
    private final Set<String> slots = new LinkedHashSet<>();          // the palettes the kinds and pictures behind name
    private final List<Kind> kinds = new ArrayList<>();
    private final Map<Character, Integer> byChar = new HashMap<>();
    private final StringBuilder out = new StringBuilder();
    private final Set<String> macros = new LinkedHashSet<>();
    private int cell;

    /** How a cell can look: a block of a sheet (null: nothing), mirrored or not. */
    private record Look(int kind, String sheet, String palette, int block, boolean mirrorX, boolean mirrorY) {}

    /** One rule of "auto": the nine cells of its pattern, its blocks, the mirrored forms it fits in. */
    private record Rule(String around, List<Integer> blocks, boolean x, boolean y) {}

    /** {@code blocks}: one or three, or null; {@code auto}: the rules or null; {@code drawn}: by neither, but by tiles. */
    private record Kind(String name, String id, char c, boolean unique, String sheet, String palette, List<Integer> blocks, List<Rule> auto,
                        boolean drawn, Set<String> joins, Map<String, Value> own) {}

    /** Whether the cell next to one, at (dx, dy), joins it; null outside the level. */
    private interface Neighbour {
        Boolean joins(int dx, int dy);
    }

    private MapToC(Path file, Path root, String name) {
        this.file = file;
        this.root = root;
        this.prefix = name.toUpperCase(Locale.ROOT);
    }

    /**
     * Converts a level file and writes NAME.h into {@code outDir}. The paths of its sheets are
     * relative to {@code root}, the folder of superdevkit.toml.
     */
    public static void convert(Path file, String name, Path outDir, Path root) throws IOException, ConvertException {
        if (!name.matches("[A-Za-z_][A-Za-z0-9_]*")) {
            throw new ConvertException("'" + name + "' is no C name");
        }
        Value doc;
        try {
            doc = Json.parse(Files.readString(file));
        } catch (Json.SyntaxError e) {
            throw new ConvertException(file + ": " + e.getMessage());
        }
        String header = new MapToC(file, root, name).header(doc);
        Files.createDirectories(outDir);
        AtomicWrite.writeString(outDir.resolve(name + ".h"), header);
    }

    /** The folder the sheets of a level file are found from: the nearest one above with a superdevkit.toml, or its own. */
    public static Path rootOf(Path file) {
        Path own = file.toAbsolutePath().normalize().getParent();
        for (Path p = own; p != null; p = p.getParent()) {
            if (Files.isRegularFile(p.resolve("superdevkit.toml"))) {
                return p;
            }
        }
        return own;
    }

    // ---- reading ---------------------------------------------------------------------------------

    private ConvertException error(Value at, String message) {
        return new ConvertException(file + ", line " + at.line() + ": " + message);
    }

    private Map<String, Value> object(Value v, String what) throws ConvertException {
        if (!v.isObject()) {
            throw error(v, what + " has to be an object");
        }
        return v.object();
    }

    private List<Value> array(Value v, String what) throws ConvertException {
        if (!v.isArray()) {
            throw error(v, what + " has to be a list");
        }
        return v.array();
    }

    private Value member(Value in, String key) throws ConvertException {
        Value v = object(in, "this").get(key);
        if (v == null) {
            throw error(in, "\"" + key + "\" is missing");
        }
        return v;
    }

    private String text(Value v, String what) throws ConvertException {
        if (!(v.v() instanceof String s)) {
            throw error(v, what + " has to be a text");
        }
        return s;
    }

    private int number(Value v, String what, int min, int max) throws ConvertException {
        if (!(v.v() instanceof BigDecimal d) || d.stripTrailingZeros().scale() > 0
                || d.compareTo(BigDecimal.valueOf(min)) < 0 || d.compareTo(BigDecimal.valueOf(max)) > 0) {
            throw error(v, what + " has to be a whole number from " + min + " to " + max);
        }
        return d.intValueExact();
    }

    private boolean flag(Value v, String what) throws ConvertException {
        if (!(v.v() instanceof Boolean b)) {
            throw error(v, what + " has to be true or false");
        }
        return b;
    }

    /** "beer tap" as BEER_TAP: the name as the game sees it. */
    private String id(Value at, String name) throws ConvertException {
        String s = name.toUpperCase(Locale.ROOT).replaceAll("[^A-Z0-9]+", "_").replaceAll("^_|_$", "");
        if (!s.matches("[A-Z][A-Z0-9_]*")) {
            throw error(at, "\"" + name + "\" makes no C name: it has to start with a letter of a to z");
        }
        return s;
    }

    /** id, and no two names of one list may become the same. */
    private String id(Value at, String name, Set<String> taken) throws ConvertException {
        String s = id(at, name);
        if (!taken.add(s)) {
            throw error(at, "two names become " + s + " in C, one of them is \"" + name + "\"");
        }
        return s;
    }

    private int block(Value v, String sheet) throws ConvertException {
        int n = number(v, "a block", 0, 65535);
        if (n >= blocksOf.get(sheet)) {
            throw error(v, "the sheet " + sheet + " has no block " + n);
        }
        return n;
    }

    private String sheet(Value in) throws ConvertException {
        Value v = member(in, "sheet");
        String s = text(v, "\"sheet\"");
        if (!blocksOf.containsKey(s)) {
            throw error(v, "no sheet \"" + s + "\"");
        }
        return s;
    }

    private void readSheets(Value doc) throws IOException, ConvertException {
        Value sheets = doc.object().get("sheets");
        if (sheets == null) {
            return;
        }
        for (Map.Entry<String, Value> e : object(sheets, "\"sheets\"").entrySet()) {
            Path png = root.resolve(text(e.getValue(), "a sheet"));
            if (!Files.isRegularFile(png)) {
                throw error(e.getValue(), "no such picture: " + png);
            }
            if (png.getFileName().toString().endsWith(".sprite.json")) {
                spriteSheet(e.getKey(), e.getValue(), png);
                continue;
            }
            Png.Image img = Png.read(png);
            id(e.getValue(), e.getKey(), paletteIds);
            if (img.indexed() && Arrays.stream(img.indices()).flatMapToInt(Arrays::stream).allMatch(i -> i < 16)) {
                int[] own = new int[16];
                for (int i = 0; i < Math.min(16, img.palette().length); i++) {
                    own[i] = colour(img.palette()[i][0], img.palette()[i][1], img.palette()[i][2]);
                }
                colours.put(e.getKey(), own);
            }
            blocksOf.put(e.getKey(), (img.width() / cell) * (img.height() / cell));
        }
    }

    /**
     * A sheet that is a sprite file (ADR-6HFKQTGA): its colours, and the size of its first layer, which all its layers
     * have; the asset compiler checks the rest of the file. The messages are superdevkit-map's (server/map/src/sprite.rs).
     */
    private void spriteSheet(String name, Value at, Path file) throws IOException, ConvertException {
        String noPalette = file + ": a sprite file has \"palette\", 1 to 16 colours as \"#rrggbb\"";
        String noLayers = file + ": a sprite file has \"layers\", each with its \"png\"";
        Value doc;
        try {
            doc = Json.parse(Files.readString(file));
        } catch (Json.SyntaxError x) {
            throw new ConvertException(file + ": " + x.getMessage());
        }
        if (!doc.isObject() || !(doc.object().get("palette") instanceof Value p) || !p.isArray()
                || p.array().isEmpty() || p.array().size() > 16) {
            throw new ConvertException(noPalette);
        }
        int[] own = new int[16];
        for (int i = 0; i < p.array().size(); i++) {
            if (!(p.array().get(i).v() instanceof String c) || !c.matches("#[0-9A-Fa-f]{6}")) {
                throw new ConvertException(noPalette);
            }
            int rgb = Integer.parseInt(c.substring(1), 16);
            own[i] = colour(rgb >> 16, rgb >> 8 & 0xFF, rgb & 0xFF);
        }
        if (!(doc.object().get("layers") instanceof Value l) || !l.isArray() || l.array().isEmpty()) {
            throw new ConvertException(noLayers);
        }
        for (Value layer : l.array()) {
            if (!layer.isObject() || !(layer.object().get("png") instanceof Value v) || !(v.v() instanceof String)) {
                throw new ConvertException(noLayers);
            }
        }
        Path first = root.resolve((String) l.array().get(0).object().get("png").v());
        if (!Files.isRegularFile(first)) {
            throw error(at, "no such picture: " + first);
        }
        Png.Image img = Png.read(first);
        id(at, name, paletteIds);
        colours.put(name, own);
        blocksOf.put(name, (img.width() / cell) * (img.height() / cell));
    }

    private static int colour(int r, int g, int b) {
        return r >> 3 | g >> 3 << 5 | b >> 3 << 10;
    }

    private void readPalettes(Value doc) throws ConvertException {
        Value all = doc.object().get("palettes");
        if (all == null) {
            return;
        }
        for (Map.Entry<String, Value> e : object(all, "\"palettes\"").entrySet()) {
            id(e.getValue(), e.getKey(), paletteIds);              // a sheet's name is taken: it names the sheet's own colours
            List<Value> list = array(e.getValue(), "a palette");
            if (list.isEmpty() || list.size() > 16) {
                throw error(e.getValue(), "palette " + e.getKey() + " needs 1 to 16 colours, it has " + list.size());
            }
            int[] own = new int[16];
            for (int i = 0; i < list.size(); i++) {
                String c = text(list.get(i), "a colour");
                if (!c.matches("#[0-9A-Fa-f]{6}")) {
                    throw error(list.get(i), "\"" + c + "\" is no colour: # and six digits, such as \"#f8c840\"");
                }
                int rgb = Integer.parseInt(c.substring(1), 16);
                own[i] = colour(rgb >> 16, rgb >> 8 & 0xFF, rgb & 0xFF);
            }
            palettes.add(e.getKey());
            colours.put(e.getKey(), own);
        }
    }

    private String paletteName(Value v, String name) throws ConvertException {
        if (!palettes.contains(name) && !blocksOf.containsKey(name)) {
            throw error(v, "no palette and no sheet \"" + name + "\"");
        }
        return name;
    }

    /** The palette of a kind or a picture behind: the one it names, or its sheet's. */
    private String palette(Value in, String sheet) throws ConvertException {
        Value v = in.object().get("palette");
        String name = v == null ? sheet : paletteName(v, text(v, "\"palette\""));
        slots.add(name);
        return name;
    }

    private void readKinds(Value doc) throws ConvertException {
        Value list = member(doc, "kinds");
        Set<String> ids = new LinkedHashSet<>();
        for (Value k : array(list, "\"kinds\"")) {
            String name = text(member(k, "name"), "\"name\"");
            String c = text(member(k, "char"), "\"char\"");
            if (c.length() != 1 || c.charAt(0) < ' ' || c.charAt(0) > '~') {
                throw error(k, "kind " + name + ": \"char\" has to be one ASCII character");
            }
            if (byChar.putIfAbsent(c.charAt(0), kinds.size()) != null) {
                throw error(k, "kind " + name + ": the character '" + c + "' is taken");
            }
            Map<String, Value> m = k.object();
            List<String> rules = RULES.stream().filter(m::containsKey).toList();
            if (rules.size() > 1) {
                throw error(k, "kind " + name + " has both \"" + String.join("\" and \"", rules) + "\"");
            }
            String sheet = rules.isEmpty() ? null : sheet(k);
            List<Integer> blocks = null;
            List<Rule> auto = null;
            if (m.containsKey("blocks")) {
                blocks = blocks(m.get("blocks"), sheet);
                if (blocks.size() != 1 && blocks.size() != 3) {
                    throw error(m.get("blocks"), "kind " + name + ": \"blocks\" needs 1 block or 3 (top, middle, bottom)");
                }
            } else if (m.containsKey("auto")) {
                auto = new ArrayList<>();
                for (Value r : array(m.get("auto"), "\"auto\"")) {
                    auto.add(rule(r, sheet));
                }
            }
            Set<String> joins = new LinkedHashSet<>();
            if (m.containsKey("joins")) {
                for (Value j : array(m.get("joins"), "\"joins\"")) {
                    joins.add(text(j, "a name in \"joins\""));
                }
            }
            Map<String, Value> own = new LinkedHashMap<>();
            m.forEach((key, v) -> {
                if (!KIND_KEYS.contains(key) && (v.v() instanceof Boolean || v.v() instanceof BigDecimal)) {
                    own.put(key, v);
                }
            });
            kinds.add(new Kind(name, id(k, name, ids), c.charAt(0), m.containsKey("unique") && flag(m.get("unique"), "\"unique\""),
                    sheet, sheet == null ? null : palette(k, sheet), blocks, auto, sheet != null && blocks == null && auto == null, joins, own));
        }
        if (kinds.isEmpty()) {
            throw error(list, "\"kinds\" has to list at least one kind of cell");
        }
        for (Kind k : kinds) {
            for (String j : k.joins()) {
                if (kinds.stream().noneMatch(o -> o.name().equals(j))) {
                    throw error(list, "kind " + k.name() + " joins " + j + ", which is no kind");
                }
            }
        }
    }

    private List<Integer> blocks(Value v, String sheet) throws ConvertException {
        List<Integer> blocks = new ArrayList<>();
        for (Value b : array(v, "\"blocks\"")) {
            blocks.add(block(b, sheet));
        }
        if (blocks.isEmpty()) {
            throw error(v, "\"blocks\" needs at least one block");
        }
        return blocks;
    }

    private Rule rule(Value r, String sheet) throws ConvertException {
        String around = text(member(r, "around"), "\"around\"");
        if (!around.matches("[-+?]{3} [-+?]\\+[-+?] [-+?]{3}")) {
            throw error(r, "\"around\" needs three times three of + - ? with a + in the middle");
        }
        Value mirror = r.object().get("mirror");
        String m = mirror == null ? "" : text(mirror, "\"mirror\"");
        if (mirror != null && !Set.of("x", "y", "xy").contains(m)) {
            throw error(mirror, "\"mirror\" has to be x, y or xy");
        }
        return new Rule(around.replace(" ", ""), blocks(member(r, "blocks"), sheet), m.contains("x"), m.contains("y"));
    }

    // ---- how a cell looks ------------------------------------------------------------------------

    /** Which of n variants cell (x, y) shows: variant in tools/map_lab.html. */
    static int variant(int x, int y, int n) {
        int h = x * 374761393 + y * 668265263;
        h = (h ^ h >>> 13) * 1274126177;
        return Integer.remainderUnsigned(h ^ h >>> 16, n);
    }

    private static boolean fits(Rule r, boolean mx, boolean my, Neighbour near) {
        for (int i = 0; i < 9; i++) {
            char c = r.around().charAt(i);
            if (c == '?' || i == 4) {
                continue;
            }
            int dx = i % 3 - 1, dy = i / 3 - 1;
            boolean joins = !Boolean.FALSE.equals(near.joins(mx ? -dx : dx, my ? -dy : dy));   // beyond the edge the kind goes on
            if (joins != (c == '+')) {
                return false;
            }
        }
        return true;
    }

    private Look look(int kind, int x, int y, Neighbour near) {
        Kind k = kinds.get(kind);
        if (k.blocks() != null) {
            int part = k.blocks().size() == 1 || Boolean.FALSE.equals(near.joins(0, -1)) ? 0
                    : Boolean.FALSE.equals(near.joins(0, 1)) ? 2 : 1;
            return new Look(kind, k.sheet(), k.palette(), k.blocks().get(part), false, false);
        }
        if (k.auto() != null) {
            for (Rule r : k.auto()) {
                for (int m = 0; m < 4; m++) {
                    boolean mx = (m & 1) != 0, my = (m & 2) != 0;
                    if ((!mx || r.x()) && (!my || r.y()) && fits(r, mx, my, near)) {
                        return new Look(kind, k.sheet(), k.palette(), r.blocks().get(variant(x, y, r.blocks().size())), mx, my);
                    }
                }
            }
        }
        return new Look(kind, null, null, 0, false, false);
    }

    // ---- writing ---------------------------------------------------------------------------------

    private String macro(Value at, String name) throws ConvertException {
        if (!macros.add(name)) {
            throw error(at, "two things would be called " + prefix + "_" + name + " in C; a type of object needs another name");
        }
        return prefix + "_" + name;
    }

    private void define(Value at, String name, int value) throws ConvertException {
        out.append("#define ").append(macro(at, name)).append(' ').append(value).append('\n');
    }

    /** A list: its count, and NAME_LIST(X) with one X(...) an entry. */
    private void list(Value at, String name, String comment, List<String> entries) throws ConvertException {
        out.append("\n/* ").append(comment).append(" */\n");
        define(at, name + "_COUNT", entries.size());
        out.append("#define ").append(macro(at, name + "_LIST")).append("(X)");
        for (String e : entries) {
            out.append(" \\\n    X(").append(e).append(')');
        }
        out.append('\n');
    }

    /** Grids of bytes as one initializer. */
    private void grids(Value at, String name, String comment, List<int[][]> grids) throws ConvertException {
        out.append("\n/* ").append(comment).append(" */\n#define ").append(macro(at, name)).append(" {");
        for (int[][] g : grids) {
            out.append(" \\\n    {");
            for (int[] row : g) {
                out.append(" \\\n        { ");
                for (int x = 0; x < row.length; x++) {
                    out.append(x == 0 ? "" : ",").append(row[x]);
                }
                out.append(" },");
            }
            out.append(" \\\n    },");
        }
        out.append(" \\\n}\n");
    }

    private static String own(Value v) {
        return v == null ? "0" : v.v() instanceof Boolean b ? (b ? "1" : "0") : ((BigDecimal) v.v()).toPlainString();
    }

    private String header(Value doc) throws IOException, ConvertException {
        object(doc, "the file");
        number(member(doc, "map_lab"), "\"map_lab\", the version of the format,", 1, 1);
        cell = number(member(doc, "cell"), "\"cell\"", TILE, 64);
        if (cell % TILE != 0) {
            throw error(member(doc, "cell"), "\"cell\" has to be a multiple of 8");
        }
        readSheets(doc);
        readPalettes(doc);
        readKinds(doc);

        Value levels = member(doc, "levels");
        List<Value> all = array(levels, "\"levels\"");
        if (all.isEmpty()) {
            throw error(levels, "\"levels\" has to list at least one level");
        }
        List<List<String>> texts = new ArrayList<>();
        int width = 0, height = 0;
        for (Value l : all) {
            List<String> rows = rows(l);
            texts.add(rows);
            width = Math.max(width, rows.getFirst().length());
            height = Math.max(height, rows.size());
        }

        out.append("/* Generated by superdevkit map from ").append(file.getFileName()).append(". Do not edit. */\n");
        out.append("#ifndef ").append(prefix).append("_MAP_H\n#define ").append(prefix).append("_MAP_H\n\n");   // not MAZE_H, which a game likes for a height
        out.append("/* The size of the grids in cells: the one of the largest level. */\n");
        define(levels, "WIDTH", width);
        define(levels, "HEIGHT", height);
        define(levels, "CELL", cell);

        Set<String> keys = new LinkedHashSet<>();
        kinds.forEach(k -> keys.addAll(k.own().keySet()));
        Set<String> keyIds = new LinkedHashSet<>();
        for (String k : keys) {
            id(member(doc, "kinds"), k, keyIds);
        }
        String ownNames = keys.isEmpty() ? "" : ", " + String.join(", ", keys);
        List<String> kindList = new ArrayList<>();
        for (Kind k : kinds) {
            kindList.add(k.id() + ", " + (k.palette() == null ? "NONE" : id(doc, k.palette())) + ownValues(k, keys));
        }
        list(levels, "KIND", "The kinds of cell, by their number in " + prefix + "_CELLS: X(KIND, PALETTE" + ownNames + ")", kindList);

        levels(doc, all, texts);
        List<int[][]> cells = new ArrayList<>(), looks = new ArrayList<>();
        Map<Look, Integer> index = index(texts);
        for (List<String> rows : texts) {
            int[][] c = new int[height][width], k = new int[height][width];
            for (int y = 0; y < rows.size(); y++) {
                for (int x = 0; x < rows.get(y).length(); x++) {
                    c[y][x] = byChar.get(rows.get(y).charAt(x));
                    k[y][x] = index.getOrDefault(lookAt(rows, x, y), 0);
                }
            }
            cells.add(c);
            looks.add(k);
        }
        String shape = "[" + prefix + "_LEVEL_COUNT][" + prefix + "_HEIGHT][" + prefix + "_WIDTH]";
        grids(levels, "CELLS", "The kind of every cell: uint8_t " + shape + ". A smaller level ends in " + kinds.getFirst().id(), cells);
        if (kinds.stream().noneMatch(Kind::drawn)) {
            List<String> entries = new ArrayList<>();
            for (Look l : index.keySet()) {
                entries.add(kinds.get(l.kind()).id() + ", " + (l.sheet() == null ? "NONE, NONE" : id(doc, l.sheet()) + ", " + id(doc, l.palette())) + ", " + l.block() + ", "
                        + (l.mirrorX() ? 1 : 0) + ", " + (l.mirrorY() ? 1 : 0) + ownValues(kinds.get(l.kind()), keys));
            }
            if (entries.size() > 256) {
                throw error(levels, "the cells look in " + entries.size() + " different ways, at most 256 fit into a byte a cell");
            }
            list(levels, "LOOK", "How cells look, by the number in " + prefix + "_LOOKS: X(KIND, SHEET, PALETTE, block, mirrored x, mirrored y" + ownNames + ")", entries);
            grids(levels, "LOOKS", "The look of every cell, chosen by the kinds' rules: uint8_t " + shape, looks);
        }
        objects(doc, all, texts);
        behind(doc);
        palettes(doc, all);
        return out.append("\n#endif\n").toString();
    }

    private static String ownValues(Kind k, Set<String> keys) {
        StringBuilder s = new StringBuilder();
        keys.forEach(key -> s.append(", ").append(own(k.own().get(key))));
        return s.toString();
    }

    private List<String> rows(Value level) throws ConvertException {
        Value v = member(level, "rows");
        List<String> rows = new ArrayList<>();
        for (Value r : array(v, "\"rows\"")) {
            String s = text(r, "a row");
            if (s.isEmpty() || !rows.isEmpty() && s.length() != rows.getFirst().length()) {
                throw error(r, s.length() + " cells, the first row has " + (rows.isEmpty() ? 0 : rows.getFirst().length()));
            }
            for (char c : s.toCharArray()) {
                if (!byChar.containsKey(c)) {
                    throw error(r, "no kind has the character '" + c + "'");
                }
            }
            rows.add(s);
        }
        if (rows.isEmpty()) {
            throw error(v, "\"rows\" needs at least one row");
        }
        for (Kind k : kinds) {
            long n = rows.stream().flatMapToInt(String::chars).filter(c -> c == k.c()).count();
            if (k.unique() && n != 1) {
                throw error(v, "the level needs exactly one " + k.name() + ", it has " + n);
            }
        }
        return rows;
    }

    private Look lookAt(List<String> rows, int x, int y) {
        int kind = byChar.get(rows.get(y).charAt(x));
        return look(kind, x, y, (dx, dy) -> {
            int nx = x + dx, ny = y + dy;
            if (ny < 0 || ny >= rows.size() || nx < 0 || nx >= rows.get(ny).length()) {
                return null;
            }
            int next = byChar.get(rows.get(ny).charAt(nx));
            return next == kind || kinds.get(kind).joins().contains(kinds.get(next).name());
        });
    }

    /** The looks the levels use, in the order of their kinds, the first one the first kind's. */
    private Map<Look, Integer> index(List<List<String>> texts) {
        Set<Look> found = new LinkedHashSet<>();
        found.add(look(0, 0, 0, (dx, dy) -> null));
        for (List<String> rows : texts) {
            for (int y = 0; y < rows.size(); y++) {
                for (int x = 0; x < rows.get(y).length(); x++) {
                    found.add(lookAt(rows, x, y));
                }
            }
        }
        Map<Look, Integer> index = new LinkedHashMap<>();
        found.stream().sorted(Comparator.comparingInt(Look::kind)).forEach(l -> index.put(l, index.size()));
        return index;
    }

    private void levels(Value doc, List<Value> all, List<List<String>> texts) throws ConvertException {
        Map<String, int[]> ranges = new LinkedHashMap<>();
        Value values = doc.object().get("values");
        if (values != null) {
            for (Map.Entry<String, Value> e : object(values, "\"values\"").entrySet()) {
                ranges.put(e.getKey(), range(e.getValue(), e.getKey()));
            }
        }
        List<String> entries = new ArrayList<>();
        Set<String> ids = new LinkedHashSet<>();
        for (int i = 0; i < all.size(); i++) {
            Value l = all.get(i), name = l.object().get("name");
            StringBuilder e = new StringBuilder(id(l, name == null ? "level " + (i + 1) : text(name, "\"name\""), ids));
            e.append(", ").append(texts.get(i).getFirst().length()).append(", ").append(texts.get(i).size());
            for (Map.Entry<String, int[]> r : ranges.entrySet()) {
                e.append(", ").append(number(member(member(l, "values"), r.getKey()), r.getKey(), r.getValue()[0], r.getValue()[1]));
            }
            entries.add(e.toString());
        }
        list(doc, "LEVEL", "The levels: X(NAME, width, height" + (ranges.isEmpty() ? "" : ", " + String.join(", ", ranges.keySet())) + ")", entries);
    }

    private int[] range(Value v, String what) throws ConvertException {
        List<Value> r = array(v, what);
        if (r.size() != 2) {
            throw error(v, what + " needs its smallest and its largest number");
        }
        int min = number(r.get(0), what, Integer.MIN_VALUE, Integer.MAX_VALUE);
        return new int[] { min, number(r.get(1), what, min, Integer.MAX_VALUE) };
    }

    /** The objects of every type: a list a type, the levels one after the other, each from left to right. */
    private void objects(Value doc, List<Value> all, List<List<String>> texts) throws ConvertException {
        Value types = doc.object().get("objects");
        Map<String, Value> typeOf = types == null ? Map.of() : object(types, "\"objects\"");
        Map<String, List<String>> entries = new LinkedHashMap<>();
        typeOf.keySet().forEach(t -> entries.put(t, new ArrayList<>()));
        for (int i = 0; i < all.size(); i++) {
            Value list = all.get(i).object().get("objects");
            List<Value> objects = new ArrayList<>(list == null ? List.of() : array(list, "\"objects\""));
            int right = texts.get(i).getFirst().length() * cell, bottom = texts.get(i).size() * cell;
            Map<Value, Integer> xs = new java.util.IdentityHashMap<>();
            for (Value o : objects) {
                String t = text(member(o, "type"), "\"type\"");
                if (!typeOf.containsKey(t)) {
                    throw error(o, "no type of object \"" + t + "\"");
                }
                xs.put(o, number(member(o, "x"), "\"x\"", 0, right - 1));
            }
            objects.sort(Comparator.comparingInt(xs::get));
            for (Map.Entry<String, Value> t : typeOf.entrySet()) {
                int n = 0;
                for (Value o : objects) {
                    if (text(o.object().get("type"), "\"type\"").equals(t.getKey())) {
                        n++;
                        entries.get(t.getKey()).add(i + ", " + xs.get(o) + object(o, t.getValue(), bottom));
                    }
                }
                Value count = object(t.getValue(), "the type " + t.getKey()).get("count");
                if (count != null) {
                    int[] r = range(count, "\"count\"");
                    if (n < r[0] || n > r[1]) {
                        throw error(all.get(i), "the level needs " + (r[0] == r[1] ? "" + r[0] : r[0] + " to " + r[1]) + " of " + t.getKey() + ", it has " + n);
                    }
                }
            }
        }
        for (Map.Entry<String, Value> t : typeOf.entrySet()) {
            Value fields = t.getValue().object().get("fields");
            String names = fields == null ? "" : fields.object().keySet().stream().map(f -> ", " + f).reduce("", String::concat);
            list(t.getValue(), id(t.getValue(), t.getKey()), "Every " + t.getKey() + ", level by level from left to right, in pixels: X(level, x"
                    + (isLine(t.getValue()) ? "" : ", y") + names + ")", entries.get(t.getKey()));
        }
    }

    private boolean isLine(Value type) throws ConvertException {
        Value line = type.object().get("line");
        return line != null && flag(line, "\"line\"");
    }

    private String object(Value o, Value type, int bottom) throws ConvertException {
        StringBuilder s = new StringBuilder();
        if (!isLine(type)) {
            s.append(", ").append(number(member(o, "y"), "\"y\"", 0, bottom - 1));
        }
        Value fields = type.object().get("fields");
        if (fields == null) {
            return s.toString();
        }
        for (Map.Entry<String, Value> f : object(fields, "\"fields\"").entrySet()) {
            Value v = member(o, f.getKey());
            if (f.getValue().isArray()) {
                int[] r = range(f.getValue(), f.getKey());
                s.append(", ").append(number(v, f.getKey(), r[0], r[1]));
                continue;
            }
            Set<String> ids = new LinkedHashSet<>();
            for (String c : object(f.getValue(), f.getKey()).keySet()) {
                id(f.getValue(), c, ids);
            }
            String c = text(v, f.getKey());
            if (!f.getValue().object().containsKey(c)) {
                throw error(v, f.getKey() + " cannot be \"" + c + "\"");
            }
            s.append(", ").append(id(v, c));
        }
        return s.toString();
    }

    /** The pictures of the layer behind: their list, and their blocks with bit 7 for mirrored. */
    private void behind(Value doc) throws ConvertException {
        Value behind = doc.object().get("behind");
        if (behind == null) {
            return;
        }
        Value pictures = member(behind, "pictures");
        List<int[][]> grids = new ArrayList<>();
        List<String> entries = new ArrayList<>();
        int from = -1;
        for (Value p : array(pictures, "\"pictures\"")) {
            String sheet = sheet(p);
            Value f = member(p, "from");
            from = from < 0 ? number(f, "\"from\" of the first picture", 0, 0) : number(f, "\"from\"", from + 1, 65535);
            entries.add(from + ", " + id(p, sheet) + ", " + id(p, palette(p, sheet)));
            List<int[]> rows = new ArrayList<>();
            for (Value r : array(member(p, "rows"), "\"rows\"")) {
                String[] b = text(r, "a row").split(" ");
                int[] row = new int[b.length];
                for (int x = 0; x < b.length; x++) {
                    if (!b[x].matches("[0-9]{1,5}m?")) {
                        throw error(r, "\"" + b[x] + "\" is no block");
                    }
                    int n = Integer.parseInt(b[x].replace("m", ""));
                    if (n >= blocksOf.get(sheet) || n > 127) {
                        throw error(r, n > 127 ? "block " + n + ": the layer behind can use the first 128 of a sheet"
                                : "the sheet " + sheet + " has no block " + n);
                    }
                    row[x] = b[x].endsWith("m") ? n | 0x80 : n;
                }
                rows.add(row);
            }
            int[][] g = rows.toArray(int[][]::new);
            int[][] first = grids.isEmpty() ? g : grids.getFirst();
            if (g.length == 0 || g.length != first.length || Arrays.stream(g).anyMatch(r -> r.length != first[0].length)) {
                throw error(p, "the pictures behind have to be equally large, all their rows equally long");
            }
            grids.add(g);
        }
        if (grids.isEmpty()) {
            throw error(pictures, "\"pictures\" needs at least one picture");
        }
        list(behind, "BEHIND", "The pictures behind, each from a cell of the level on: X(from, SHEET, PALETTE)", entries);
        define(behind, "BEHIND_WIDTH", grids.getFirst()[0].length);
        define(behind, "BEHIND_HEIGHT", grids.getFirst().length);
        grids(behind, "BEHIND", "Their blocks, bit 7 set for one mirrored left to right: uint8_t [" + prefix + "_BEHIND_COUNT][" + prefix
                + "_BEHIND_HEIGHT][" + prefix + "_BEHIND_WIDTH]", grids);
    }

    /** The colours of every palette in use, level by level: a level can put another in the place of one. */
    private void palettes(Value doc, List<Value> all) throws ConvertException {
        boolean own = !palettes.isEmpty();
        List<Map<String, String>> instead = new ArrayList<>();
        for (Value l : all) {
            Map<String, String> other = new HashMap<>();
            Value v = l.object().get("palettes");
            if (v != null) {
                for (Map.Entry<String, Value> e : object(v, "\"palettes\" of a level").entrySet()) {
                    other.put(paletteName(v, e.getKey()), paletteName(e.getValue(), text(e.getValue(), "a palette")));
                }
            }
            own |= !other.isEmpty();
            instead.add(other);
        }
        for (Map<String, String> other : instead) {
            for (String slot : slots) {
                String name = other.getOrDefault(slot, slot);
                if (!colours.containsKey(name)) {
                    if (own) {
                        throw error(doc, "the picture of sheet " + name + " has no palette of 16 colours: only an indexed PNG has");
                    }
                    return;                                        // a picture of 256 colours or without a palette: superdevkit png has them
                }
            }
        }
        if (slots.isEmpty()) {
            return;
        }
        List<String> entries = new ArrayList<>();
        for (String slot : slots) {
            entries.add(id(doc, slot));
        }
        list(doc, "PALETTE", "The palettes the cells and the pictures behind use: X(PALETTE)", entries);
        out.append("\n/* Their colours in every level: uint16_t [").append(prefix).append("_LEVEL_COUNT][").append(prefix)
                .append("_PALETTE_COUNT][16] */\n#define ").append(macro(doc, "PALETTES")).append(" {");
        for (Map<String, String> other : instead) {
            out.append(" \\\n    {");
            for (String slot : slots) {
                out.append(" \\\n        { ").append(Arrays.stream(colours.get(other.getOrDefault(slot, slot)))
                        .mapToObj(c -> String.format("0x%04X", c)).collect(Collectors.joining(","))).append(" },");
            }
            out.append(" \\\n    },");
        }
        out.append(" \\\n}\n");
    }
}
