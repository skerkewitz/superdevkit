//! The reading half of ProjectTest (cli/src/test/java/superdevkit/project/ProjectTest.java), test for test:
//! superdevkit.toml read and checked, and where the kit's programs are found. The other half (the plans of
//! the builds, init, the symbol check, the server of `run web`) comes with the command.

use std::path::{Path, PathBuf};

use superdevkit_gfx::Mode;
use superdevkit_project::{Graphic, Kit, LevelFile, Project, Track, project};

const VERSION: &str = "0.12.1";

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

fn project(dir: &Path, toml: &str) -> Result<Project, String> {
    std::fs::write(dir.join(project::FILE), toml).unwrap();
    project::read(dir, VERSION).map_err(|e| e.0)
}

fn error(dir: &Path, toml: &str) -> String {
    project(dir, toml).expect_err("an error")
}

fn graphic(mode: Mode, png: &str, name: &str, first: i32) -> Graphic {
    Graphic { mode, png: png.into(), name: name.into(), first, sprite: None }
}

#[test]
fn reads_a_project() {
    let tmp = tempfile::tempdir().unwrap();
    let p = project(
        tmp.path(),
        r#"name = "game"
superdevkit = "0.6"
sram = 16
sources = ["src", "extra/one.c"]
[graphics]
tiles = ["a/sheet.png", { png = "a/boss.png", name = "boss_gfx" }]
mode7 = [{ png = "a/m7.png", first = 33 }]
palette = ["a/pal.png"]
[sound]
sfx = "a/sfx/sfx.json"
music = ["a/music/title.ogg", { file = "a/music/1-boss.xm", name = "boss" }]
"#,
    )
    .unwrap();
    assert_eq!(p.name, "game");
    assert_eq!(p.sram, 16);
    assert_eq!(p.compiler, "dampf");
    assert_eq!(p.graphics, vec![
        graphic(Mode::Tiles, "a/sheet.png", "sheet", 1),
        graphic(Mode::Tiles, "a/boss.png", "boss_gfx", 1),
        graphic(Mode::Palette, "a/pal.png", "pal", 1),
        graphic(Mode::Mode7, "a/m7.png", "m7", 33),
    ]);
    assert_eq!(p.sfx.as_deref(), Some("a/sfx/sfx.json"));
    assert_eq!(p.music, vec![
        Track { file: "a/music/title.ogg".into(), name: "title".into() },
        Track { file: "a/music/1-boss.xm".into(), name: "boss".into() },
    ]);
    assert_eq!(p.include_dirs(), vec![tmp.path().join("src"), tmp.path().join("extra")]);
}

#[test]
fn refuses_what_it_does_not_take() {
    let tmp = tempfile::tempdir().unwrap();
    let t = tmp.path();
    let base = "name = \"g\"\nsuperdevkit = \"0.6\"\nsources = [\"src\"]\n";
    assert!(error(t, &format!("{base}colour = 1\n")).contains("unknown key 'colour'"));
    assert!(error(t, &base.replace("superdevkit = \"0.6\"\n", "")).contains("'superdevkit'"));
    assert!(error(t, &base.replace("0.6", "six")).contains("two or three numbers"));
    assert!(error(t, &format!("{base}sram = 40000\n")).contains("0 to 32768"));
    assert!(error(t, &base.replace("[\"src\"]", "[]")).contains("'sources'"));
    assert!(error(t, &format!("{base}[graphics]\ntiles = [\"a/x-y.png\"]\n")).contains("no C name"));
    assert!(error(t, &format!("{base}[graphics]\ntiles = [\"a/x.png\"]\npalette = [\"b/x.png\"]\n")).contains("two pictures are called x"));
    assert!(error(t, &format!("{base}[graphics]\nmode7 = [{{ png = \"m.png\", first = 0 }}]\n")).contains("1 to 255"));
    assert!(error(t, &format!("{base}[sound]\nmusic = 1\n")).contains("music is an array"));
    assert!(error(t, &format!("{base}[sound]\nmusic = [\"a/x.ogg\", \"b/x.wav\"]\n")).contains("two tracks are called x"));
    assert!(error(t, &format!("{base}[sound]\nmusic = [\"a/1.ogg\"]\n")).contains("no C name"));
    assert!(error(t, &format!("{base}[sound]\nvoices = 2\n")).contains("unknown key 'voices'"));
    assert!(error(t, "name = \"g g\"\n").contains("'name'"));
    assert_eq!(
        error(t, &format!("compiler = \"gcc\"\n{base}")),
        "superdevkit.toml: 'compiler' is \"dampf\" or \"dampfr\", the compiler of the SNES build, not \"gcc\""
    );
    assert!(error(t, &format!("compiler = 1\n{base}")).contains("'compiler' is a string"));
}

#[test]
fn dampfr_is_the_installations_else_the_repositorys() {
    let tmp = tempfile::tempdir().unwrap();
    let repository = Kit { home: repository() };
    let installation = tmp.path().join("installation");
    let bin = installation.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let built = repository.home.join("compiler/dampfr/target/release/dampfr");
    let none = Kit { home: tmp.path().to_path_buf() }.dampfr(Some(&installation), false).unwrap_err();
    assert_eq!(
        none,
        format!(
            "no dampfr at {}: it is built with Cargo (./gradlew installDist in the kit's repository, with Rust installed)",
            bin.join("dampfr").display()
        )
    );
    if built.is_file() {
        assert_eq!(repository.dampfr(Some(&installation), false).unwrap(), built);
    }
    std::fs::write(bin.join("dampfr"), "").unwrap();
    assert_eq!(repository.dampfr(Some(&installation), false).unwrap(), bin.join("dampfr"));
    // on Windows its name ends with .exe
    std::fs::write(bin.join("dampfr.exe"), "").unwrap();
    assert_eq!(repository.dampfr(Some(&installation), true).unwrap(), bin.join("dampfr.exe"));
}

#[test]
fn the_asset_compiler_is_found_as_dampfr_is() {
    let tmp = tempfile::tempdir().unwrap();
    let repository = Kit { home: repository() };
    let installation = tmp.path().join("installation");
    let bin = installation.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let none = Kit { home: tmp.path().to_path_buf() }.game(Some(&installation), false).unwrap_err();
    assert_eq!(
        none,
        format!(
            "no superdevkit-game at {}: it is built with Cargo (./gradlew installDist in the kit's repository, with Rust installed)",
            bin.join("superdevkit-game").display()
        )
    );
    let built = repository.home.join("server/target/release/superdevkit-game");
    if built.is_file() {
        assert_eq!(repository.game(Some(&installation), false).unwrap(), built);
    }
    std::fs::write(bin.join("superdevkit-game.exe"), "").unwrap();
    assert_eq!(repository.game(Some(&installation), true).unwrap(), bin.join("superdevkit-game.exe"));
}

#[test]
fn the_studio_is_found_as_the_asset_compiler_is() {
    let tmp = tempfile::tempdir().unwrap();
    let repository = Kit { home: repository() };
    let installation = tmp.path().join("installation");
    let bin = installation.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let none = Kit { home: tmp.path().to_path_buf() }.studio(Some(&installation), false).unwrap_err();
    assert_eq!(
        none,
        format!(
            "no superdevkit-studio at {}: it is built with Cargo (./gradlew installDist in the kit's repository, with Rust installed)",
            bin.join("superdevkit-studio").display()
        )
    );
    std::fs::write(bin.join("superdevkit-studio"), "").unwrap();
    assert_eq!(repository.studio(Some(&installation), false).unwrap(), bin.join("superdevkit-studio"));
    std::fs::write(bin.join("superdevkit-studio.exe"), "").unwrap();
    assert_eq!(repository.studio(Some(&installation), true).unwrap(), bin.join("superdevkit-studio.exe"));
}

#[test]
fn level_files_become_headers() {
    let tmp = tempfile::tempdir().unwrap();
    let t = tmp.path();
    let head = "name = \"g\"\nkit = \"..\"\nsources = [\"src\"]\n";
    let p = project(t, &format!("{head}[levels]\nmaps = [\"a/stage1.map.json\", {{ map = \"a/2.json\", name = \"caves\" }}]\n")).unwrap();
    assert_eq!(p.maps, vec![
        LevelFile { file: "a/stage1.map.json".into(), name: "stage1".into() },
        LevelFile { file: "a/2.json".into(), name: "caves".into() },
    ]);
    assert!(p.generates()); // build/gen is an include folder
    assert!(error(t, &format!("{head}[levels]\nmaps = [\"a/1.map.json\"]\n")).contains("'1' is no C name"));
    assert!(error(t, &format!("{head}[levels]\nmaps = \"a/s.map.json\"\n")).contains("array"));
    assert!(error(t, &format!("{head}[levels]\nmaps = [{{ name = \"x\" }}]\n")).contains("without 'map'"));
    assert!(error(t, &format!("{head}[levels]\nmap = []\n")).contains("unknown key 'map'"));
    assert!(error(t, &format!("{head}[graphics]\ntiles = [\"a/Maze.png\"]\n[levels]\nmaps = [\"a/maze.map.json\"]\n")).contains("maze.h is taken"));
    assert!(error(t, &format!("{head}[levels]\nmaps = [\"a/s.map.json\", \"b/s.map.json\"]\n")).contains("s.h is taken"));
}

#[test]
fn asset_files_become_assets_c() {
    let tmp = tempfile::tempdir().unwrap();
    let t = tmp.path();
    let head = "name = \"g\"\nkit = \"..\"\nsources = [\"src\"]\n";
    let p = project(t, &format!("{head}[levels]\nmaps = [\"a/maze.map.json\"]\n[assets]\nfolders = [\"a\", \"more\"]\n")).unwrap();
    assert_eq!(p.assets, vec!["a", "more"]);
    assert!(p.generates());
    assert!(error(t, &format!("{head}[assets]\nfolders = []\n")).contains("[assets] folders names the folders"));
    assert!(error(t, &format!("{head}[assets]\nfolder = [\"a\"]\n")).contains("unknown key 'folder'"));
    assert!(error(t, &format!("{head}[graphics]\ntiles = [\"a/assets.png\"]\n[assets]\nfolders = [\"a\"]\n")).contains("a picture is called assets"));
}

#[test]
fn sprite_files_become_pictures() {
    let tmp = tempfile::tempdir().unwrap();
    let t = tmp.path();
    let head = "name = \"g\"\nkit = \"..\"\n[assets]\nfolders = [\"a\"]\n";
    std::fs::create_dir_all(t.join("a/more")).unwrap();
    std::fs::create_dir_all(t.join("a/.old")).unwrap();
    std::fs::write(t.join("a/more/hero.sprite.json"), "{}").unwrap();
    std::fs::write(t.join("a/.old/old.sprite.json"), "{}").unwrap();
    let p = project(t, &format!("{head}[graphics]\ntiles = [\"a/maze.png\"]\n")).unwrap();
    assert_eq!(p.graphics, vec![graphic(Mode::Tiles, "a/maze.png", "maze", 1), Graphic {
        mode: Mode::Tiles,
        png: "build/gen/sprites/hero.png".into(),
        name: "hero".into(),
        first: 1,
        sprite: Some("a/more/hero.sprite.json".into())
    }]);
    assert!(
        error(t, &format!("{head}[graphics]\ntiles = [\"b/hero.png\"]\n"))
            .contains("[graphics] b/hero.png and the sprite file a/more/hero.sprite.json are both called hero")
    );
}

#[test]
fn a_define_with_a_space_is_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let toml = "name = \"g\"\nsuperdevkit = \"0.9\"\nsources = [\"src\"]\n[desktop]\ndefines = [\"A B\"]\n";
    assert!(error(tmp.path(), toml).contains("NAME=VALUE"));
}

#[test]
fn an_unknown_key_of_build_is_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let toml = "name = \"g\"\nsuperdevkit = \"0.9\"\nsources = [\"src\"]\n[build]\nafter = [\"x\"]\n";
    assert!(error(tmp.path(), toml).contains("after"));
}

#[test]
fn the_defines_go_to_their_targets_and_a_folder_without_its_file_is_named() {
    let tmp = tempfile::tempdir().unwrap();
    let p = project(
        tmp.path(),
        "name = \"g\"\nsuperdevkit = \"0.9\"\nsources = [\"src\"]\n[snes]\ndefines = [\"S\"]\n[desktop]\ndefines = [\"D=1\"]\n",
    )
    .unwrap();
    assert_eq!(p.defines_for("snes"), ["S"]);
    assert_eq!(p.defines_for("linux"), ["D=1"]);
    assert_eq!(p.defines_for("win64"), ["D=1"]);
    assert!(p.defines_for("web").is_empty());
    let none = tmp.path().join("none");
    let message = project::read(&none, VERSION).unwrap_err().0;
    assert_eq!(
        message,
        format!("no superdevkit.toml in {} (a project of the kit has one: superdevkit init makes it)", none.display())
    );
}
