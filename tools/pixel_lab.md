# Pixel Lab

A node-based picture-to-SNES-PNG tool. Open `tools/pixel_lab_nodes.html` in a browser
(no server needed; our node-graph library `nodeflow.js` is vendored in the same
folder). Drop a picture on the window, chain nodes for the pipeline you want, export a
palette-indexed PNG for `superdevkit png`.

The original single-pipeline tool is still there as `tools/pixel_lab.html`; the
node-based one is `tools/pixel_lab_nodes.html`. The node-graph library it uses is
documented in `tools/nodeflow.md`.

## The pipeline

Every stage is a node. The default graph is:

    Source → Scale → Palette → Map + dither → Clean-up → Tiles

`Palette` also feeds `Map + dither`, `Clean-up` and `Tiles` so those stages know which
colours exist. Insert `Colour correct (image)` before `Palette` to warm or cool the
picture; insert `Colour correct (palette)` after `Palette` to re-tint the whole
palette without re-dithering (this is how SNES games do fades and mood shifts).

Click a node to preview its output in pane A. Pane B auto-shows the farthest-downstream
node (the "final" result). Pin a node to pane B with `2` to compare A against anything
you like (A/B tuning, Houdini-style).

## Data types on sockets

Only three — the `image` socket is self-describing (it carries its own `format` in
metadata):

- **image** — a picture. Format is either `rgba8` (the raw, loaded picture from
  Source) or `lab_float` (Lab-space pixels + opacity mask, produced by Scale and
  Colour correct image). Nodes that need Lab auto-convert if given an rgba8.
- **palette** — the chosen SNES palette (colours, ramps).
- **indexmap** — per-pixel palette index.

So Source → Palette connects directly (Palette does the Lab conversion itself).
Scale is still the normal first step because running Palette or Map on a full-size
source is slow; Scale collapses the picture to the target pixel size first.

## Nodes

- **Source** — the picture. Double-click to open a file picker, or drop/paste. Every
  Source has its own image; `Open…` goes to the selected Source (or the first one).
  Outputs an `image` in `rgba8` format.
- **Scale / crop** — cuts and resizes to the target pixel size. Pick a downscale mode
  per picture: `average` for soft photos, `median` for comics, `dominant` for pixel art.
  Takes an `rgba8` image; outputs a `lab_float` image.
- **Colour correct (image)** — brightness, contrast, saturation, gamma on the
  continuous Lab image before quantisation. Converts rgba8 → lab_float on input if
  needed. The simple 4-slider variant; for full control use **Grade**.
- **Grade** — Nuke's Grade node. Per-RGB-channel blackpoint, whitepoint, lift, gain,
  multiply, offset and gamma, plus `reverse` and black/white clamps. Operates in
  linear RGB internally (Lab → RGB → grade → Lab). 23 parameters total.
- **Palette** — picks the SNES palette. `ramps` builds artist-style colour ramps with
  a hue shift from shadow to light; `kmeans` picks N best-fitting colours. `bpp` caps
  the size (`4` → 15 colours plus optional transparent).
- **Colour correct (palette)** — same knobs as the image version, applied to the N
  palette entries. Cheap, no re-dithering.
- **Map + dither** — maps every image pixel to the closest palette colour. Ordered
  Bayer dithers are reproducible; Floyd-Steinberg and Atkinson distribute error for
  smoother gradients. `edgeProtect` skips dithering on strong edges.
- **Clean-up** — removes lone speckle pixels (reads neighbours), draws outer or inner
  outlines, fixes L-shaped corner artefacts.
- **Tiles** — counts unique 8×8 tiles (flips count as the same) and optionally merges
  tiles whose colour distance is below `tileMerge`. The SNES tile map has 1024 entries,
  so the count must fit.

## Shortcuts

Modelled after Nuke, since Nuke has the strongest reputation for keyboard-driven work
among the big compositors.

### Add a node

**Nuke-style insert:** if exactly one node is selected, adding a new node via `Tab` or
a letter shortcut will **insert** it after the selection — connect source → new, and
divert any downstream wires to go through the new node. Select Scale, press `G` →
Grade slots in between Scale and everything it was feeding. Right-click in empty
space places at the cursor instead (no selection-aware insert).

| Key | Action |
|---|---|
| `Tab` | Open the add-node popup. Type to search, Enter to insert. |
| `R` | Source (Read) |
| `S` | Scale / crop |
| `G` | Grade (Nuke-style: bp/wp/lift/gain/multiply/offset/gamma per RGB) |
| `Shift+G` | Colour correct (palette) |
| via Tab: "cc" | Colour correct (image) — the simpler 4-slider variant |
| `A` | Palette |
| `D` | Map + dither |
| `C` | Clean-up |
| `T` | Tiles |

### Load pictures

| Action | Target |
|---|---|
| Double-click a Source | Opens the file picker for that Source. |
| Toolbar `Open…` | Selected Source → the Source upstream of what you're previewing → the first Source. |
| Drop a file on the window | Same target resolution as `Open…`. |
| `Ctrl+V` paste an image | Same. |
| Toolbar `Test picture` | Replaces the active Source with a built-in test image. |

### Viewer panes

| Key | Action |
|---|---|
| Click a node | Preview it in pane A. |
| `2` | Pin the selected node to pane B. |
| `1` (in graph area) | Unpin pane B — goes back to auto-finding the final node. |

### Viewer zoom & pan (per pane)

Mouse over the pane you want — F/1 target whichever pane the cursor is in.

| Key | Action |
|---|---|
| Wheel | Zoom in / out, centred on the cursor. |
| Middle-drag / `Space`+drag | Pan. |
| `F` | Fit the image to the pane. |
| `1` | 100% (one source pixel per screen pixel), centred. |
| `Fit` / `1:1` buttons | Same as `F` / `1`, in each pane's header. |

### Inspector

| Key | Action |
|---|---|
| `I` | Toggle the inspector panel. |
| `📌` button | Freeze the inspector on one node while clicking around. |

### Help

| Key | Action |
|---|---|
| `H` or `?` | Open the in-app help overlay. |
| `Esc` | Close the overlay or the add-node popup. |

### Graph

| Key | Action |
|---|---|
| Scroll wheel | Zoom (centres on cursor). |
| Middle-drag / `Space`+drag | Pan. |
| Drag a socket | Create a connection (only matching types connect). |
| Drag a connected input | Pick up the wire from its source (re-route). |
| Drag empty canvas | Rubber-band select. |
| Right-click | Opens the Tab add-node popup at the cursor. |
| `Del` / `Backspace` | Delete selected nodes. |
| `Shift+click` | Add to multi-selection. |
| `F` | Fit the graph to view. |

## Layout

Horizontal graph flow at the bottom (like Blender, Fusion, After Effects), image
previews on top for horizontal pixels, inspector on the right where tall-and-narrow
fits parameters. Vertical splitter between graph and viewers; horizontal splitter
between viewers and inspector. Both are draggable.

The toolbar lets you switch between single and dual viewer, and between horizontal
and vertical pane split.

## Export

The `PNG…` button writes a palette-indexed PNG from the farthest-downstream indexmap
(pane B if dual, pane A otherwise). The PNG is ready for

    superdevkit png tiles name_gfx.png name out

Use `tiles2` or `tiles8` instead of `tiles` for 2-bpp or 8-bpp palettes.
