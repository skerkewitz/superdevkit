# ADR-6HCXJQ9H: The studio gets a pixel art editor of its own, after the asset model's first slice

**Context.** The studio's asset model (ADR-6HCWVW94) starts from what people make: pictures, and the sprites
and animations made of them. The studio has no way to draw them. `tools/pixel_lab.html` converts a finished
picture (a photo, a painting) into an indexed PNG the SNES can show; it does not draw. Aseprite is the tool most
pixel artists use, and its features are what a drawing tool for games needs: layers, frames on a timeline, tags
that name an animation's frames, onion skin, indexed colours, a pencil that keeps lines a pixel wide, shading.
The user owns it and finds its interface, drawn in big pixels, annoying to work with.

**Decision.**

- The studio gets a pixel art editor with Aseprite's features as its model, not its look: an interface in the
  studio's own style. It is a view of the studio with its own explorer, as the other labs are.
- It comes after the first slice of the asset model, CatchMe made again with the studio. The slice defines the
  sprite and animation assets from CatchMe's existing pictures; the editor then draws and animates exactly
  those, rather than bringing a format of its own.
- Its files are the studio's own: PNG for the pixels, and text for layers, frames and tags. Aseprite's files
  (`.aseprite`) can be imported; the studio does not write them.
- Drawing is free: the editor does not hold the artist to the SNES's rules (its colours, palettes of 16, tiles,
  VRAM). The build checks them, as it does for every picture.
- The Pixel Lab stays a tool of its own for now. Whether it becomes part of the editor ("import a picture") is
  decided when the editor exists.

**Alternatives.**

- Before the slice, or beside it: the art of the slice could be drawn in the studio, but the editor would decide
  the format of animations before the asset model had been tried.
- `.aseprite` as the format, read and written by the editor and the build: an artist could use either tool on
  the same file, but the studio would have to keep everything it does not understand intact on every save,
  and git cannot show what changed. Own files only, without import: artists who use Aseprite would start over.
- The SNES's rules live while drawing, as warnings, or strictly enforced: fewer surprises at the build, but
  sketching freely first and fitting the picture to the console afterwards gets in the way.
- The Pixel Lab and the editor as one view from the start.

**Consequences.** The editor's animations are the asset model's, and its pictures go through the build's
checks like any other; an artist learns of a broken rule from the build, so its messages must say where in
the picture the problem is. Work in Aseprite comes into the studio once, by import. `tools/pixel_lab.html`
stays until the question of its place is decided.
