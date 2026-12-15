//! The looks the studio draws: those of the header for kinds of blocks and rules, the tiles of `tiles`
//! and `edges`, and what is refused. That the header itself is the Java's is the Gradle task
//! studioMapDiff's to check.

use std::path::{Path, PathBuf};

use superdevkit_map::{CellLook, Checked, Files, check, convert, root_of};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn checked(file: &Path) -> Checked {
    let root = root_of(file);
    check(&std::fs::read_to_string(file).unwrap(), file, "pub", Files { root: &root, shown: &root, inside: None })
}

fn checked_text(text: &str) -> Checked {
    let cases = repo().join("server/map/tests/cases");
    check(text, Path::new("t.map.json"), "pub", Files { root: &cases, shown: Path::new(""), inside: None })
}

/// The entries of a list of the header, `X(...)` each split at ", ".
fn entries(header: &str, list: &str) -> Vec<Vec<String>> {
    let start = header.find(&format!("#define PUB_{list}_LIST(X)")).unwrap();
    header[start..]
        .lines()
        .skip(1)
        .map_while(|l| l.trim().strip_prefix("X("))
        .map(|l| l.trim_end_matches(" \\").trim_end_matches(')').split(", ").map(String::from).collect())
        .collect()
}

/// A grid of the header: [level][row][column].
fn grid(header: &str, name: &str) -> Vec<Vec<Vec<usize>>> {
    let start = header.find(&format!("#define PUB_{name} {{")).unwrap();
    let mut levels = vec![];
    for line in header[start..].lines().skip(1) {
        let line = line.trim().trim_end_matches(" \\");
        if line == "{" {
            levels.push(vec![]);
        } else if let Some(row) = line.strip_prefix("{ ") {
            let row = row.trim_end_matches(" },");
            levels.last_mut().unwrap().push(row.split(',').map(|n| n.parse().unwrap()).collect());
        } else if line == "}" {
            break;
        }
    }
    levels
}

#[test]
fn every_cell_looks_as_the_header_says() {
    let mut files: Vec<PathBuf> = ["catchme/assets/maze", "ertuep/assets/stage1", "ertuep/assets/stage2", "ertuep/assets/stage3", "steinschlag/assets/caves"]
        .iter()
        .map(|f| repo().join(format!("examples/{f}.map.json")))
        .collect();
    files.push(repo().join("server/map/tests/cases/pub.map.json"));
    for file in files {
        let c = checked(&file);
        let header = c.header.unwrap_or_else(|e| panic!("{}: {e}", file.display()));
        let looks = c.looks.unwrap();
        let kinds = grid(&header, "CELLS");
        // a file with kinds of `tiles` or `edges` has no looks in the header: the game draws those cells
        let game = header.contains("_LOOKS {").then(|| (entries(&header, "LOOK"), grid(&header, "LOOKS")));
        let mut cells = 0;
        for (n, level) in looks.levels.iter().enumerate() {
            let level = level.as_ref().unwrap();
            for (y, row) in level.cells.iter().enumerate() {
                for (x, &i) in row.iter().enumerate() {
                    let studio = &looks.looks[i];
                    assert_eq!(studio.kind, kinds[n][y][x], "{}: level {n}, cell ({x}, {y})", file.display());
                    cells += 1;
                    let Some((list, grid)) = &game else { continue };
                    let game = &list[grid[n][y][x]];
                    // X(KIND, SHEET, PALETTE, block, mirrored x, mirrored y, ...)
                    let block = if game[1] == "NONE" { None } else { Some(game[3].parse().unwrap()) };
                    assert_eq!(studio.block, block, "{}: level {n}, cell ({x}, {y})", file.display());
                    assert_eq!((studio.mirror_x, studio.mirror_y), (game[4] == "1", game[5] == "1"), "{}: ({x}, {y})", file.display());
                    assert_eq!(studio.sheet.is_some(), game[1] != "NONE");
                }
            }
        }
        assert!(cells > 0, "{}", file.display());
    }
}

/// A level of one kind of 16 x 16 pixels, a wall of 16 edges from tile 0 of stage.png.
fn walls(rows: &str) -> String {
    format!(
        r##"{{ "map_lab": 1, "cell": 16, "sheets": {{ "stage": "stage.png" }},
  "kinds": [ {{ "char": " ", "name": "open" }}, {{ "char": "#", "name": "wall", "sheet": "stage", "edges": 0 }},
             {{ "char": "o", "name": "chili", "sheet": "stage", "tiles": [20, null, 22, 23] }} ],
  "levels": [ {{ "rows": {rows} }} ] }}"##
    )
}

fn tiles_at(c: &Checked, x: usize, y: usize) -> CellLook {
    let looks = c.looks.as_ref().unwrap();
    looks.looks[looks.levels[0].as_ref().unwrap().cells[y][x]].clone()
}

#[test]
fn a_tile_of_edges_joins_within_its_cell_and_the_same_kind_around() {
    let c = checked_text(&walls(r###"["   ", " # ", "   "]"###));
    assert!(c.header.is_ok());
    // 1 up, 2 right, 4 below, 8 left: a wall alone joins only its own other tiles
    assert_eq!(tiles_at(&c, 1, 1).tiles, Some(vec![Some(6), Some(12), Some(3), Some(9)]));
    let c = checked_text(&walls(r###"["## ", "## ", "   "]"###));
    // the top left wall: its neighbours right and below are walls; beyond the level's edge nothing is
    assert_eq!(tiles_at(&c, 0, 0).tiles, Some(vec![Some(6), Some(14), Some(7), Some(15)]));
    assert_eq!(tiles_at(&c, 0, 0).block, None);
    assert_eq!(tiles_at(&c, 2, 2).sheet, None, "an open cell shows the backdrop");
}

#[test]
fn each_kind_has_a_look_of_its_own() {
    let c = checked_text(&walls(r###"[" "]"###));
    let kinds = c.looks.unwrap().kinds;
    assert_eq!(kinds.len(), 3);
    assert_eq!(kinds[0].sheet, None);
    // a wall alone: no neighbour joins it
    assert_eq!(kinds[1].tiles, Some(vec![Some(6), Some(12), Some(3), Some(9)]));
    assert_eq!(kinds[2].tiles, Some(vec![Some(20), None, Some(22), Some(23)]));
}

#[test]
fn tiles_are_drawn_as_written() {
    let c = checked_text(&walls(r###"["o"]"###));
    assert_eq!(tiles_at(&c, 0, 0).tiles, Some(vec![Some(20), None, Some(22), Some(23)]));
    assert_eq!(tiles_at(&c, 0, 0).palette.as_deref(), Some("stage"));
}

#[test]
fn a_level_the_build_refuses_has_no_looks_and_the_others_keep_theirs() {
    let text = walls(r###"["# "] }, { "rows": ["#x"]"###);
    let c = checked_text(&text);
    let looks = c.looks.unwrap();
    assert!(looks.levels[0].is_some());
    assert!(looks.levels[1].is_none());
    assert_eq!(c.header.unwrap_err().0, "t.map.json, line 4: no kind has the character 'x'");
}

#[test]
fn without_its_kinds_a_file_has_no_looks() {
    let c = checked_text(&walls(r###"["#"]"###).replace(r#""sheet": "stage", "edges""#, r#""sheet": "gone", "edges""#));
    assert!(c.looks.is_none());
    assert_eq!(c.header.unwrap_err().0, "t.map.json, line 2: no sheet \"gone\"");
}

#[test]
fn the_studio_reads_no_picture_outside_the_project() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("game");
    std::fs::create_dir(&project).unwrap();
    std::fs::copy(repo().join("server/map/tests/cases/stage.png"), dir.path().join("stage.png")).unwrap();
    let text = walls(r###"["#"]"###).replace("\"stage.png\"", "\"../stage.png\"");
    let inside = project.canonicalize().unwrap();
    let files = Files { root: &project, shown: Path::new(""), inside: Some(&inside) };
    let c = check(&text, Path::new("t.map.json"), "pub", files);
    assert_eq!(c.header.unwrap_err().0, "t.map.json, line 1: no such picture: ../stage.png");
    // the command line has no project: there the picture is read
    assert!(convert(&text, Path::new("t.map.json"), "pub", Files { root: &project, shown: &project, inside: None }).is_ok());
}

#[test]
fn sheets_have_their_size_blocks_and_colours() {
    let c = checked_text(&walls(r###"["#"]"###));
    let sheet = &c.looks.unwrap().sheets[0];
    assert_eq!((sheet.name.as_str(), sheet.file.as_str(), sheet.width, sheet.height, sheet.blocks), ("stage", "stage.png", 128, 16, 8));
    let colours = sheet.colours.unwrap();
    assert_eq!((colours[0], colours[1]), (0x7FFF, 0));
}
