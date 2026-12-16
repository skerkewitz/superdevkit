//! The asset compiler on small projects: what it makes of them, and what it refuses and how it says so.
//! That the C compiles and plays as the hand-written CatchMe is StudioExamplesTest's (the build's Java tests).

use std::path::{Path, PathBuf};

use superdevkit_game::{Input, LevelFile, Output, build};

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
        std::fs::copy(repo().join("examples/studio/catchme/assets/sprites_gfx.png"), p.dir.path().join("assets/sprites.png")).unwrap();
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
        build(&Input { root: self.dir.path(), folders: &["assets".to_string()], maps: &maps }).map_err(|f| f.0)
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
            "assets/game.game.json:3: the game file has no 'pool' (it has game, pools, variables, save)",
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
    let o = build(&Input { root: &root, folders: &["assets".to_string()], maps: &maps }).unwrap();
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
