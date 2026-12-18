//! The asset compiler on small projects: what it makes of them, and what it refuses and how it says so.
//! That the C compiles and plays as the hand-written CatchMe is StudioExamplesTest's (the build's Java tests).

use std::path::{Path, PathBuf};

use superdevkit_game::{Input, LevelFile, Output, build, check, files, menus};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A project in a folder of its own: a level file with a hero, bats and a gate, a sheet of sprites, and
/// the asset files of a small game; each test changes one of them.
struct Project {
    dir: tempfile::TempDir,
}

const LEVELS: &str = r#"{
  "map_lab": 1,
  "cell": 16,
  "kinds": [{ "char": " ", "name": "empty" }],
  "objects": {
    "hero": { "snap": 16, "count": [1, 1] },
    "bat": { "snap": 16, "fields": { "speed": [1, 4], "side": { "left": {}, "right": {} } } },
    "gate": { "line": true }
  },
  "levels": [
    { "name": "one", "rows": [" "], "objects": [
      { "type": "hero", "x": 16, "y": 32 },
      { "type": "bat", "x": 48, "y": 16, "speed": 2, "side": "left" },
      { "type": "bat", "x": 64, "y": 16, "speed": 3, "side": "right" },
      { "type": "gate", "x": 80 }
    ] },
    { "name": "two", "rows": [" "], "objects": [{ "type": "hero", "x": 0, "y": 0 }] }
  ]
}
"#;

impl Project {
    fn new() -> Project {
        let p = Project { dir: tempfile::tempdir().unwrap() };
        std::fs::create_dir_all(p.dir.path().join("assets")).unwrap();
        std::fs::copy(repo().join("examples/studio/catchme/assets/sprites.png"), p.dir.path().join("assets/sprites.png")).unwrap();
        p.write("assets/stage.map.json", LEVELS);
        p.write(
            "assets/game.game.json",
            r#"{
  "game": 1,
  "pools": { "actor": { "size": 4, "kinds": ["hero", "bat"] } },
  "variables": { "score": [0, 999999], "best": { "range": [0, 999999], "start": 100, "saved": true } },
  "save": "GM"
}"#,
        );
        p.write(
            "assets/sprites.anim.json",
            r#"{
  "anim": 1,
  "sheet": "assets/sprites.png",
  "size": 16,
  "animations": { "hero_walk": { "frames": [0, 1, 9] }, "bat": { "frames": [2] } }
}"#,
        );
        p.write(
            "assets/hero.actor.json",
            r#"{
  "actor": 1,
  "fields": { "dir": ["left", "right"], "power": [0, 100000] },
  "spawn": { "stage": { "hero": { "anim": "hero_walk", "dir": "right" } } }
}"#,
        );
        p.write(
            "assets/bat.actor.json",
            r#"{
  "actor": 1,
  "fields": { "speed": [0, 7], "side": ["left", "right"], "dir": ["left", "right"] },
  "spawn": { "stage": { "bat": { "anim": "bat", "palette": 2 } } }
}"#,
        );
        p
    }

    fn write(&self, file: &str, text: &str) {
        std::fs::write(self.dir.path().join(file), text).unwrap();
    }

    fn remove(&self, file: &str) {
        std::fs::remove_file(self.dir.path().join(file)).unwrap();
    }

    fn build(&self) -> Result<Output, String> {
        let maps = [LevelFile { file: "assets/stage.map.json".into(), name: "stage".into() }];
        let library = repo().join("lib/include");
        build(&Input {
            root: self.dir.path(),
            folders: &["assets".to_string()],
            maps: &maps,
            library: Some(&library),
            includes: &["src".to_string()],
            graphics: &[],
            songs: &[],
            texts: &[],
        })
        .map_err(|f| f.0)
    }

    fn fails(&self) -> String {
        match self.build() {
            Ok(_) => panic!("built, and should have failed"),
            Err(e) => e,
        }
    }
}

#[test]
fn the_small_game() {
    let o = Project::new().build().unwrap();
    assert_eq!(o.summary, "4 actors in 1 pool (2 kinds), 2 animations, 2 variables, 7 bytes of save RAM");
    let h = &o.header;
    // the kinds in the order of the pool, the shared field's choices once
    assert!(h.contains("enum { KIND_NONE, KIND_HERO, KIND_BAT };"), "{h}");
    assert_eq!(h.matches("enum { DIR_LEFT, DIR_RIGHT };").count(), 1, "{h}");
    assert!(h.contains("enum { SIDE_LEFT, SIDE_RIGHT };"), "{h}");
    // by size: the head's 16 bits, power's 32 and the bytes; 4 + 4 + 5 + 3 = 16, a multiple of 4, no spare
    let fields: Vec<&str> = h
        .lines()
        .skip_while(|l| !l.starts_with("typedef struct"))
        .skip(1)
        .take_while(|l| !l.starts_with('}'))
        .map(|l| l.split('/').next().unwrap().trim())
        .collect();
    assert_eq!(
        fields,
        [
            "int16_t x;",
            "int16_t y;",
            "uint32_t power;",
            "uint8_t kind;",
            "uint8_t anim;",
            "uint8_t frame;",
            "uint8_t palette;",
            "uint8_t shown;",
            "uint8_t dir;",
            "uint8_t speed;",
            "uint8_t side;"
        ]
    );
    assert!(h.contains("void stage_spawn(uint8_t number);"));
    assert!(h.contains("constexpr uint16_t ASSETS_SAVE_BYTES = 7;"));
    let c = &o.source;
    // a row of the table for each object; the fields of the level file pasted, the rest from the actor file
    assert!(c.contains("#define ACTOR_FROM_STAGE_HERO(p_level, p_x, p_y) { p_level, KIND_HERO, p_x, p_y, ANIM_HERO_WALK, 0, DIR_RIGHT, 0, 0 },"), "{c}");
    assert!(
        c.contains("#define ACTOR_FROM_STAGE_BAT(p_level, p_x, p_y, p_speed, p_side) { p_level, KIND_BAT, p_x, p_y, ANIM_BAT, 2, 0, p_speed, SIDE_##p_side },"),
        "{c}"
    );
    // frames: cells of 16 x 16 pixels in a sheet 128 wide, the first 8 x 8 tile of each
    assert!(c.contains("static const uint16_t ANIM_TILE[4] = {\n    0, 2, 34, 4,\n};"), "{c}");
    assert!(c.contains("uint32_t best = 100;"));
    assert!(c.contains("    if (s[0] != 71 || s[1] != 77 || s[ASSETS_SAVE_BYTES - 1] != save_sum(s)) {"));
}

#[test]
fn a_struct_has_the_size_of_the_pc() {
    let p = Project::new();
    p.write("assets/hero.actor.json", r#"{ "actor": 1, "fields": { "dir": ["left", "right"] }, "spawn": { "stage": { "hero": {} } } }"#);
    let h = p.build().unwrap().header;
    // 4 + 5 + 3 bytes: the PC rounds 12 to a multiple of 2, nothing to add
    assert!(!h.contains("spare"), "{h}");
    p.write("assets/bat.actor.json", r#"{ "actor": 1, "fields": { "speed": [0, 7] } }"#);
    p.write("assets/hero.actor.json", r#"{ "actor": 1, "fields": { "dir": ["left", "right"], "power": [0, 100000] } }"#);
    let h = p.build().unwrap().header;
    // 4 + 4 + 5 + 2 = 15, rounded to 16 by the PC
    assert!(h.contains("    uint8_t spare;"), "{h}");
}

#[test]
fn a_level_file_without_objects_of_a_type_only_empties_the_pool() {
    let p = Project::new();
    p.write("assets/hero.actor.json", r#"{ "actor": 1, "spawn": { "stage": { "gate": {} } } }"#);
    p.write("assets/bat.actor.json", r#"{ "actor": 1 }"#);
    let c = p.build().unwrap().source;
    // a gate is a line: an x and no y
    assert!(c.contains("#define ACTOR_FROM_STAGE_GATE(p_level, p_x) { p_level, KIND_HERO, p_x, 0 },"), "{c}");
    let level = LEVELS.replace(r#"{ "type": "gate", "x": 80 }"#, r#"{ "type": "hero", "x": 80, "y": 0 }"#);
    p.write("assets/stage.map.json", &level);
    let c = p.build().unwrap().source;
    assert!(c.contains("void stage_spawn(uint8_t number)\n{\n    memset(actor_pool, 0, sizeof actor_pool);\n}"), "{c}");
}

#[test]
fn the_messages() {
    let cases: [(&str, &str, &str); 22] = [
        ("assets/game.game.json", r#"{ "game": 2 }"#, "assets/game.game.json:1: this is version 2 of the format, and this kit reads version 1"),
        (
            "assets/game.game.json",
            "{\n  \"game\": 1,\n  \"pool\": {}\n}",
            "assets/game.game.json:3: the game file has no 'pool' (it has game, pools, variables, save, headers, screen, fonts, scenes, on)",
        ),
        ("assets/game.game.json", r#"{ "pools": {} }"#, "assets/game.game.json:1: \"game\": 1 is missing, the version of the format"),
        (
            "assets/game.game.json",
            r#"{ "game": 1, "pools": { "actor": { "size": 4, "kinds": ["hero"] } } }"#,
            "assets/bat.actor.json: no pool of assets/game.game.json holds bat; add it to one's \"kinds\"",
        ),
        (
            "assets/game.game.json",
            r#"{ "game": 1, "pools": { "actor": { "size": 4, "kinds": ["hero", "bat", "cat"] } } }"#,
            "assets/game.game.json:1: no kind of actor called cat (no cat.actor.json)",
        ),
        (
            "assets/game.game.json",
            r#"{ "game": 1, "pools": { "actor": { "size": 2, "kinds": ["hero", "bat"] } } }"#,
            "assets/game.game.json: the level \"one\" of assets/stage.map.json spawns 3 actors into the pool actor, which holds 2",
        ),
        (
            "assets/game.game.json",
            r#"{ "game": 1, "pools": { "actor": { "size": 4, "kinds": ["hero", "bat"] } }, "variables": { "best": { "range": [0, 9], "saved": true } } }"#,
            "assets/game.game.json:1: best is saved, and there is no \"save\": the mark that tells the save RAM of this game from any other",
        ),
        (
            "assets/game.game.json",
            r#"{ "game": 1, "pools": { "actor": { "size": 4, "kinds": ["hero", "bat"] } }, "variables": { "lives": { "range": [1, 9], "start": 0 } } }"#,
            "assets/game.game.json:1: the start of lives is 1 to 9, not 0",
        ),
        (
            "assets/game.game.json",
            r#"{ "game": 1, "pools": { "Actor": { "size": 4, "kinds": ["hero", "bat"] } } }"#,
            "assets/game.game.json:1: a pool's name starts with a small letter, since its type is the name with a capital: not Actor",
        ),
        (
            "assets/hero.actor.json",
            r#"{ "actor": 1, "fields": { "x": [0, 9] } }"#,
            "assets/hero.actor.json:1: every actor has 'x' (x, y, kind, anim, frame, palette, shown, spare); a field of its own needs another name",
        ),
        (
            "assets/hero.actor.json",
            r#"{ "actor": 1, "fields": { "dir": ["up", "down"] } }"#,
            "assets/hero.actor.json: the field dir has the choices up, down here and left, right in bat; a field's choices are the same in every kind, since C shares their names",
        ),
        (
            "assets/hero.actor.json",
            r#"{ "actor": 1, "fields": { "dir": ["left", "right"], "speed": [0, 300] } }"#,
            "assets/game.game.json:3: the kinds of actor share their fields: speed is [0, 300] in hero and [0, 7] in bat",
        ),
        (
            "assets/hero.actor.json",
            r#"{ "actor": 1, "spawn": { "cave": { "hero": {} } } }"#,
            "assets/hero.actor.json:1: no level file called cave in [levels] of superdevkit.toml (it has stage)",
        ),
        (
            "assets/hero.actor.json",
            r#"{ "actor": 1, "spawn": { "stage": { "dragon": {} } } }"#,
            "assets/hero.actor.json:1: assets/stage.map.json has no type of object called dragon (it has hero, bat, gate)",
        ),
        (
            "assets/bat.actor.json",
            r#"{ "actor": 1, "fields": { "speed": [0, 3], "side": ["left", "right"] }, "spawn": { "stage": { "bat": {} } } }"#,
            "assets/bat.actor.json:1: the field speed of the objects bat in assets/stage.map.json is [1, 4], and bat's speed is [0, 3], which does not hold it",
        ),
        (
            "assets/bat.actor.json",
            r#"{ "actor": 1, "fields": { "speed": [0, 7] }, "spawn": { "stage": { "bat": {} } } }"#,
            "assets/bat.actor.json:1: the objects bat of assets/stage.map.json have the field side, and bat has no field side to take it",
        ),
        (
            "assets/bat.actor.json",
            r#"{ "actor": 1, "fields": { "speed": [0, 7], "side": ["left", "right"] }, "spawn": { "stage": { "bat": { "speed": 3 } } } }"#,
            "assets/bat.actor.json:1: speed comes with every object bat from the level file",
        ),
        (
            "assets/hero.actor.json",
            "{\n  \"actor\": 1,\n  \"fields\": { \"dir\": [\"left\", \"right\"] },\n  \"spawn\": { \"stage\": { \"hero\": { \"dir\": \"up\" } } }\n}",
            "assets/hero.actor.json:4: dir is one of left, right, not up",
        ),
        (
            "assets/hero.actor.json",
            r#"{ "actor": 1, "spawn": { "stage": { "hero": { "anim": "fly" } } } }"#,
            "assets/hero.actor.json:1: no animation called fly",
        ),
        (
            "assets/sprites.anim.json",
            "{\n  \"anim\": 1, \"sheet\": \"assets/sprites.png\", \"size\": 16,\n  \"animations\": { \"bat\": { \"frames\": [24] } }\n}",
            "assets/sprites.anim.json:3: a frame of bat (a cell of assets/sprites.png, numbered row by row from 0) is 0 to 23, not 24",
        ),
        (
            "assets/sprites.anim.json",
            r#"{ "anim": 1, "sheet": "assets/wide.png", "size": 16, "animations": {} }"#,
            "assets/sprites.anim.json:1: assets/wide.png is 256 pixels wide; a sheet of sprites larger than 8 x 8 is 128 pixels wide, as the SNES lays out their tiles",
        ),
        (
            "assets/sprites.anim.json",
            r#"{ "anim": 1, "sheet": "assets/sprites.png", "size": 12, "animations": {} }"#,
            "assets/sprites.anim.json:1: \"size\" is a sprite's size in pixels, 8, 16, 32 or 64, not 12",
        ),
    ];
    for (file, text, message) in cases {
        let p = Project::new();
        std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/cases/wide.png"), p.dir.path().join("assets/wide.png")).unwrap();
        p.write(file, text);
        assert_eq!(p.fails(), message, "{file}: {text}");
    }
}

#[test]
fn the_files_of_a_project() {
    let p = Project::new();
    p.remove("assets/game.game.json");
    assert_eq!(p.fails(), "[assets] assets: no game file (*.game.json), which names the pools of actors and the variables");
    let p = Project::new();
    std::fs::create_dir_all(p.dir.path().join("assets/more")).unwrap();
    p.write("assets/more/other.game.json", r#"{ "game": 1 }"#);
    assert_eq!(p.fails(), "a project has one game file, and there are 2: assets/game.game.json, assets/more/other.game.json");
    let p = Project::new();
    p.write("assets/hero-2.actor.json", r#"{ "actor": 1 }"#);
    assert_eq!(p.fails(), "assets/hero-2.actor.json: 'hero-2' is no C name; the name of the file before its extensions is the asset's");
    // a folder whose name starts with a dot is not read
    let p = Project::new();
    std::fs::create_dir_all(p.dir.path().join("assets/.old")).unwrap();
    p.write("assets/.old/old.game.json", r#"{ "game": 1 }"#);
    assert!(p.build().is_ok());
}

/// The C of the studio's CatchMe as tests/golden has it, which shows in a pull request what a change to the
/// compiler does to it; `GAME_GOLDEN=1 cargo test` writes it anew.
#[test]
fn the_studio_catchme() {
    let root = repo().join("examples/studio/catchme");
    let maps = [LevelFile { file: "assets/maze.map.json".into(), name: "maze".into() }];
    let library = repo().join("lib/include");
    let o = build(&Input {
        root: &root,
        folders: &["assets".to_string()],
        maps: &maps,
        library: Some(&library),
        includes: &[],
        graphics: &["maze_gfx", "pal_ginger", "pal_black", "pal_white", "pal_brown", "pal_scared", "pal_hot"].map(String::from),
        songs: &["chase".to_string()],
        texts: &[],
    })
    .unwrap();
    let golden = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for (name, text) in [("assets.h", &o.header), ("assets.c", &o.source)] {
        let file = golden.join(name);
        if std::env::var("GAME_GOLDEN").is_ok_and(|v| !v.is_empty()) {
            std::fs::create_dir_all(&golden).unwrap();
            std::fs::write(&file, text).unwrap();
        }
        assert_eq!(&std::fs::read_to_string(&file).unwrap(), text, "{name}: GAME_GOLDEN=1 cargo test writes it anew");
    }
}

/// A sprite file's sheet: its shown layers flattened, the upper over the lower where its pixel is not 0, with the
/// file's palette; CatchMe's, of one layer, is the picture it was made of, so its tiles are the same.
#[test]
fn sprite_files_and_their_sheets() {
    let root = repo().join("examples/studio/catchme");
    let maps = [LevelFile { file: "assets/maze.map.json".into(), name: "maze".into() }];
    let library = repo().join("lib/include");
    let o = build(&Input { root: &root, folders: &["assets".to_string()], maps: &maps, library: Some(&library), includes: &[], graphics: &[], songs: &["chase".to_string()], texts: &[] })
        .unwrap();
    assert_eq!(o.sheets.len(), 1);
    let art = superdevkit_map::png::read_file(&root.join("assets/sprites.png"), Path::new("sprites.png")).unwrap();
    let sheet = superdevkit_map::png::read(&o.sheets[0].png(), Path::new("sheet.png")).unwrap();
    assert_eq!(o.sheets[0].name, "sprites");
    assert_eq!((sheet.width, sheet.height, &sheet.indices), (art.width, art.height, &art.indices));
    let rgb = |p: Option<Vec<[u8; 4]>>| p.unwrap().iter().map(|c| [c[0], c[1], c[2]]).collect::<Vec<_>>();
    assert_eq!(rgb(sheet.palette), rgb(art.palette));

    // two layers, the upper one with a pixel of its own; a hidden third one leaves nothing
    let p = Project::new();
    p.remove("assets/sprites.anim.json");
    let png = |name: &str, pixels: &[u8]| {
        let s = superdevkit_game::Sheet { name: name.into(), width: 128, height: 16, palette: vec![[0, 0, 0], [255, 0, 0], [0, 255, 0]], pixels: pixels.to_vec() };
        std::fs::write(p.dir.path().join(format!("assets/{name}.png")), s.png()).unwrap();
    };
    let mut low = vec![1u8; 128 * 16];
    low[5] = 0;
    let mut high = vec![0u8; 128 * 16];
    high[0] = 2;
    png("low", &low);
    png("high", &high);
    png("hidden", &vec![2u8; 128 * 16]);
    let sprite = |layers: &str| {
        format!(
            r##"{{ "sprite": 1, "size": 16, "palette": ["#000000", "#ff0000", "#00ff00"], "layers": [{layers}],
  "animations": {{ "hero_walk": {{ "frames": [0, 1, 7] }}, "bat": {{ "frames": [2] }} }} }}"##
        )
    };
    p.write(
        "assets/hero.sprite.json",
        &sprite(r##"{ "name": "low", "png": "assets/low.png" }, { "name": "high", "png": "assets/high.png" }, { "name": "x", "png": "assets/hidden.png", "shown": false }"##),
    );
    let o = p.build().unwrap();
    let mut want = low.clone();
    want[0] = 2;
    assert_eq!(o.sheets[0].pixels, want);
    assert_eq!(o.sheets[0].palette, [[0, 0, 0], [255, 0, 0], [0, 255, 0]]);
    // the studio's sheet of a sprite file, which the Map Lab shows, is the build's (ADR-6HFKQTGA)
    let text = std::fs::read_to_string(p.dir.path().join("assets/hero.sprite.json")).unwrap();
    let file = superdevkit_map::sprite::read(&text, Path::new("hero.sprite.json")).unwrap();
    let studio = superdevkit_map::sprite::flatten(&file, |png| superdevkit_map::png::read_file(&p.dir.path().join(png), Path::new(png))).unwrap();
    assert_eq!((studio.width, studio.height, &studio.indices), (128, 16, &o.sheets[0].pixels));
    let rgb: Vec<[u8; 3]> = studio.palette.unwrap().iter().map(|c| [c[0], c[1], c[2]]).collect();
    assert_eq!(rgb, o.sheets[0].palette);

    let cases = [
        (r##"{ "sprite": 1, "size": 16, "layers": [], "animations": {} }"##, ":1: \"palette\" is missing: the sprites' colours, [\"#000000\", ...], colour 0 the transparent one"),
        (r##"{ "sprite": 1, "size": 16, "palette": ["red"], "layers": [], "animations": {} }"##, ":1: a colour is \"#rrggbb\", as \"#f8f8f8\""),
        (r##"{ "sprite": 1, "size": 16, "palette": [], "layers": [], "animations": {} }"##, ":1: the sprites have 1 to 16 colours, colour 0 the transparent one; this palette has 0"),
        (r##"{ "sprite": 1, "size": 16, "palette": ["#000000"], "layers": [], "animations": {} }"##, ":1: \"layers\" are the sheet's layers, the bottom one first: [{ \"name\": \"art\", \"png\": \"assets/sprites.png\" }]"),
        (
            r##"{ "sprite": 1, "size": 16, "palette": ["#000000"], "layers": [{ "name": "low", "png": "assets/low.png" }], "animations": {} }"##,
            ":1: assets/low.png: the pixel at 0, 0 is colour 1, and the palette has 1 colour",
        ),
    ];
    let mut pal3 = String::from(r##"{ "sprite": 1, "size": 16, "palette": ["#000000", "#ff0000", "#00ff00"], "layers": ["##);
    pal3.push_str(r##"{ "name": "low", "png": "assets/low.png" }, { "name": "low", "png": "assets/high.png" }], "animations": {} }"##);
    for (text, message) in cases.iter().map(|(t, m)| (t.to_string(), *m)).chain([(pal3, ":1: there are two layers called low")]) {
        p.write("assets/hero.sprite.json", &text);
        assert_eq!(p.fails(), format!("assets/hero.sprite.json{message}"), "{text}");
    }
    std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/cases/wide.png"), p.dir.path().join("assets/wide.png")).unwrap();
    p.write("assets/hero.sprite.json", &sprite(r##"{ "name": "low", "png": "assets/low.png" }, { "name": "w", "png": "assets/wide.png" }"##));
    assert!(p.fails().contains("the layers of a sheet are of one size"), "{}", p.fails());
}

/// The studio's pages of the asset files: what their menus offer for CatchMe, and the check of a file's unsaved text.
#[test]
fn the_menus_and_unsaved_texts() {
    let root = repo().join("examples/studio/catchme");
    let maps = [LevelFile { file: "assets/maze.map.json".into(), name: "maze".into() }];
    let library = repo().join("lib/include");
    let graphics = ["maze_gfx", "pal_ginger"].map(String::from);
    let songs = ["chase".to_string()];
    let input = |texts: &[(String, String)]| -> Result<(), superdevkit_game::Failure> {
        check(&Input { root: &root, folders: &["assets".to_string()], maps: &maps, library: Some(&library), includes: &[], graphics: &graphics, songs: &songs, texts })
    };
    let m = menus(&Input { root: &root, folders: &["assets".to_string()], maps: &maps, library: Some(&library), includes: &[], graphics: &graphics, songs: &songs, texts: &[] });
    let entry = |n: &str| m.entries.iter().find(|e| e.name == n).unwrap_or_else(|| panic!("no entry {n}"));
    assert_eq!(entry("towards").kind, "value");
    assert_eq!(entry("towards").asks, ["tx", "ty"]);
    assert_eq!(entry("towards").from, "sdevkit/game/grid.h");
    assert!(entry("towards").text.contains("nearest"));
    assert_eq!(entry("pressed").kind, "condition");
    assert_eq!(entry("play_song").kind, "action");
    assert_eq!(entry("count").from, "built in");
    assert_eq!(entry("touches").kind, "action");
    assert_eq!(m.maps.len(), 1);
    assert_eq!(m.maps[0].name, "maze");
    assert!(m.maps[0].cells.iter().any(|c| c == "crumb"));
    assert!(m.maps[0].objects.iter().any(|o| o == "ginger"));
    assert_eq!(m.songs, ["chase"]);
    assert_eq!(m.graphics, ["maze_gfx", "pal_ginger", "sprites"]);
    assert!(m.buttons.iter().any(|b| b == "start"));
    assert_eq!(
        files(&Input { root: &root, folders: &["assets".to_string()], maps: &maps, library: Some(&library), includes: &[], graphics: &graphics, songs: &songs, texts: &[] })
            .unwrap()
            .iter()
            .filter(|f| f.ends_with(".scene.json"))
            .collect::<Vec<_>>(),
        ["assets/play.scene.json", "assets/title.scene.json"]
    );
    // the files as they are, then with an unsaved text in place of one
    assert!(input(&[]).is_ok());
    let cheese = std::fs::read_to_string(root.join("assets/cheese.actor.json")).unwrap();
    let broken = cheese.replacen("{ \"set\": \"left\", \"to\": 0 }", "{ \"go\": \"melting\" }", 1);
    assert_ne!(broken, cheese);
    let e = input(&[("assets/cheese.actor.json".to_string(), broken)]).unwrap_err();
    assert!(e.0.starts_with("assets/cheese.actor.json:8:"), "{}", e.0);
}

// --- behaviour ---------------------------------------------------------------------------------------------

/// A level file with walls and doors: a hero, bats.
const WALLS: &str = r##"{
  "map_lab": 1,
  "cell": 16,
  "kinds": [{ "char": " ", "name": "empty" }, { "char": "#", "name": "wall" }, { "char": "-", "name": "door" }],
  "objects": {
    "hero": { "snap": 16, "count": [1, 1] },
    "bat": { "snap": 16 }
  },
  "levels": [
    { "name": "one", "rows": ["# -"], "objects": [{ "type": "hero", "x": 16, "y": 0 }, { "type": "bat", "x": 32, "y": 0 }] },
    { "name": "two", "rows": ["   "], "objects": [{ "type": "hero", "x": 0, "y": 0 }] }
  ]
}
"##;

const HERO: &str = r#"{
  "actor": 1,
  "one": true,
  "fields": { "want": ["right", "up", "left", "down", "none"] },
  "walk": { "map": "stage", "walls": ["wall", "door"], "stop_at_walls": true, "speed": "min(16 + score, 32)" },
  "look": { "anim": "hero_walk", "palette": "if(score > 10, 1, 0)" },
  "on": {
    "spawn": [{ "set": "dir", "to": "left" }],
    "tick": [{ "if": "pad_dir(0) != none", "then": [{ "set": "want", "to": "pad_dir(0)" }] }],
    "cell": [
      { "do": "hit(cell_x)" },
      { "if": "can_go(want)", "then": [{ "set": "dir", "to": "want" }] }
    ]
  },
  "spawn": { "stage": { "hero": {} } }
}"#;

const BAT: &str = r#"{
  "actor": 1,
  "fields": { "wait": [0, 300] },
  "walk": { "map": "stage", "walls": ["wall", "door"], "wrap": true, "speed": 8 },
  "on": {
    "tick": [{ "if": "state = fly and timer = 0", "then": [{ "go": "rest" }], "stop": true }],
    "scare": [{ "set": "dir", "to": "reverse(dir)" }]
  },
  "states": {
    "fly": {
      "passes": ["door"],
      "look": { "anim": "bat" },
      "on": {
        "cell": [
          { "if": "hero.cell_x < cell_x", "then": [{ "set": "dir", "to": "left" }] },
          { "otherwise": true, "if": "cell(cell_x + 1, cell_y) = wall", "then": [{ "set": "dir", "to": "towards(hero.cell_x, hero.cell_y)" }] },
          { "otherwise": true, "then": [{ "set": "dir", "to": "wander()" }] }
        ]
      }
    },
    "rest": {
      "speed": 0,
      "look": { "anim": "hero_walk", "frame": 1 },
      "on": { "tick": [{ "if": "wait > 0", "then": [{ "set": "wait", "to": "wait - 1" }] }, { "otherwise": true, "then": [{ "go": "fly" }] }] }
    }
  },
  "spawn": { "stage": { "bat": { "wait": 60 } } }
}"#;

/// The small project with behaviour: the hero walks and stops at walls, the bats fly through doors and rest.
fn behaving() -> Project {
    let p = Project::new();
    p.write("assets/stage.map.json", WALLS);
    p.write(
        "assets/game.game.json",
        r#"{
  "game": 1,
  "pools": { "actor": { "size": 4, "kinds": ["hero", "bat"] } },
  "variables": { "score": [0, 999], "timer": [0, 60] },
  "headers": ["game.h"]
}"#,
    );
    p.write(
        "assets/sprites.anim.json",
        r#"{ "anim": 1, "sheet": "assets/sprites.png", "size": 16, "animations": { "hero_walk": { "frames": [0, 1], "time": 4 }, "bat": { "frames": [2] } } }"#,
    );
    p.write("assets/hero.actor.json", HERO);
    p.write("assets/bat.actor.json", BAT);
    std::fs::create_dir_all(p.dir.path().join("src")).unwrap();
    p.write("src/game.h", "/* @studio action hit(x): the hero hits the column x */\nvoid hit(int8_t x);\n");
    p
}

#[test]
fn states_rows_and_walking() {
    let o = behaving().build().unwrap();
    let (h, c) = (&o.header, &o.source);
    // the bat's walls by state: each row reads them in its state, so the table goes
    assert!(!c.contains("BAT_PASS"), "{c}");
    for line in [
        "uint8_t stage_cell(int8_t x, int8_t y);",
        "enum { STAGE_KIND_EMPTY, STAGE_KIND_WALL, STAGE_KIND_DOOR };   /* the kinds of cell of stage, in a formula cell(x, y) = door */",
        "#define hero (actor_pool[0])   /* the one hero */",
        "void hero_tick(Actor *a);   /* a tick of an actor hero: its rows of tick, then it walks */",
        "enum { BAT_FLY, BAT_REST };   /* the states of bat: its state */",
        "void bat_scare(Actor *a);   /* an actor bat: its rows of the event scare */",
        "extern uint16_t assets_clock;",
        "    uint8_t state;          /* the state: BAT_* (bat) */",
    ] {
        assert!(h.contains(line), "{line}\n{h}");
    }
    for line in [
        "#include \"sdevkit/game/grid.h\"",
        "#include \"game.h\"",
        "uint16_t sdevkit_random_state = 0xACE1;   /* sdevkit/game/random.h */",
        // the walls: the hero's and the resting bat's, the flying bat's
        "    { 0, 1, 1 },   /* wall, door */",
        "    { 0, 1, 0 },   /* wall */",
        // a row that stops the event
        "    if ((a->state == BAT_FLY) && (timer == 0)) {\n        a->state = BAT_REST;\n        return;\n    }",
        // otherwise with an if, and without
        "        if ((int8_t)(hero.x >> 4) < (int8_t)(a->x >> 4)) {\n            a->dir = DIR_LEFT;\n        } else if (stage_cell((int8_t)((int8_t)(a->x >> 4) + 1), (int8_t)(a->y >> 4)) == STAGE_KIND_WALL) {",
        "        } else {\n            a->dir = sdevkit_grid_wander((int8_t)(a->x >> 4), (int8_t)(a->y >> 4), a->dir, 1);\n        }",
        // a value of the library takes the actor's cell, direction and walls
        "a->dir = sdevkit_grid_towards((int8_t)(a->x >> 4), (int8_t)(a->y >> 4), a->dir, 1, (int8_t)(hero.x >> 4), (int8_t)(hero.y >> 4));",
        // the game's action, a choice by its field
        "    hit((int8_t)(a->x >> 4));",
        "    if (sdevkit_grid_can_go((int8_t)(a->x >> 4), (int8_t)(a->y >> 4), 0, a->want)) {",
        "    if (sdevkit_grid_pad_dir(0) != WANT_NONE) {",
        // the speeds, by state
        "    case BAT_REST:\n        speed = 0;",
        "    speed = (uint8_t)((16 + score) < 32 ? (16 + score) : 32);",
        // stops at walls, and the bats come back on the other side
        "            if (!sdevkit_grid_open((int8_t)(a->x >> 4), (int8_t)(a->y >> 4), a->dir, 0)) {",
        "        if (a->x < -STAGE_CELL) {",
        // the spawn event once the actors are in their slots
        "        case KIND_HERO:\n            hero_on_spawn(a);",
        // the looks, before the drawing
        "        a->palette = (uint8_t)(score > 10 ? 1 : 0);",
        "        case BAT_REST:\n            a->anim = ANIM_HERO_WALK;\n            a->frame = 1;",
        "            look_actor(a);",
        "    uint8_t now = (uint8_t)((assets_clock / 4) % 2);   /* 4 ticks a frame, 2 frames */",
        "ANIM_TILE[ANIM_START[a->anim] + (ANIM_CLOCK[a->anim] ? now : a->frame)]",
    ] {
        assert!(c.contains(line), "{line}\n{c}");
    }
    assert!(!c.contains("hero.x >> 4) + 1"), "{c}");
}

#[test]
fn the_messages_of_behaviour() {
    let bat = |from: &str, to: &str| {
        assert!(BAT.contains(from), "{from}");
        BAT.replacen(from, to, 1)
    };
    let hero = |from: &str, to: &str| {
        assert!(HERO.contains(from), "{from}");
        HERO.replacen(from, to, 1)
    };
    // where an entry of the kit's library is, as messages name it
    let grid = std::fs::read_to_string(repo().join("lib/include/sdevkit/game/grid.h")).unwrap();
    let at = |entry: &str| format!("sdevkit/game/grid.h:{}", grid.lines().position(|l| l.contains(&format!("@studio value {entry}("))).unwrap() + 1);
    let reverse = format!("assets/bat.actor.json:7: reverse(): reverse takes 1: reverse(dir) ({})", at("reverse"));
    let towards = format!("src/game.h:1: towards is an entry of the menus already, at {}", at("towards"));
    let cases: Vec<(&str, String, &str)> = vec![
        ("assets/bat.actor.json", bat("timer = 0", "timer = = 0"), "assets/bat.actor.json:6: state = fly and timer = = 0: '=' cannot stand here"),
        (
            "assets/bat.actor.json",
            bat("timer = 0", "clouds = 0"),
            "assets/bat.actor.json:6: state = fly and clouds = 0: there is no field, variable, choice, state or animation called clouds here",
        ),
        (
            "assets/bat.actor.json",
            bat("\"go\": \"rest\"", "\"go\": \"sleep\""),
            "assets/bat.actor.json:6: go sleep: bat has no state called sleep (it has fly, rest)",
        ),
        (
            "assets/bat.actor.json",
            bat("{ \"if\": \"hero.cell_x < cell_x\"", "{ \"otherwise\": true, \"if\": \"hero.cell_x < cell_x\""),
            "assets/bat.actor.json:15: an otherwise row follows a row with an if",
        ),
        (
            "assets/bat.actor.json",
            bat("\"wrap\": true, \"speed\": 8", "\"wrap\": true"),
            "assets/bat.actor.json:4: walk has no \"speed\": sixteenths of a pixel a tick (the state fly has none)",
        ),
        (
            "assets/bat.actor.json",
            bat("\"passes\": [\"door\"]", "\"passes\": [\"water\"]"),
            "assets/bat.actor.json: water is no kind of cell of the map stage (it has empty, wall, door)",
        ),
        (
            "assets/bat.actor.json",
            bat("\"fields\": { \"wait\": [0, 300] }", "\"fields\": { \"wait\": [0, 300], \"dir\": [0, 3] }"),
            "assets/bat.actor.json:3: dir is walk's: an actor that walks has dir (right, up, left, down, none) and sub (0 to 255)",
        ),
        (
            "assets/bat.actor.json",
            bat("\"fields\": { \"wait\": [0, 300] }", "\"fields\": { \"wait\": [0, 300], \"state\": [0, 3] }"),
            "assets/bat.actor.json:3: state is the actor's state, one of its \"states\"; a field of its own needs another name",
        ),
        ("assets/bat.actor.json", bat("reverse(dir)", "reverse()"), &reverse),
        ("assets/bat.actor.json", bat("reverse(dir)", "hit(1)"), "assets/bat.actor.json:7: hit(1): hit is an action: a row does it, { \"do\": \"hit(...)\" }"),
        (
            "assets/bat.actor.json",
            bat("\"speed\": 0", "\"speed\": \"min(wander(), 3)\""),
            "assets/bat.actor.json:22: min(wander(), 3): min takes no calls, since it reads its values twice: give the call's value to a field first",
        ),
        (
            "assets/bat.actor.json",
            bat("hero.cell_x < cell_x", "bat.x < cell_x"),
            "assets/bat.actor.json:15: bat.x < cell_x: bat.x: the game may have many of bat; a formula names only a kind with \"one\": true",
        ),
        (
            "assets/bat.actor.json",
            r#"{ "actor": 1, "on": { "cell": [{ "set": "frame", "to": 1 }] }, "spawn": { "stage": { "bat": {} } } }"#.to_string(),
            "assets/bat.actor.json: the event cell is walk's, when the actor stands on a cell, and bat does not walk",
        ),
        (
            "assets/hero.actor.json",
            hero("{ \"do\": \"hit(cell_x)\" }", "{ \"do\": \"can_go(up)\" }"),
            "assets/hero.actor.json:11: can_go(up): can_go is a condition, not an action: use it in a formula",
        ),
        (
            "assets/hero.actor.json",
            hero("\"map\": \"stage\"", "\"map\": \"cave\""),
            "assets/hero.actor.json:5: walk: no level file called cave in [levels] of superdevkit.toml",
        ),
        (
            "assets/hero.actor.json",
            hero("\"one\": true,", "\"one\": false,"),
            "assets/bat.actor.json:15: hero.cell_x < cell_x: hero.cell_x: the game may have many of hero; a formula names only a kind with \"one\": true",
        ),
        ("src/game.h", "/* @studio action towards(x): twice */\nvoid twice(int8_t x);\n".to_string(), &towards),
    ];
    for (file, text, message) in cases {
        let p = behaving();
        p.write(file, &text);
        match p.build() {
            Ok(_) => panic!("built, and should have failed with: {message}"),
            Err(e) => assert_eq!(e, message, "{file}: {text}"),
        }
    }
}

#[test]
fn a_kind_with_one_actor() {
    // first in its pool, and once in every level that spawns into it
    let p = behaving();
    p.write("assets/game.game.json", r#"{ "game": 1, "pools": { "actor": { "size": 4, "kinds": ["bat", "hero"] } }, "variables": { "score": [0, 999], "timer": [0, 60] }, "headers": ["game.h"] }"#);
    assert_eq!(
        p.fails(),
        "assets/hero.actor.json: hero has \"one\": true, and comes after a kind of many in the pool actor: the kinds with one actor come first, each in its slot"
    );
    let p = behaving();
    p.write(
        "assets/stage.map.json",
        &WALLS.replace(r#"{ "type": "hero", "x": 0, "y": 0 }"#, r#"{ "type": "bat", "x": 0, "y": 0 }"#).replace("\"count\": [1, 1]", "\"count\": [0, 1]"),
    );
    assert_eq!(
        p.fails(),
        "assets/hero.actor.json: hero has \"one\": true, and the level \"two\" of assets/stage.map.json spawns 0 of it; a kind with one actor has one in every level that spawns into its pool"
    );
}

const SCENE_MAP: &str = r##"{
  "map_lab": 1,
  "cell": 16,
  "kinds": [
    { "char": " ", "name": "empty" },
    { "char": "#", "name": "wall", "edges": 1 },
    { "char": "-", "name": "door", "tiles": [5, 6, null, null] }
  ],
  "objects": {
    "hero": { "snap": 16, "count": [1, 1] },
    "bat": { "snap": 16 }
  },
  "levels": [
    { "name": "one", "rows": ["# -"], "objects": [{ "type": "hero", "x": 16, "y": 0 }, { "type": "bat", "x": 32, "y": 0 }] },
    { "name": "two", "rows": ["   "], "objects": [{ "type": "hero", "x": 0, "y": 0 }] }
  ]
}
"##;

const SCENE_GAME: &str = r#"{
  "game": 1,
  "screen": {
    "bg1": { "tiles": "bg", "tiles_at": 0, "map_at": "0x1000" },
    "sprites": { "tiles": "spr", "at": "0x4000" },
    "palettes": { "bg": ["stage"], "sprites": ["spr"] }
  },
  "fonts": { "white": { "tile": 32, "letters": " 0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ" } },
  "scenes": ["menu", "round"],
  "pools": { "actor": { "size": 4, "kinds": ["hero", "bat"] } },
  "variables": {
    "score": [0, 999],
    "timer": [0, 60],
    "lives": { "range": [0, 9], "start": 3 },
    "frozen": { "range": [0, 1], "debug": "toggle" },
    "first": { "range": [1, 20], "start": 1, "debug": "range" }
  },
  "on": { "change score": [{ "if": "score >= 100", "then": [{ "set": "lives", "to": "lives + 1" }] }] },
  "headers": ["game.h"]
}"#;

const MENU: &str = r#"{
  "scene": 1,
  "text": [{ "at": [10, 12], "text": "PRESS START", "shown": "time % 64 < 32" }],
  "on": { "tick": [{ "if": "pressed(0, start)", "then": [{ "do": "mix_random(time)" }, { "set": "score", "to": 0 }, { "scene": "round" }] }] }
}"#;

const ROUND: &str = r#"{
  "scene": 1,
  "map": { "file": "stage", "level": "lives - 1", "at": [0, 16] },
  "variables": { "hits": [0, 9] },
  "text": [{ "at": [1, 0], "text": "SCORE" }, { "at": [7, 0], "number": "score", "digits": 3 }],
  "states": {
    "ready": {
      "still": true,
      "text": [{ "at": [2, 2], "text": "READY" }],
      "on": { "enter": [{ "do": "spawn()" }], "tick": [{ "if": "time = 60", "then": [{ "go": "play" }] }] }
    },
    "play": {
      "on": {
        "tick": [
          { "tick": "hero" },
          { "tick": "bat" },
          { "do": "touches()" },
          { "if": "count(door) = 0", "then": [{ "scene": "menu" }] },
          { "each": "bat", "then": [{ "if": "wait > 0", "then": [{ "set": "cell(cell_x, cell_y)", "to": "empty" }] }] }
        ]
      }
    }
  }
}"#;

/// The small project with scenes: a menu, and a round that is ready, then played until a bat touches the hero.
fn scened() -> Project {
    let p = behaving();
    p.write("assets/stage.map.json", SCENE_MAP);
    p.write("assets/game.game.json", SCENE_GAME);
    p.write("assets/menu.scene.json", MENU);
    p.write("assets/round.scene.json", ROUND);
    assert!(BAT.contains("\"scare\": "));
    p.write(
        "assets/bat.actor.json",
        &BAT.replacen("\"scare\": ", "\"touch hero\": [{ \"set\": \"hits\", \"to\": \"hits + 1\" }, { \"go\": \"round.ready\" }],\n    \"scare\": ", 1)
            .replacen("\"fields\"", "\"hitbox\": [4, 4, 8, 8],\n  \"fields\"", 1),
    );
    p
}

#[test]
fn scenes_texts_and_changes() {
    let o = scened().build().unwrap();
    let (h, c) = (&o.header, &o.source);
    for line in [
        "enum { SCENE_MENU, SCENE_ROUND };",
        "enum { SCENE_ROUND_READY, SCENE_ROUND_PLAY };   /* the states of round */",
        "extern uint8_t hits;        /* 0 to 9 */",
        // a range of the debug menu is the int16_t it takes
        "extern int16_t first;       /* 1 to 20, from 1 */",
    ] {
        assert!(h.contains(line), "{line}\n{h}");
    }
    for line in [
        // the screen, the debug menu, the first scene
        "    sdevkit_ppu.bgsc[0] = SDEVKIT_BGSC(0x1000, SDEVKIT_SC_32x32);",
        "    sdevkit_ppu.obsel = SDEVKIT_OBSEL(0x4000, SDEVKIT_OBJ_SIZE16_L32);",
        "    sdevkit_cgram_copy(0, STAGE_COLOURS[0][0], sizeof STAGE_COLOURS[0]);",
        "    sdevkit_cgram_copy(128, spr_pal, SPR_PAL_SIZE);",
        "    sdevkit_dbg_toggle(\"frozen\", &frozen);",
        "    sdevkit_dbg_range(\"first\", &first, 1, 20);",
        "    menu_enter();\n    sdevkit_vram_copy(0x1000, bg_map, sizeof bg_map);",
        // the map: a level by a formula, its looks, a cell set by a row, a count
        "    stage_load((uint8_t)((uint8_t)(lives - 1) % STAGE_LEVEL_COUNT));",
        "static const int16_t STAGE_EDGES[STAGE_KIND_COUNT] = { -1, 1, -1 };",
        "    { 5, 6, 0, 0 },   /* door */",
        "                stage_set_cell((int8_t)(a1->x >> 4), (int8_t)(a1->y >> 4), STAGE_KIND_EMPTY);",
        "        if (stage_count[STAGE_KIND_DOOR] == 0) {\n            assets_next_scene = SCENE_MENU;\n        }",
        // a scene's variable starts anew in it
        "    assets_scene = SCENE_ROUND;\n    assets_state = ASSETS_NO_SCENE;\n    hits = 0;",
        // texts: a number redrawn when its variable changes, then the change event's rows
        "    score = v;\n    if (assets_scene == SCENE_ROUND) {\n        put_number(7, score, 3, 33);\n    }\n    if (score >= 100) {\n        lives = (uint8_t)(lives + 1);\n    }",
        "static const uint16_t TEXT_MENU_0[11] = { 58, 60, 47, 61, 61, 32, 61, 62, 43, 60, 62 };   /* PRESS START */",
        // a text with "shown": first tested after a tick, spaces while hidden
        "    if (assets_scene == SCENE_MENU && (text_shown[0] != 2 || assets_time != 0)) {",
        "                put_fill(394, 32, 11);",
        // leaving a state: the map's cells under its text, tile 0 beside the map
        "    case SCENE_ROUND_READY:\n        for (int8_t x = 1; x <= 2; x++) {\n            stage_draw_cell(x, 0);\n        }\n        put_fill(70, 0, 1);",
        // the library's pad and random numbers, the scene that follows
        "    if (sdevkit_pressed(0, SDEVKIT_KEY_START)) {\n        sdevkit_mix_random(assets_time);\n        assets_set_score(0);\n        assets_next_scene = SCENE_ROUND;",
        // tick a kind, touches, a touch event that goes to a scene's state from an actor
        "        hero_tick(&hero);",
        "            bat_tick(a1);",
        "        if (a->kind == KIND_BAT && dx > -12 && dx < 12 && dy > -12 && dy < 12) {\n            bat_touch_hero(a);",
        "    hits = (uint8_t)(hits + 1);\n    if (assets_scene == SCENE_ROUND) {\n        round_go(SCENE_ROUND_READY);\n    }",
        // the clock stands in a tick that starts in a still state
        "    uint8_t still = (uint8_t)(assets_scene == SCENE_ROUND && (assets_state == SCENE_ROUND_READY));",
        "    assets_clock = still ? 0 : assets_ticks;",
    ] {
        assert!(c.contains(line), "{line}\n{c}");
    }
}

#[test]
fn the_messages_of_scenes() {
    let swap = |text: &str, from: &str, to: &str| {
        assert!(text.contains(from), "{from}");
        text.replacen(from, to, 1)
    };
    let cases: Vec<(&str, String, &str)> = vec![
        (
            "assets/game.game.json",
            swap(SCENE_GAME, "\"scenes\": [\"menu\", \"round\"]", "\"scenes\": [\"menu\", \"round\", \"boss\"]"),
            "assets/game.game.json:9: there is no scene called boss (no boss.scene.json)",
        ),
        (
            "assets/game.game.json",
            swap(SCENE_GAME, "\"scenes\": [\"menu\", \"round\"]", "\"scenes\": [\"menu\"]"),
            "assets/round.scene.json: the game file's \"scenes\" does not name round",
        ),
        ("assets/menu.scene.json", swap(MENU, "PRESS START", "Press start"), "assets/menu.scene.json:3: the font white has no letter 'r'"),
        (
            "assets/round.scene.json",
            swap(ROUND, ", \"digits\": 3", ""),
            "assets/round.scene.json:5: a number has \"digits\": how many it shows",
        ),
        (
            "assets/round.scene.json",
            swap(ROUND, "\"number\": \"score\"", "\"number\": \"points\""),
            "assets/round.scene.json:5: the number points: there is no variable called points",
        ),
        (
            "assets/game.game.json",
            swap(SCENE_GAME, "\"change score\"", "\"change points\""),
            "assets/game.game.json: the event change points: there is no variable called points",
        ),
        (
            "assets/game.game.json",
            swap(SCENE_GAME, "\"then\": [{ \"set\": \"lives\", \"to\": \"lives + 1\" }] }] }", "\"then\": [{ \"set\": \"lives\", \"to\": \"lives + 1\" }] }], \"change lives\": [{ \"set\": \"score\", \"to\": 0 }] }"),
            "assets/game.game.json: the event change score sets score again, by way of change lives: a change would never end",
        ),
        (
            "assets/game.game.json",
            swap(SCENE_GAME, "\"debug\": \"toggle\"", "\"debug\": \"slider\""),
            "assets/game.game.json:15: \"debug\" is toggle, action or range, how the debug menu shows it, not slider",
        ),
        (
            "assets/game.game.json",
            swap(SCENE_GAME, "\"frozen\": { \"range\": [0, 1]", "\"frozen\": { \"range\": [0, 2]"),
            "assets/game.game.json:15: frozen is a toggle or an action of the debug menu, 0 or 1: its range is [0, 1]",
        ),
        (
            "assets/game.game.json",
            swap(SCENE_GAME, "\"screen\"", "\"old_screen\""),
            "assets/game.game.json:3: the game file has no 'old_screen' (it has game, pools, variables, save, headers, screen, fonts, scenes, on)",
        ),
        (
            "assets/round.scene.json",
            swap(ROUND, "\"go\": \"play\"", "\"go\": \"over\""),
            "assets/round.scene.json:10: go over: the scene round has no state called over",
        ),
        (
            "assets/round.scene.json",
            swap(ROUND, "{ \"tick\": \"bat\" }", "{ \"send\": \"scare\" }"),
            "assets/round.scene.json:16: send scare: no actor acts here to send it to: send it in each",
        ),
        (
            "assets/round.scene.json",
            swap(ROUND, "\"variables\": { \"hits\": [0, 9] }", "\"variables\": { \"score\": [0, 9] }"),
            "assets/round.scene.json: the variable score is the game file's already; a variable has one name in the whole game",
        ),
        (
            "assets/round.scene.json",
            swap(ROUND, "\"file\": \"stage\"", "\"file\": \"cave\""),
            "assets/round.scene.json:3: the scene plays cave, and the game stage: a game has one map",
        ),
        (
            "assets/bat.actor.json",
            swap(BAT, "\"scare\": ", "\"touch bat\": [], \"scare\": "),
            "assets/bat.actor.json: the event touch bat: an actor touches the one actor of a kind with \"one\": true, and bat is none",
        ),
        (
            "assets/bat.actor.json",
            swap(BAT, "\"scare\": ", "\"change score\": [], \"scare\": "),
            "assets/bat.actor.json:7: the event 'change score': an event's name is a C name, or touch KIND, when the actor touches the one actor of KIND",
        ),
    ];
    let mut wrong = Vec::new();
    for (file, text, message) in cases {
        let p = scened();
        p.write(file, &text);
        match p.build() {
            Ok(_) => wrong.push(format!("built, and should have failed with: {message}")),
            Err(e) if e != message => wrong.push(format!("{e}\n  (expected {message})")),
            Err(_) => {}
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    // a scene needs the screen
    let p = scened();
    p.write("assets/game.game.json", &swap(SCENE_GAME, "\"screen\": {", "\"unused\": {").replace("\"unused\": {\n    \"bg1\": { \"tiles\": \"bg\", \"tiles_at\": 0, \"map_at\": \"0x1000\" },\n    \"sprites\": { \"tiles\": \"spr\", \"at\": \"0x4000\" },\n    \"palettes\": { \"bg\": [\"stage\"], \"sprites\": [\"spr\"] }\n  },\n", ""));
    assert_eq!(p.fails(), "assets/menu.scene.json: a scene plays on the screen the game file sets up, and it has no \"screen\"");
}
