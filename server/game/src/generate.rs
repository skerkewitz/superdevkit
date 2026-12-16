//! The C of a checked [`Model`]: `assets.h` and `assets.c`.

use crate::behaviour::Compiled;
use crate::scene::SceneC;
use crate::{HEAD, Kind, Model, Output, Pool, SPARE, Set, SpawnType, Type, upper_id};

/// Lines of C.
#[derive(Default)]
struct C(String);

impl C {
    fn line(&mut self, s: impl AsRef<str>) {
        self.0.push_str(s.as_ref());
        self.0.push('\n');
    }
}

fn upper(s: &str) -> String {
    s.to_ascii_uppercase()
}

/// The pool's type: its name with a capital.
pub(crate) fn type_name(pool: &Pool) -> String {
    let mut c = pool.name.chars();
    c.next().map(|f| f.to_ascii_uppercase().to_string() + c.as_str()).unwrap_or_default()
}

/// The constant of a choice of a field: CORNER_TOP_LEFT.
fn choice(field: &str, name: &str) -> String {
    format!("{}_{}", upper(field), upper_id(name))
}

/// The fields of a pool's struct, in the order of their sizes (no padding on the PC either): the
/// head's 16-bit fields, the own fields of 32 and 16 bits, the head's bytes, the own bytes.
fn struct_fields(pool: &Pool, kinds: &[Kind]) -> Vec<(String, String, String)> {
    let users: Vec<String> = pool.kinds.iter().map(|&k| kinds[k].name.clone()).collect();
    let own = |bytes: usize| {
        pool.fields
            .iter()
            .filter(move |f| f.ty.bytes() == bytes)
            .map(|f| {
                let who: Vec<&str> =
                    pool.kinds.iter().filter(|&&k| kinds[k].fields.iter().any(|x| x.name == f.name)).map(|&k| kinds[k].name.as_str()).collect();
                let what = match &f.ty {
                    _ if f.name == "state" => {
                        let of: Vec<String> =
                            pool.kinds.iter().filter(|&&k| !kinds[k].behaviour.states.is_empty()).map(|&k| format!("{}_*", upper(&kinds[k].name))).collect();
                        format!("the state: {}", of.join(", "))
                    }
                    Type::Range(lo, hi) => format!("{lo} to {hi}"),
                    Type::Choice(_) => format!("{}_*", upper(&f.name)),
                };
                let who = if who.len() == users.len() { String::new() } else { format!(" ({})", who.join(", ")) };
                (f.ty.c().to_string(), f.name.clone(), format!("{what}{who}"))
            })
            .collect::<Vec<_>>()
    };
    let head_comment = |name: &str| match name {
        "x" => "pixels, the sprite's top left corner".to_string(),
        "y" => "pixels".to_string(),
        "kind" => "KIND_*; KIND_NONE: the slot is free".to_string(),
        "anim" => "ANIM_*, the animation shown".to_string(),
        "frame" => "its frame, from 0".to_string(),
        "palette" => "the sprite palette, 0 to 7".to_string(),
        _ => "0: hidden, as a free slot is".to_string(),
    };
    let mut out: Vec<(String, String, String)> = Vec::new();
    for (name, ty, _) in HEAD.iter().filter(|(_, t, _)| *t == "int16_t") {
        out.push((ty.to_string(), name.to_string(), head_comment(name)));
    }
    out.extend(own(4));
    out.extend(own(2));
    for (name, ty, _) in HEAD.iter().filter(|(_, t, _)| *t == "uint8_t") {
        out.push((ty.to_string(), name.to_string(), head_comment(name)));
    }
    out.extend(own(1));
    // the PC rounds a struct up to its widest field, dampf does not pad: so that sizeof is the same on both
    let bytes: usize = out.iter().map(|(t, _, _)| c_bytes(t)).sum();
    let widest = out.iter().map(|(t, _, _)| c_bytes(t)).max().unwrap_or(1);
    let spare = (widest - bytes % widest) % widest;
    if spare == 1 {
        out.push(("uint8_t".to_string(), SPARE.to_string(), "unused: the PC's size of the struct".to_string()));
    } else if spare > 1 {
        out.push(("uint8_t".to_string(), format!("{SPARE}[{spare}]"), "unused: the PC's size of the struct".to_string()));
    }
    out
}

/// The bytes of a C type of [`Type::c`] or of the head.
fn c_bytes(t: &str) -> usize {
    match t {
        "uint8_t" | "int8_t" => 1,
        "uint16_t" | "int16_t" => 2,
        _ => 4,
    }
}

/// What a spawn row holds beside level, kind, x and y: anything any of the pool's spawns from this level
/// file give, in the struct's order.
fn spawn_columns(pool: &Pool, kinds: &[Kind], map: &str) -> Vec<(String, String)> {
    let mut given: Vec<String> = Vec::new();
    for &k in &pool.kinds {
        for s in kinds[k].spawns.iter().filter(|s| s.map == map) {
            for t in &s.types {
                given.extend(t.map_fields.iter().cloned());
                given.extend(t.sets.iter().map(|(n, _)| n.clone()));
            }
        }
    }
    struct_fields(pool, kinds)
        .into_iter()
        .filter(|(_, n, _)| n != "x" && n != "y" && n != "kind" && n != SPARE && given.contains(n))
        .map(|(ty, n, _)| (ty, n))
        .collect()
}

/// The value a spawn type gives a column, as C.
fn spawn_value(kind: &Kind, t: &SpawnType, column: &str) -> String {
    if t.map_fields.iter().any(|f| f == column) {
        return match kind.fields.iter().find(|f| f.name == column).map(|f| &f.ty) {
            Some(Type::Choice(_)) => format!("{}_##p_{column}", upper(column)),
            _ => format!("p_{column}"),
        };
    }
    match t.sets.iter().find(|(n, _)| n == column).map(|(_, v)| v) {
        Some(Set::Number(n)) => n.to_string(),
        Some(Set::Name(name)) if column == "anim" => format!("ANIM_{}", upper(name)),
        Some(Set::Name(name)) => choice(column, name),
        None if column == "shown" => "1".to_string(),
        None => "0".to_string(),
    }
}

pub(crate) fn generate(model: &Model, behaviour: &Compiled, scenes: &SceneC) -> Output {
    let mut h = C::default();
    let mut c = C::default();
    let from = format!(
        "the asset files of {} ({}{})",
        model.folders.join(", "),
        model.game_file.rsplit('/').next().unwrap_or(&model.game_file),
        if model.kinds.is_empty() && model.anims.is_empty() { "" } else { " and the others" }
    );
    h.line(format!("/* Generated by superdevkit-game from {from}. Do not edit. */"));
    h.line("#ifndef ASSETS_H");
    h.line("#define ASSETS_H");
    h.line("#include <stdint.h>");
    c.line(format!("/* Generated by superdevkit-game from {from}. Do not edit. */"));
    c.line("#include <string.h>");
    c.line("#include \"sdevkit/snes.h\"");
    c.line("#include \"assets.h\"");
    for m in &model.maps {
        c.line(format!("#include \"{m}.h\""));
    }
    let mut includes: Vec<&String> = Vec::new();
    for i in scenes.includes.iter().chain(&behaviour.includes) {
        if !includes.contains(&i) {
            includes.push(i);
        }
    }
    for i in &includes {
        c.line(format!("#include \"{i}\""));
    }
    for i in model.headers.iter().filter(|h| !includes.contains(h)) {
        c.line(format!("#include \"{i}\""));
    }

    // the animations
    if !model.anims.is_empty() {
        h.line("");
        h.line("/* --- the animations: an actor's anim ---------------------------------------------------------- */");
        h.line("enum {");
        let mut file = "";
        for a in &model.anims {
            if a.file != file {
                file = &a.file;
                h.line(format!("    /* {file} */"));
            }
            let frames = if a.tiles.len() == 1 { "1 frame".to_string() } else { format!("{} frames", a.tiles.len()) };
            h.line(format!("    ANIM_{},{}/* {frames} */", upper(&a.name), pad(&format!("    ANIM_{},", upper(&a.name)), 40)));
        }
        h.line("    ANIM_COUNT");
        h.line("};");
    }

    // the kinds and the choices of their fields
    if !model.kinds.is_empty() {
        h.line("");
        h.line("/* --- the kinds of actor: an actor's kind ------------------------------------------------------- */");
        let list: Vec<String> = std::iter::once("KIND_NONE".to_string()).chain(model.kinds.iter().map(|k| format!("KIND_{}", upper(&k.name)))).collect();
        h.line(format!("enum {{ {} }};", list.join(", ")));
        let mut done: Vec<String> = Vec::new();
        for k in &model.kinds {
            for f in &k.fields {
                if let Type::Choice(names) = &f.ty
                    && !done.contains(&f.name)
                {
                    done.push(f.name.clone());
                    let list: Vec<String> = names.iter().map(|n| choice(&f.name, n)).collect();
                    h.line(format!("enum {{ {} }};{}/* {} */", list.join(", "), " ", f.name));
                }
            }
        }
    }

    // the pools
    for pool in &model.pools {
        let t = type_name(pool);
        let names: Vec<&str> = pool.kinds.iter().map(|&k| model.kinds[k].name.as_str()).collect();
        h.line("");
        h.line(format!("/* --- the pool {}: {} ---------------------------------------------------------------- */", pool.name, names.join(", ")));
        h.line("typedef struct {");
        for (ty, name, comment) in struct_fields(pool, &model.kinds) {
            let decl = format!("    {ty} {name};");
            h.line(format!("{decl}{}/* {comment} */", pad(&decl, 28)));
        }
        h.line(format!("}} {t};"));
        h.line(format!("constexpr uint8_t {}_POOL_SIZE = {};", upper(&pool.name), pool.size));
        h.line(format!("extern {t} {}_pool[{}_POOL_SIZE];", pool.name, upper(&pool.name)));
    }
    if !model.pools.is_empty() {
        c.line("");
        for pool in &model.pools {
            c.line(format!("{} {}_pool[{}_POOL_SIZE];", type_name(pool), pool.name, upper(&pool.name)));
        }
    }
    if includes.iter().any(|i| i.starts_with("sdevkit/game/")) {
        c.line("uint16_t sdevkit_random_state = 0xACE1;   /* sdevkit/game/random.h */");
    }

    // the behaviours: states, events, walking
    if !behaviour.header.is_empty() {
        h.line("");
        h.line("/* --- the behaviours: states, events, walking ------------------------------------------------------ */");
        for l in &behaviour.header {
            h.line(l);
        }
    }
    for l in &scenes.header {
        h.line(l);
    }
    for l in &scenes.top {
        c.line(l);
    }
    for l in &behaviour.source {
        c.line(l);
    }

    // spawning
    for map in &model.maps {
        h.line("");
        h.line(format!(
            "/* The actors that level `number` (from 0) of the level file {map} spawns: their pools start anew, every slot free and every field 0, then each object of the level fills the next slot. */"
        ));
        h.line(format!("void {map}_spawn(uint8_t number);"));
        spawn_function(&mut c, model, map, &behaviour.spawned);
    }

    // the variables
    if !model.variables.is_empty() {
        h.line("");
        h.line("/* --- the variables ------------------------------------------------------------------------------ */");
        c.line("");
        for v in &model.variables {
            let Type::Range(lo, hi) = v.ty else { continue };
            let decl = format!("extern {} {};", v.c(), v.name);
            h.line(format!(
                "{decl}{}/* {lo} to {hi}{}{} */",
                pad(&decl, 28),
                if v.start != 0 { format!(", from {}", v.start) } else { String::new() },
                if v.saved { ", saved" } else { "" }
            ));
            if v.start != 0 {
                c.line(format!("{} {} = {};", v.c(), v.name, c_number(v.start)));
            } else {
                c.line(format!("{} {};", v.c(), v.name));
            }
        }
    }

    // the save RAM
    let mut save_bytes = 0;
    if let Some(mark) = &model.save_mark {
        let saved: Vec<_> = model.variables.iter().filter(|v| v.saved).collect();
        save_bytes = mark.len() + saved.iter().map(|v| v.bytes()).sum::<usize>() + 1;
        let layout: Vec<String> = std::iter::once(format!("\"{}\"", String::from_utf8_lossy(mark)))
            .chain(saved.iter().map(|v| format!("{} ({} {})", v.name, v.bytes(), if v.bytes() == 1 { "byte" } else { "bytes" })))
            .chain(std::iter::once("a check byte, the sum of the bytes before it".to_string()))
            .collect();
        h.line("");
        h.line(format!("/* --- the save RAM: {} --- */", layout.join(", ")));
        h.line(format!("constexpr uint16_t ASSETS_SAVE_BYTES = {save_bytes};"));
        h.line("/* The saved variables from save RAM; false, and nothing changed, when it holds no save of this game. */");
        h.line("bool assets_load();");
        h.line("/* The saved variables into save RAM. */");
        h.line("void assets_save();");
        save_functions(&mut c, mark, &saved);
    }

    // the sprites
    let sprites: usize = model.pools.iter().map(|p| p.size).sum();
    if sprites > 0 {
        h.line("");
        h.line("/* --- the sprites: one slot of the sprite table for each slot of the pools, in the pools' order --- */");
        h.line("/* Every slot's sprite from its actor: one that is shown at (x + dx, y + dy) on the screen, with the frame of its animation and its palette; any other hidden. */");
        h.line("void assets_sprites(int16_t dx, int16_t dy);");
        if model.anims.iter().any(|a| a.time.is_some()) {
            h.line("/* The ticks the animations with a time play by: the game counts it, and holds it at 0 for their first frame. */");
            h.line("extern uint16_t assets_clock;");
        }
        h.line(format!("/* In the vblank handler: the {sprites} slots into OAM. */"));
        h.line("void assets_sprites_copy();");
        sprite_functions(&mut c, model, sprites, behaviour);
    }
    for l in &scenes.bottom {
        c.line(l);
    }

    h.line("");
    h.line("#endif");

    let kinds = model.kinds.len();
    let summary = format!(
        "{} {} in {} {} ({kinds} {}), {} {}, {} {}{}",
        sprites,
        if sprites == 1 { "actor" } else { "actors" },
        model.pools.len(),
        if model.pools.len() == 1 { "pool" } else { "pools" },
        if kinds == 1 { "kind" } else { "kinds" },
        model.anims.len(),
        if model.anims.len() == 1 { "animation" } else { "animations" },
        model.variables.len(),
        if model.variables.len() == 1 { "variable" } else { "variables" },
        if save_bytes > 0 { format!(", {save_bytes} bytes of save RAM") } else { String::new() }
    );
    // a table of the walls by state that no code reads (the kind's rows read them in one state each) goes
    let (_, passes) = crate::behaviour::passes(model);
    let mut source = c.0;
    for table in passes.iter().filter_map(|p| p.table.as_ref()) {
        if source.matches(&format!("{table}[")).count() == 1 {
            let def = format!("static const uint8_t {table}[");
            let lines: Vec<&str> = source.lines().collect();
            if let Some(i) = lines.iter().position(|l| l.starts_with(&def)) {
                // the line, its comment before it and the empty line before that
                let from = if i >= 2 && lines[i - 1].starts_with("/*") && lines[i - 2].is_empty() { i - 2 } else { i };
                let mut kept: Vec<&str> = lines[..from].to_vec();
                kept.extend(&lines[i + 1..]);
                source = kept.join("\n") + "\n";
            }
        }
    }
    Output { header: h.0, source, summary, sheets: Vec::new() }
}

/// Spaces after `s` up to column `to`, at least one.
fn pad(s: &str, to: usize) -> String {
    " ".repeat(to.saturating_sub(s.chars().count()).max(1))
}

/// A number as a C constant: an int has 32 bits in dampf as on the PC, and every value of a range fits one.
fn c_number(n: i64) -> String {
    n.to_string()
}

fn spawn_function(c: &mut C, model: &Model, map: &str, spawned: &[Vec<(String, String)>]) {
    c.line("");
    c.line(format!("/* --- {map}_spawn ---------------------------------------------------------------------------------- */"));
    let mut pools_here = Vec::new();
    let mut empty = Vec::new();
    for pool in &model.pools {
        let rows: Vec<(usize, &SpawnType)> = pool
            .kinds
            .iter()
            .flat_map(|&k| model.kinds[k].spawns.iter().filter(|s| s.map == map).flat_map(move |s| s.types.iter().map(move |t| (k, t))))
            .filter(|(_, t)| t.total > 0)
            .collect();
        if rows.is_empty() {
            // nothing of this level file comes into the pool: it only starts anew
            if pool.kinds.iter().any(|&k| model.kinds[k].spawns.iter().any(|s| s.map == map)) {
                empty.push(pool);
            }
            continue;
        }
        let columns = spawn_columns(pool, &model.kinds, map);
        let t = type_name(pool);
        let row_type = format!("{t}From{}", capital(map));
        let table = format!("{}_FROM_{}", upper(&pool.name), upper(map));
        c.line(format!("/* Where an actor of {} comes from: the level, its kind and place, what its type of object gives. */", pool.name));
        c.line("typedef struct {");
        c.line("    uint8_t level;");
        c.line("    uint8_t kind;");
        c.line("    int16_t x, y;");
        for (ty, n) in &columns {
            c.line(format!("    {ty} {n};"));
        }
        c.line(format!("}} {row_type};"));
        let mut lists = Vec::new();
        for (k, st) in &rows {
            let kind = &model.kinds[*k];
            let mac = format!("{table}_{}", upper(&st.object));
            let mut params = vec!["p_level".to_string(), "p_x".to_string()];
            if !st.line {
                params.push("p_y".to_string());
            }
            params.extend(st.map_fields.iter().map(|f| format!("p_{f}")));
            let mut values = vec![
                "p_level".to_string(),
                format!("KIND_{}", upper(&kind.name)),
                "p_x".to_string(),
                if st.line { "0".to_string() } else { "p_y".to_string() },
            ];
            values.extend(columns.iter().map(|(_, n)| spawn_value(kind, st, n)));
            c.line(format!("#define {mac}({}) {{ {} }},", params.join(", "), values.join(", ")));
            lists.push(format!("{}_{}_LIST({mac})", upper(map), upper(&st.object)));
        }
        let count = format!("({})", rows.iter().map(|(_, st)| format!("{}_{}_COUNT", upper(map), upper(&st.object))).collect::<Vec<_>>().join(" + "));
        c.line(format!("static const {row_type} {table}[] = {{"));
        for l in &lists {
            c.line(format!("    {l}"));
        }
        c.line("};");
        c.line(format!("#define {table}_COUNT {count}"));
        pools_here.push((pool, row_type, table, columns));
    }
    c.line("");
    let has_events =
        model.pools.iter().enumerate().any(|(pi, p)| !spawned[pi].is_empty() && p.kinds.iter().any(|&k| model.kinds[k].spawns.iter().any(|s| s.map == map)));
    c.line(format!("void {map}_spawn(uint8_t number)"));
    c.line("{");
    if !pools_here.is_empty() || has_events {
        c.line("    uint16_t i;");
    }
    if !pools_here.is_empty() {
        c.line("    uint8_t n;");
    }
    if !pools_here.is_empty() || has_events {
        c.line("");
    }
    for pool in &empty {
        c.line(format!("    memset({}_pool, 0, sizeof {}_pool);", pool.name, pool.name));
    }
    for (pool, row_type, table, columns) in &pools_here {
        let t = type_name(pool);
        if !std::ptr::eq(*pool, pools_here[0].0) || !empty.is_empty() {
            c.line("");
        }
        c.line(format!("    memset({}_pool, 0, sizeof {}_pool);", pool.name, pool.name));
        c.line("    n = 0;");
        c.line(format!("    for (i = 0; i < {table}_COUNT; i++) {{"));
        c.line(format!("        const {row_type} *s = &{table}[i];"));
        c.line(format!("        {t} *a;"));
        c.line("");
        c.line("        if (s->level != number) {");
        c.line("            continue;");
        c.line("        }");
        c.line(format!("        a = &{}_pool[n];", pool.name));
        c.line("        n++;");
        c.line("        a->kind = s->kind;");
        c.line("        a->x = s->x;");
        c.line("        a->y = s->y;");
        for (_, n) in columns {
            c.line(format!("        a->{n} = s->{n};"));
        }
        if !columns.iter().any(|(_, n)| n == "shown") {
            c.line("        a->shown = 1;");
        }
        c.line("    }");
    }
    // the events spawn, once every actor is in its slot
    for (pi, pool) in model.pools.iter().enumerate() {
        let events = &spawned[pi];
        if events.is_empty() || !pool.kinds.iter().any(|&k| model.kinds[k].spawns.iter().any(|s| s.map == map)) {
            continue;
        }
        let t = type_name(pool);
        c.line(format!("    for (i = 0; i < {}_POOL_SIZE; i++) {{", upper(&pool.name)));
        c.line(format!("        {t} *a = &{}_pool[i];", pool.name));
        c.line("");
        c.line("        switch (a->kind) {");
        for (kind, f) in events {
            c.line(format!("        case {kind}:"));
            c.line(format!("            {f}(a);"));
            c.line("            break;");
        }
        c.line("        }");
        c.line("    }");
    }
    c.line("}");
}

fn capital(s: &str) -> String {
    let mut out = String::new();
    let mut up = true;
    for ch in s.chars() {
        if ch == '_' {
            up = true;
        } else if up {
            out.push(ch.to_ascii_uppercase());
            up = false;
        } else {
            out.push(ch);
        }
    }
    out
}

fn save_functions(c: &mut C, mark: &[u8], saved: &[&crate::Variable]) {
    c.line("");
    c.line("/* --- the save RAM ------------------------------------------------------------------------------- */");
    c.line("static uint8_t save_sum(const uint8_t *s)");
    c.line("{");
    c.line("    uint8_t sum = 0;");
    c.line("    uint16_t i;");
    c.line("");
    c.line("    for (i = 0; i < ASSETS_SAVE_BYTES - 1; i++) {");
    c.line("        sum = (uint8_t)(sum + s[i]);");
    c.line("    }");
    c.line("    return sum;");
    c.line("}");
    c.line("");
    c.line("bool assets_load()");
    c.line("{");
    c.line("    const uint8_t *s = sdevkit_sram();");
    c.line("");
    let tests: Vec<String> = mark.iter().enumerate().map(|(i, b)| format!("s[{i}] != {b}")).collect();
    c.line(format!("    if ({} || s[ASSETS_SAVE_BYTES - 1] != save_sum(s)) {{", tests.join(" || ")));
    c.line("        return false;");
    c.line("    }");
    let mut at = mark.len();
    for v in saved {
        c.line(format!("    memcpy(&{}, s + {at}, {});", v.name, v.bytes()));
        at += v.bytes();
    }
    c.line("    return true;");
    c.line("}");
    c.line("");
    c.line("void assets_save()");
    c.line("{");
    c.line("    uint8_t *s = sdevkit_sram();");
    c.line("");
    for (i, b) in mark.iter().enumerate() {
        c.line(format!("    s[{i}] = {b};{}/* {} */", pad(&format!("    s[{i}] = {b};"), 24), *b as char));
    }
    let mut at = mark.len();
    for v in saved {
        c.line(format!("    memcpy(s + {at}, &{}, {});", v.name, v.bytes()));
        at += v.bytes();
    }
    c.line("    s[ASSETS_SAVE_BYTES - 1] = save_sum(s);");
    c.line("}");
}

fn sprite_functions(c: &mut C, model: &Model, sprites: usize, behaviour: &Compiled) {
    c.line("");
    c.line("/* --- the animations: the tile of every frame, and where each animation's frames start ------------ */");
    let tiles: Vec<String> = model.anims.iter().flat_map(|a| a.tiles.iter().map(|t| t.to_string())).collect();
    let total = tiles.len();
    c.line(format!("static const uint16_t ANIM_TILE[{total}] = {{"));
    for chunk in tiles.chunks(16) {
        c.line(format!("    {},", chunk.join(", ")));
    }
    c.line("};");
    let start_type = if total <= 256 { "uint8_t" } else { "uint16_t" };
    let mut starts = Vec::new();
    let mut at = 0;
    for a in &model.anims {
        starts.push(at.to_string());
        at += a.tiles.len();
    }
    c.line(format!("static const {start_type} ANIM_START[ANIM_COUNT] = {{"));
    for chunk in starts.chunks(16) {
        c.line(format!("    {},", chunk.join(", ")));
    }
    c.line("};");
    c.line("");
    c.line("/* --- the sprites --------------------------------------------------------------------------------- */");
    c.line(format!("constexpr uint16_t ASSETS_SPRITES = {sprites};"));
    c.line("constexpr uint16_t ASSETS_HIGH = ASSETS_SPRITES * 4;   /* where the high table's bits begin */");
    let mut init = Vec::new();
    for _ in 0..sprites {
        init.push("0, SDEVKIT_OAM_HIDE_Y, 0, 0".to_string());
    }
    c.line("/* the low table of the slots, 4 bytes each, then their 2 bits each of the high table; from 0 hidden */");
    c.line(format!("static uint8_t assets_oam[{} + {}] = {{", sprites * 4, sprites.div_ceil(4)));
    for line in init.chunks(4) {
        c.line(format!("    {},", line.join(", ")));
    }
    c.line("};");
    c.line("");
    c.line("/* The two bits of a slot in its byte of the high table: bit 8 of x, and the size (0: small). */");
    c.line("static const uint8_t HIGH_BITS[4] = { 0x03, 0x0C, 0x30, 0xC0 };");
    c.line("");
    c.line("/* A slot (o: its byte in the low table) shows a small sprite at (x, y) on the screen; the SNES draws a sprite one line lower than its y. */");
    c.line("static void put(uint16_t o, int16_t x, int16_t y, uint16_t tile, uint8_t palette)");
    c.line("{");
    c.line("    uint8_t *high = &assets_oam[ASSETS_HIGH + (o >> 4)];");
    c.line("    uint8_t bits = HIGH_BITS[(o >> 2) & 3];");
    c.line("");
    c.line("    assets_oam[o] = (uint8_t)x;");
    c.line("    assets_oam[o + 1] = (uint8_t)(y - 1);");
    c.line("    assets_oam[o + 2] = (uint8_t)tile;");
    c.line("    assets_oam[o + 3] = (uint8_t)(SDEVKIT_OAM_ATTR(palette, 3, 0, 0) | ((tile >> 8) & 1));");
    c.line("    *high = (uint8_t)(*high & ~bits);");
    c.line("    if (x & 0x100) {");
    c.line("        *high = (uint8_t)(*high | (bits & 0x55));");
    c.line("    }");
    c.line("}");
    c.line("");
    // the animations that play by the clock: each group of the same time and length shows one frame now
    let mut groups: Vec<(u8, usize)> = Vec::new();
    for a in &model.anims {
        if let Some(t) = a.time
            && !groups.contains(&(t, a.tiles.len()))
        {
            groups.push((t, a.tiles.len()));
        }
    }
    if !groups.is_empty() {
        c.line("");
        c.line("uint16_t assets_clock;");
        let of: Vec<String> =
            model.anims.iter().map(|a| a.time.map_or(0, |t| groups.iter().position(|g| *g == (t, a.tiles.len())).map_or(0, |i| i + 1)).to_string()).collect();
        c.line("/* Which group of time and length each animation plays in by the clock (from 1), 0 for none: its frame is the actor's. */");
        c.line("static const uint8_t ANIM_CLOCK[ANIM_COUNT] = {");
        for chunk in of.chunks(16) {
            c.line(format!("    {},", chunk.join(", ")));
        }
        c.line("};");
    }
    for l in behaviour.looks.iter().flatten() {
        c.line("");
        c.line("/* How an actor looks now: what its kind and its state say. */");
        for x in l {
            c.line(x);
        }
    }
    c.line("");
    c.line("void assets_sprites(int16_t dx, int16_t dy)");
    c.line("{");
    c.line("    uint8_t i;");
    if groups.len() == 1 {
        let (t, n) = groups[0];
        c.line(format!("    uint8_t now = (uint8_t)((assets_clock / {t}) % {n});   /* {t} ticks a frame, {n} frames */"));
    } else if !groups.is_empty() {
        c.line(format!("    uint8_t now[{}];", groups.len() + 1));
        c.line("");
        c.line("    now[0] = 0;");
        for (i, (t, n)) in groups.iter().enumerate() {
            c.line(format!("    now[{}] = (uint8_t)((assets_clock / {t}) % {n});   /* {t} ticks a frame, {n} frames */", i + 1));
        }
    }
    let mut first = 0;
    for (pi, pool) in model.pools.iter().enumerate() {
        let t = type_name(pool);
        let look = behaviour.looks.get(pi).is_some_and(|l| l.is_some());
        c.line("");
        c.line(format!("    for (i = 0; i < {}_POOL_SIZE; i++) {{", upper(&pool.name)));
        c.line(format!("        {}{t} *a = &{}_pool[i];", if look { "" } else { "const " }, pool.name));
        let o = if first == 0 { "(uint16_t)(i * 4)".to_string() } else { format!("(uint16_t)({} + i * 4)", first * 4) };
        c.line(format!("        uint16_t o = {o};"));
        c.line("");
        c.line("        if (a->shown) {");
        if look {
            c.line(format!("            look_{}(a);", pool.name));
        }
        let frame = match groups.len() {
            0 => "a->frame".to_string(),
            1 => "(ANIM_CLOCK[a->anim] ? now : a->frame)".to_string(),
            _ => "(ANIM_CLOCK[a->anim] ? now[ANIM_CLOCK[a->anim]] : a->frame)".to_string(),
        };
        c.line(format!("            put(o, (int16_t)(a->x + dx), (int16_t)(a->y + dy), ANIM_TILE[ANIM_START[a->anim] + {frame}], a->palette);"));
        c.line("        } else {");
        c.line("            assets_oam[o + 1] = SDEVKIT_OAM_HIDE_Y;");
        c.line("        }");
        c.line("    }");
        first += pool.size;
    }
    c.line("}");
    c.line("");
    c.line("void assets_sprites_copy()");
    c.line("{");
    c.line("    sdevkit_oam_copy(0, assets_oam, ASSETS_SPRITES * 4);");
    c.line("    sdevkit_oam_copy(512, assets_oam + ASSETS_HIGH, (ASSETS_SPRITES + 3) / 4);");
    c.line("    sdevkit_dbg_hash(assets_oam, ASSETS_SPRITES * 4);   /* the checks: the sprites */");
    c.line("}");
}
