# nodeflow.js

A small reusable node-graph canvas for the browser, Nuke-inspired. One file, no
dependencies, no build step. Exposes `window.NodeFlow`.

The library draws **nodes + sockets + wires + selection + pan/zoom** on a `<canvas>`.
It does *not* draw widgets inside nodes — that's the consumer's job (build an HTML
inspector, or draw your own via the `onDrawBody` callback). This matches how Nuke,
Fusion and Houdini separate the graph from the parameter panel.

## Quick start

```html
<canvas id="g" tabindex="0" style="width:100%;height:400px"></canvas>
<script src="nodeflow.js"></script>
<script>
  const nf = new NodeFlow("#g");

  nf.registerNodeType("math/add", {
    title: "Add",
    description: "a + b",
    inputs:  [{ name: "a", type: "number" }, { name: "b", type: "number" }],
    outputs: [{ name: "sum", type: "number" }],
    onCreate(n) { n.compute = inp => (inp[0] || 0) + (inp[1] || 0); },
  });

  const a = nf.createNode("math/add"); a.pos = [100, 100]; nf.graph.add(a);
  const b = nf.createNode("math/add"); b.pos = [400, 100]; nf.graph.add(b);
  nf.graph.connect(a, 0, b, 0);

  nf.on("nodeSelected", n => console.log("selected:", n && n.title));
</script>
```

## Concepts

- **Graph** — holds nodes and connections; emits events when things change.
- **Node** — a plain object (not a class): `{ id, type, title, pos, size, inputs, outputs, properties, def }`. Create via `nf.createNode(typeName)`; add to the graph with `nf.graph.add(node)`.
- **Type definition** — registered with `nf.registerNodeType(typeName, def)`. The def lists inputs, outputs, description, optional `onCreate(node)`, `onDrawBody(node, ctx, {x,y,w,h})`, `onDblClick(node, event)`.
- **Connection** — one input holds at most one connection; outputs fan out. Connections only form between matching socket types (either side can be `"*"` to accept anything).
- **Flow** — `horizontal` (inputs on the left, outputs on the right, default) or `vertical` (top-to-bottom, Nuke-style). Passed at construction.

## Interactions (built-in)

| Gesture | Action |
|---|---|
| Scroll wheel | Zoom (centres on cursor) |
| Middle-drag | Pan |
| Space + left-drag | Pan |
| Click a node | Select; drag to move |
| Shift+click a node | Add to selection |
| Drag an empty area | Rubber-band select |
| Drag a socket | Draw a wire to another compatible socket |
| Drag a connected input | Pick up the wire from its source end (re-route) |
| Right-click | Emits `contextMenu` event; consumer shows a menu |
| Double-click a node | Emits `nodeDblClick`; `def.onDblClick` runs if defined |

Delete, undo, redo, copy/paste are **not** built in. The consumer handles them via the keyboard event and the public API (see below).

## Constructor

```js
new NodeFlow(canvasOrSelector, options)
```

Options (all optional):

- `flow`: `"horizontal"` (default) or `"vertical"`
- `grid`: boolean, show the grid background (default `true`)
- `minZoom`, `maxZoom`: default 0.2 and 3
- `theme`: object of colour overrides. `theme.socketType[type] = "#hex"` sets per-type socket/wire colours; everything else (`background`, `nodeFill`, `nodeTitle`, etc.) is also overridable. See `DEFAULT_THEME` in the source.

## Public API

### Graph (`nf.graph`)

- `add(node)` / `remove(node)` / `clear()`
- `getNode(id)` / `allNodes()`
- `connect(src, srcSlot, dst, dstSlot)` → connection or `null`
- `disconnect(conn)`
- `getInputConnection(node, slot)` → connection or `null`
- `getInputNode(node, slot)` → upstream node or `null`
- `serialize()` → plain JSON object `{ nodes, connections }` (uses `node.properties` for state)
- `deserialize(json, factory)` → restore; `factory(typeName)` must return a fresh node

### NodeFlow (`nf`)

- `registerNodeType(typeName, def)`
- `createNode(typeName)` → a plain object; set `pos`, then `nf.graph.add(node)`
- `selectNode(node, additive=false)` / `deselectAll()` / `getSelection()`
- `deleteSelection()` — removes the selected nodes and their connections
- `fitToView(padding=40)` — zooms/pans so all nodes fit
- `resize()` — call after the canvas is resized by CSS
- `screenToGraph(sx, sy)` / `graphToScreen(gx, gy)`
- `mouse` — `{ sx, sy, gx, gy }` live mouse position in screen and graph coords

### Events

Subscribe with `nf.on(name, fn)`, unsubscribe with `nf.off(name, fn)`.

| Event | Payload |
|---|---|
| `nodeAdded` | `(node)` |
| `nodeRemoved` | `(node)` |
| `nodeMoved` | `(nodesMoved[])` |
| `nodeSelected` | `(node | null)` — fires on selection changes; `null` when the single selection is cleared |
| `selectionChanged` | `(nodes[])` — full array of selected nodes |
| `connectionAdded` | `(conn)` |
| `connectionRemoved` | `(conn)` |
| `graphChanged` | `()` — fires on any structural change (add/remove/connect/disconnect/clear) |
| `nodeDblClick` | `(node, event)` |
| `contextMenu` | `({ screenX, screenY, graphX, graphY, hoverNode, hoverSocket, hoverWire, originalEvent })` |
| `keyDown` | `(event)` — bubbled from the window; consumer decides what to do |

## Node type definition

```js
nf.registerNodeType("myapp/scale", {
  title: "Scale",
  description: "Resize an image",       // used by consumer (e.g. inspector)
  category: "Image",                     // used by consumer (e.g. add-node menu)
  inputs:  [{ name: "img", type: "image" }],
  outputs: [{ name: "img", type: "image" }],
  properties: { factor: 1 },             // default property values (serialised)
  bodyHeight: 0,                         // extra pixels under sockets for onDrawBody
  onCreate(node) {                       // called after createNode()
    node.compute = (inputs) => { /* ... */ };
  },
  onDrawBody(node, ctx, rect) {          // optional: draw into the node body area
    ctx.fillStyle = "#888"; ctx.font = "11px sans-serif";
    ctx.fillText("factor: " + node.properties.factor, rect.x, rect.y + 12);
  },
  onDblClick(node, event) { /* ... */ }, // optional
});
```

A node object has:

- `id` — assigned when added to the graph
- `type` — the typeName string
- `title` — defaults to `def.title`, mutable
- `pos` — `[x, y]` in graph coords
- `size` — `[w, h]`; auto-computed from input/output count + `bodyHeight`
- `inputs` — array of `{ name, type, connection }` (connection is one object or null)
- `outputs` — array of `{ name, type, connections }` (array; outputs can fan out)
- `properties` — your own state object, included in `serialize()`
- `def` — the type def (same reference the registry holds)
- `compute` (optional) — your pipeline function, if you use the pull-cache pattern

## Pull-based evaluation (pattern, not built in)

Nodeflow doesn't execute the graph itself. The usual pattern is a lazy pull:

```js
const cache = new Map();    // node.id -> { version, output, key }
let versionCounter = 1;

function pull(node) {
  if (!node) return null;
  const inputs = [], versions = [];
  for (let i = 0; i < node.inputs.length; i++) {
    const src = nf.graph.getInputNode(node, i);
    if (!src) { inputs.push(null); versions.push("-"); continue; }
    pull(src);
    const d = cache.get(src.id);
    inputs.push(d ? d.output : null); versions.push(d ? d.version : "-");
  }
  const key = JSON.stringify(node.properties) + "|" + versions.join(",");
  const prev = cache.get(node.id);
  if (prev && prev.key === key) return prev.output;
  const output = node.compute ? node.compute(inputs) : null;
  cache.set(node.id, { version: ++versionCounter, output, key });
  return output;
}
```

Call `pull(someNode)` from your render loop, or when a param changes. Nodes whose
inputs haven't changed return cached output. Fast tweaks on late-stage params don't
re-run upstream work.

## Theming

The default dark theme suits a tool like Pixel Lab. Override selectively:

```js
new NodeFlow("#g", {
  theme: {
    background: "#fff",
    nodeFill: "#eee",
    socketType: { image: "#8aa7e0", audio: "#c48ad6" },
  },
});
```

## File structure

Single file, ~650 lines. No build step. Drop it next to your HTML:

```html
<script src="nodeflow.js"></script>
```

It exposes `window.NodeFlow` (class) with `NodeFlow.Graph` and `NodeFlow.version`.

## Current limits (what's not done yet)

- No undo / redo stack
- No copy / paste
- No node collapse / resize
- No backdrops or "dot" reroute nodes built in — add as node types if you need them
- Right-click opens no menu by itself; you handle `contextMenu` and show one

Keep an eye on these if they become important. The library intentionally stays small.
