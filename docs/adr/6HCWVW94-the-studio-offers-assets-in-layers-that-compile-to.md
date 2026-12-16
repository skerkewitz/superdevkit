# ADR-6HCWVW94: The studio offers assets in layers that compile to C, with scenes and actor kinds apart

**Context.** The studio (ADR-6HB88C5F) grew lab by lab: the editor, the BRR Lab (ADR-6HBDC88Z), the first
two stages of the Map Lab (ADR-6HBMHPER). The parts had no model of a game behind them. A brainstorm
([summary](../brainstorm/studio-asset-model_2026-12-16.md)) asked what the studio is for: a classic SNES game
(platformer, RPG, shoot 'em up) made by someone who draws but does not program, without the game being
slower or more limited than one written in C, and without the studio becoming necessary for anyone else.
[studio-assets.md](../studio-assets.md) then went through the assets a game needs, from what the examples and
Blubber Blasen do by hand and from how GameMaker, GB Studio, Godot, SGDK and LDtk divide the same ground, and
left five questions open, decided here.

**Decision.**

- The studio offers assets in layers: what people make (pictures, samples, songs, text); the SNES's resources
  (palettes, tiles, tile maps, BRR samples); building blocks (tile kinds, sprites, animations, fonts, sound
  effects, songs, paths, timelines); behaviour (actor kinds, behaviours, events, cell rules); places (maps,
  spawn points, triggers); scenes; and the game (scene flow, variables, save data, settings).
- Every asset is a text file that the build reads without the studio, and compiles to C data and functions,
  as level files become a header of macros (ADR-6H6C4G77). Nothing is interpreted while the game runs. Every
  part is optional, and a game written in C, as the examples are, needs none of it. Each part is measured in
  cycles and bytes against hand-written code.
- Behaviour is made from choices, not code: state machines as the skeleton of an actor kind, filled with
  behaviours (measured C modules with numbers) and rows of conditions and actions. The choices offered are C
  functions with a comment that declares them, so a programmer can add one; an actor kind can be written in
  C, and the whole project can be turned into C for good.
- Scenes and actor kinds are assets of their own. A scene is one state of the game (a title, a round, a boss
  fight) and owns the hardware's setup, its song, its effects, its events and its camera; an actor kind lives
  in a pool of fixed size. The build checks each scene against the SNES's budgets (VRAM, CGRAM, audio RAM,
  sprites).
- The SNES's resources are made by the build from pictures and samples; an expert may pin one (a palette
  shared on purpose, tiles at a fixed place in VRAM).
- A scene has no type that runs it. Choosing "platformer" for a new scene fills in defaults (the camera, a
  player with platformer movement), which can all be changed afterwards.
- A scene takes a list of maps, played in order by default; an event can choose one.
- Variables are global, or belong to a scene and start anew with it; the variables of different scenes may
  share memory. Any variable can be marked as saved, and the build lays out save RAM from them.
- The examples come in two versions: the existing ones in C stay as they are, and CatchMe, Steinschlag and
  Er-Tüp are made again with the studio, next to them, CatchMe first. A studio version plays the recording of
  the hand-written one, and its pictures must match frame by frame.
- This amends ADR-6HBMHPER: its third stage, the layer behind and the objects, waits for the asset model,
  since the objects of a level file become spawn points and triggers.

**Alternatives.**

- Events as bytecode for a small machine on the console, as GB Studio's GBVM: easy to build, but slower than
  C, against the rule that a game made with the studio is no worse than one written by hand.
- Genre engines in C with slots to fill (the Shoot-'Em-Up Construction Kit, RPG Maker): the fastest way to a
  finished game, but sealed, and every game of a genre alike.
- Everything a scene, nested, as in Godot: one concept, but on the SNES a scene decides the hardware's setup
  and an actor lives in a pool.
- The SNES's resources always explicit, as SGDK's: full control, but the person who draws must learn the
  console's colour and tile rules first. Always implicit: an expert loses control where it counts.
- Scene types that run the scene (GB Studio): quick to start, a sealed engine again.
- One map per scene: a hundred rounds of one kind would be a hundred scenes with the same rules.
- All variables global: wastes WRAM on numbers only one scene uses.
- An AI in the studio that writes the events from words: the person would not feel the game was theirs.

**Consequences.** The studio's next work is a thin slice through all layers on CatchMe's studio version,
measured against the hand-written game, before any layer is widened. The asset files and the saved rows of
events need a format with versions. The list of choices for events needs care as long as the studio exists.
Steinschlag's cave needs rules for the cells of a map, which no part of this designs yet. Dialogue, menus and
inventory come later. `tools/map_lab.html` stays the editor of objects until the asset model has its own.
