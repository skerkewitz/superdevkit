# Brainstorm addendum: an asset view, sprites stored once, and Aseprite

2026-12-17. A session that compared the studio with GameMaker. Most of what it came to is decided
already: the asset model (ADR-6HCWVW94, [studio-assets.md](../../studio-assets.md), from the
[brainstorm of 2026-12-16](studio-asset-model_2026-12-16.md)), one file per asset and the asset compiler
`superdevkit-game` in Rust, which the release ships ([studio-asset-files.md](../../studio-asset-files.md)),
behaviour as rows compiled to C (ADR-6HDA87MF), sprite files (ADR-6HE1YR61) and the import of Aseprite's
files (ADR-6HE5WV09). The session was held on an older develop and did not see these, so this page keeps
only what it added. Nothing in the repository was changed during it.

## 1. An asset view, and an asset opens in a tab

**What there is.** A bar of views on the far left: Project (the files as a tree, each opening in a tab),
Sound, Maps, Game, Pixels and Explorer. Each view has its own explorer in the sidebar: the Pixels view
lists the sprite files, the Game view the scenes and actor kinds, the Maps view the level files. A
beginner who wants to see what their game is made of has to visit four views.

**The idea.** The Project view gets a switch above the tree, Files | Assets. Assets lists the project's
asset files grouped by type (sprites, animations, actor kinds, scenes, levels, sounds), with a
thumbnail where there is a picture, the way GameMaker's asset browser does. Opening an asset opens a tab
whose editor depends on the type: a sprite file in the pixel editor, a level file in the map editor, an
actor kind or a scene in the Game view's page. Each asset shows what it uses and what uses it ("this
sprite: the cat and the scared cat"), so the beginner sees what a change or a deletion touches.

The rule the user gave for it: a project-wide tool, of which a project has one (the sound bank of
`sfx.json`, the music), stays a view; a single asset (this sprite, this level, this actor kind) opens as a
tab. It amends the rule of 2026-12-15 that a lab is a view and never a tab, which came from `sfx.json`
opening in a tab like a C file; that file stays a view under the new rule.

**Rating.**

| | |
|---|---|
| Realistic? | Yes: the asset compiler already finds the asset files by their second extension, and the editors exist. |
| Cost | About a week: the list with thumbnails, an index of who uses whom, the editors in tabs. |
| Fragility | Low to medium: the index has to follow changes on disk, as the tree does. |
| Works for others? | Beginners and artists get one map of their game; a programmer can stay in Files. |
| New problems | Two ways to one editor (the view and the tab) unless the views of single assets go; an editor written for a whole view has to fit in a tab. |
| Reversible? | Yes, it is the page's layout. |
| Fits the plans? | Needs a record, since it changes how the views are laid out. |

**Open.** Whether the Pixels, Maps and Game views stay beside the tabs or give way to them; how an editor
that has its explorer in the sidebar (the Maps view's levels of a file) looks in a tab.

## 2. A sprite stored once, and the sprites packed per scene

**What there is.** `studio-assets.md` decided that the build makes the SNES's resources and an expert may
pin one, and that it sums up a scene's VRAM, CGRAM and audio RAM. What is built places them by hand: the
game file's `screen` names where the tiles and maps go in VRAM (`tiles_at`, `map_at`, the sprites' `at`)
and lists the sprite palettes; a sheet's `first` names its first tile among the sprites' 512. A sprite file
is flattened into one picture and converted on its own (ADR-6HE1YR61), so nothing notices that two sheets
hold the same tile or the same tile mirrored.

**The idea.** The asset compiler sees the whole project, so it knows which actor kinds each scene can
spawn, and with them which sprites and animations the scene needs. For each scene it

- keeps a tile once when several sprites or sheets have it, mirrored ones too (the SNES flips a sprite
  for free);
- packs the sprite palettes: two kinds whose colours fit one palette of 15 share it, remapped;
- places 16 x 16 sprites as the SNES wants them (tiles N, N+1, N+16 and N+17, a square in a grid 16
  tiles wide);
- decides for each animation whether all its frames stay in VRAM or the current frame is copied into a
  fixed place when it changes, within the room left and the DMA of a vertical blank;
- says on the asset that breaks a limit what breaks it ("play: the cats, the cheese and the mouse need 9
  sprite palettes, the SNES has 8"), and shows each asset's share of the scene's budget in its editor.

The hand-placed addresses of `screen` then become the expert's pins, and what is not pinned the build
places.

**Rating.**

| | |
|---|---|
| Realistic? | Yes, and the hardest part of the asset model: palette packing needs heuristics, the squares and the streaming are constraints on top. |
| Cost | Weeks, in steps that each stand alone: tiles once (with mirrors), then palettes, then sets per scene and streaming. In Rust only, as the asset compiler is. |
| Fragility | High: a better heuristic moves tiles, and what moves changes every check that hashes the sprite table (`server/game/src/generate.rs:683` hashes `assets_oam`). The output must be the same for the same input. |
| Works for others? | Everyone; the expert needs the pins, and anyone debugging in Mesen needs a report of where things went. |
| New problems | The layout is no longer what someone chose; a report of it is part of the work. |
| Reversible? | Yes as long as C and the rows name sprites and animations, never tile numbers. |
| Fits the plans? | It is how decision 2 of `studio-assets.md` gets built for sprites; the level editor proposal ([studio-editor-proposal.md](../../studio-editor-proposal.md)) is the same for backgrounds. |

## 3. Aseprite: no hard coupling

The session's first idea was a build that reads `.aseprite` files as sources. The user rejected coupling
the kit to a format it does not control. ADR-6HE5WV09 decided the same for the same reason: the page
imports an Aseprite file once into a sprite file, which is the source from then on. One difference came
up: the session's import would update an existing sprite file from a newer Aseprite file by the names of
its tags, where the record refuses to write over a sprite file and wants a new name.

## Recommendation

Point 1 first, then point 2 in its steps, each measured, and after them each asset's share of the scene's
budget in its editor; the user agreed to this order. Point 2 is what makes "as easy as GameMaker" and "as
good as hand-made" meet: the person who draws never places a tile, and the ROM wastes none. Point 3 needs
nothing now.

## Decision

The user wants the asset view with assets in tabs (point 1) and a build that keeps a sprite several actor
kinds use once (point 2). The asset compiler stays in Rust only, and ships in the release as it does.
Neither point has a record yet; each gets one when it is built.

## Open questions

- Point 1: whether the views of single assets stay beside the tabs; the record for the new rule.
- Point 2: where the expert's pins go once the build places things (the game file's `screen`, or the
  asset); what the layout report looks like; how much cycles and DMA streaming costs, measured on an
  example with more frames than fit in VRAM.
- Point 3: whether a re-import may update a sprite file in place.
