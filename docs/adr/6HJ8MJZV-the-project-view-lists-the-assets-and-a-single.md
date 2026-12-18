# ADR-6HJ8MJZV: The Project view lists the assets, and a single asset opens in a tab of its own

**Context.** The studio grew a view for each editor: Sound, Maps, Game, Pixels, each with an explorer of its
own in the sidebar (ADR-6HCXJQ9H made the pixel art editor such a view). A beginner who wants to see what
the game is made of has to visit four of them, and each holds one open asset: the Pixels view asked before
it let go of a sprite with changes, and forgot its undo. A session compared the studio with GameMaker, whose
assets are one list, each opening in a tab of its own; the user asked for the same, and that a project-wide
tool stays a view ([the brainstorm's addendum](../archive/brainstorm/studio-assets-addendum_2026-12-17.md), point 1).
It amends the rule of 2026-12-15 that a lab is a view and never a tab, which came from `sfx.json` opening
in a tab as if it were C.

**Decision.**

- The Project view's sidebar shows the assets or the files (Assets | Files). The assets come in groups (the
  game, scenes, actors, levels, sprites, animations, pictures, sound), each with a picture where it has one,
  and the chosen one with the assets it uses and the ones that use it.
- Which asset names which is the kit's asset compiler's to say (`superdevkit_game::assets`, through
  `GET /api/assets`), from the places where the build looks a name up; the page decides nothing about it.
- A single asset opens in a tab of its own, with its own editor, undo and tools, kept while another tab or
  view is shown; only the tab shown takes the keys. One a project has once (the game file, the sound effects)
  opens its view.
- The change comes in two pull requests. The first lists the assets and opens the sprite files, pictures
  and Aseprite files in tabs of the pixel art editor; the Pixels view goes. The second does the same for the
  level files, scenes and kinds of actor, and the Maps view goes; the Game view keeps the game file.

**Alternatives.**

- The list opens the views, and there are no tabs for assets: little work, but still one sprite at a time.
- Tabs that switch a view's one editor between assets, the views kept beside them: quick, but switching
  between two sprites loses the undo and asks about the changes, and the tab and the view show each other's
  choice. Krautrecker's editor, which the roadmap puts in a tab, would need real tabs anyway.

**Consequences.** The pixel art editor's state is one per tab (`PixelTab`), so its tabs stay mounted while
hidden. The Pixels view's explorer is gone: `+ Sprite` and the Aseprite files to import are in the Sprites
group, and an Aseprite file's tab becomes the sprite file's when it is imported (ADR-6HE5WV09's import is
unchanged). Until the second pull request, a level file opens the Maps view and a scene, a kind or an
animation file the Game view. A file can be open twice, as text from Files and in its editor from Assets.
