/* Java-side AST dump for the rust-spike measurement.
 *
 * Runs dampf's frontend (preprocessor + parser + AstBuilder) on one .c file and prints the
 * typed AST in the same format dampf-rs/src/dump.rs produces, so a byte-level diff shows
 * where the Rust port of the frontend diverges from Java dampf.
 *
 * Spike-only. Not part of the dampf product. Compiled against compiler/build/classes/java/main
 * and the antlr4-runtime jar; see rust-spike/java-side/run.sh.
 */

import dampf.ast.Expr;
import dampf.ast.Function;
import dampf.ast.Init;
import dampf.ast.Program;
import dampf.ast.Stmt;
import dampf.ast.Type;
import dampf.ast.Variable;
import dampf.frontend.AstBuilder;
import dampf.frontend.Parser;
import dampf.frontend.Preprocessor;
import dampf.frontend.SystemHeaders;

import java.nio.file.Path;
import java.util.List;
import java.util.Map;

public final class AstDump {
    public static void main(String[] args) throws Exception {
        if (args.length != 1) {
            System.err.println("usage: AstDump <file.c>");
            System.exit(2);
        }
        Path source = Path.of(args[0]);
        // Walk up from the source file to find a `lib/include` directory, so tests that
        // include headers from the superdevkit kit (`sdevkit/optional/…`, `sdevkit/easy/…`)
        // resolve the same way the Rust side already does in `lex::resolve_header`.
        List<Path> includeDirs = new java.util.ArrayList<>();
        for (Path d = source.toAbsolutePath().getParent(); d != null; d = d.getParent()) {
            Path probe = d.resolve("lib/include");
            if (java.nio.file.Files.isDirectory(probe)) { includeDirs.add(probe); break; }
        }
        Preprocessor pp = new Preprocessor(SystemHeaders.directory(), includeDirs, List.of());
        Parser.Result parsed = Parser.parse(pp.run(source), source.toString());
        AstBuilder b = new AstBuilder(SystemHeaders.directory());
        b.addFile(parsed);
        Program program = b.finish();
        StringBuilder out = new StringBuilder();
        dump(program, out);
        System.out.print(out);
    }

    // ---------- dump ----------

    static void dump(Program program, StringBuilder s) {
        s.append("Program\n");
        s.append("  Globals:\n");
        Map<Variable, Init> inits = program.initialValues();
        for (Variable v : program.globals()) {
            s.append("    ").append(v.name()).append(": ").append(typeName(v.type()));
            Init init = inits.get(v);
            if (init != null && !init.items().isEmpty() && init.items().size() == 1) {
                Init.Item item = init.items().getFirst();
                if (item != null) {
                    s.append(" = ").append(item.value());
                }
            }
            s.append('\n');
        }
        s.append("  Functions:\n");
        for (Function f : program.functions()) {
            s.append("    ").append(f.name()).append("() -> ").append(typeName(f.returnType())).append('\n');
            if (f.body() != null) {
                dumpStmt(f.body(), 3, s);
            }
        }
    }

    static void indent(int level, StringBuilder s) {
        for (int i = 0; i < level; i++) s.append("  ");
    }

    static String typeName(Type t) {
        return switch (t) {
            case Type.Int i -> i.toString();   // "uint8_t", "int16_t" etc.
            case Type.Void v -> "void";
            default -> t.toString();
        };
    }

    static void dumpStmt(Stmt stmt, int lvl, StringBuilder s) {
        switch (stmt) {
            case Stmt.Block b -> {
                indent(lvl, s); s.append("Block\n");
                for (Stmt st : b.statements()) dumpStmt(st, lvl + 1, s);
            }
            case Stmt.ExprStmt e -> {
                indent(lvl, s); s.append("Expr\n");
                dumpExpr(e.expr(), lvl + 1, s);
            }
            case Stmt.Return r -> {
                indent(lvl, s); s.append("Return\n");
                if (r.value() != null) dumpExpr(r.value(), lvl + 1, s);
            }
            case Stmt.If i -> {
                indent(lvl, s); s.append("If\n");
                dumpExpr(i.cond(), lvl + 1, s);
                dumpStmt(i.then(), lvl + 1, s);
                if (i.otherwise() != null) dumpStmt(i.otherwise(), lvl + 1, s);
            }
            case Stmt.While w -> {
                indent(lvl, s); s.append("While\n");
                dumpExpr(w.cond(), lvl + 1, s);
                dumpStmt(w.body(), lvl + 1, s);
            }
            case Stmt.DoWhile dw -> {
                indent(lvl, s); s.append("DoWhile\n");
                dumpStmt(dw.body(), lvl + 1, s);
                dumpExpr(dw.cond(), lvl + 1, s);
            }
            case Stmt.For f -> {
                indent(lvl, s); s.append("For\n");
                if (f.init() != null) dumpStmt(f.init(), lvl + 1, s);
                if (f.cond() != null) dumpExpr(f.cond(), lvl + 1, s);
                for (Expr st : f.step()) dumpExpr(st, lvl + 1, s);
                dumpStmt(f.body(), lvl + 1, s);
            }
            case Stmt.Break b -> { indent(lvl, s); s.append("Break\n"); }
            case Stmt.Continue c -> { indent(lvl, s); s.append("Continue\n"); }
            default -> { indent(lvl, s); s.append("UNSUPPORTED Stmt: ").append(stmt.getClass().getSimpleName()).append('\n'); }
        }
    }

    static void dumpExpr(Expr expr, int lvl, StringBuilder s) {
        indent(lvl, s);
        switch (expr) {
            case Expr.Const c -> s.append("Const ").append(c.value()).append(" : ").append(typeName(c.type())).append('\n');
            case Expr.Var v  -> s.append("Var ").append(v.variable().name()).append(" : ").append(typeName(v.variable().type())).append('\n');
            case Expr.Binary b -> {
                s.append("Binary ").append(b.op().symbol).append(" : ").append(typeName(b.type())).append('\n');
                dumpExpr(b.left(), lvl + 1, s);
                dumpExpr(b.right(), lvl + 1, s);
            }
            case Expr.Unary u -> {
                s.append("Unary ").append(u.op().symbol).append(" : ").append(typeName(u.type())).append('\n');
                dumpExpr(u.operand(), lvl + 1, s);
            }
            case Expr.LogicalNot n -> {
                s.append("LogicalNot : int32_t\n");
                dumpExpr(n.operand(), lvl + 1, s);
            }
            case Expr.Logical l -> {
                s.append("Logical ").append(l.and() ? "&&" : "||").append(" : int32_t\n");
                dumpExpr(l.left(), lvl + 1, s);
                dumpExpr(l.right(), lvl + 1, s);
            }
            case Expr.Conditional c -> {
                s.append("Conditional : ").append(typeName(c.type())).append('\n');
                dumpExpr(c.cond(), lvl + 1, s);
                dumpExpr(c.then(), lvl + 1, s);
                dumpExpr(c.otherwise(), lvl + 1, s);
            }
            case Expr.Convert cv -> {
                s.append("Convert").append(cv.explicit() ? " (cast)" : "").append(" to ").append(typeName(cv.type())).append('\n');
                dumpExpr(cv.operand(), lvl + 1, s);
            }
            case Expr.Assign a -> {
                s.append("Assign\n");
                dumpExpr(a.target(), lvl + 1, s);
                dumpExpr(a.value(), lvl + 1, s);
            }
            case Expr.PostIncDec p -> {
                s.append("Post").append(p.increment() ? "Inc" : "Dec").append('\n');
                dumpExpr(p.target(), lvl + 1, s);
            }
            default -> s.append("UNSUPPORTED Expr: ").append(expr.getClass().getSimpleName()).append('\n');
        }
    }
}
