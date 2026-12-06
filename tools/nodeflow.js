// nodeflow.js -- a small reusable node-graph canvas, Nuke-inspired.
// One file, no dependencies, no build step. Exposes window.NodeFlow.
//
// Design:
//   - Canvas 2D rendering, bezier wires, plain-object nodes.
//   - The library draws only titles + I/O sockets. Widgets are the consumer's job
//     (build an HTML inspector, or draw them yourself via onDrawBody).
//   - No modifier-key hijacking: pan via middle-drag or Space+drag; Shift adds to
//     selection; delete removes the selection. Right-click emits an event and lets
//     the consumer decide what to do.
//   - Horizontal flow by default (inputs on the left, outputs on the right); set
//     flow: "vertical" for Nuke-style top-to-bottom.
//
// Public API:
//   const nf = new NodeFlow(canvasEl, { flow, theme, grid });
//   nf.registerNodeType("myapp/scale", { title, inputs, outputs, ... });
//   const n = nf.createNode("myapp/scale"); n.pos = [x, y]; nf.graph.add(n);
//   nf.graph.connect(src, srcSlot, dst, dstSlot);
//   nf.on("nodeSelected",  (node) => { ... });
//   nf.on("selectionChanged", (sel) => { ... });
//   nf.on("connectionAdded",   (conn) => { ... });
//   nf.on("connectionRemoved", (conn) => { ... });
//   nf.on("nodeDblClick",  (node, event) => { ... });
//   nf.on("contextMenu",   ({ screenX, screenY, graphX, graphY, hoverNode, hoverSocket, hoverWire }) => { ... });
//   nf.on("graphChanged",  () => { ... });
//   nf.on("keyDown",       (event) => { ... });
//   const json = nf.graph.serialize(); nf.graph.deserialize(json);

(function (global) {
"use strict";

// ====================================================================== defaults
const DEFAULT_THEME = {
  background:        "#121318",
  grid:              "rgba(255,255,255,0.04)",
  gridMajor:         "rgba(255,255,255,0.09)",
  nodeFill:          "#2a2e37",
  nodeFillSelected:  "#394050",
  nodeBorder:        "#1a1c22",
  nodeBorderSelected:"#e0b84c",
  nodeShadow:        "rgba(0,0,0,0.35)",
  nodeTitle:         "#e0b84c",
  nodeTitleBg:       "#232630",
  nodeText:          "#d9dce3",
  nodeTextDim:       "#8a909c",
  socketStroke:      "#0b0c10",
  socketDim:         "rgba(255,255,255,0.08)",     // sockets that can't accept the pending wire
  socketOk:          "#7fb77e",                     // ring around sockets that can
  wire:              "#9aa0ac",
  wireActive:        "#e0b84c",
  wireReject:        "#e07a5f",
  tooltipBg:         "rgba(10,12,16,0.92)",
  tooltipFg:         "#d9dce3",
  tooltipBorder:     "#e0b84c",
  rubberband:        "rgba(224,184,76,0.18)",
  rubberbandBorder:  "#e0b84c",
  // one colour per socket "type" (fallback below). Consumers can override via options.theme.socketType.
  socketType: {
    "*":        "#9aa0ac",
    "number":   "#7fb77e",
    "image":    "#8aa7e0",
    "palette":  "#e07a5f",
    "indexmap": "#c48ad6",
  },
};

const TITLE_H = 24;
const SOCKET_R = 5;
const SOCKET_GAP = 20;        // vertical spacing between sockets in horizontal flow
const NODE_PAD_X = 10;
const NODE_PAD_Y = 6;
const MIN_NODE_W = 140;

// ====================================================================== Graph
class Graph {
  constructor() {
    this.nodes = new Map();     // id -> node
    this.connections = [];      // { id, srcId, srcSlot, dstId, dstSlot }
    this._nextNodeId = 1;
    this._nextConnId = 1;
    this._listeners = {};
  }

  // events
  on(name, fn)    { (this._listeners[name] = this._listeners[name] || new Set()).add(fn); return () => this.off(name, fn); }
  off(name, fn)   { const s = this._listeners[name]; if (s) s.delete(fn); }
  emit(name, ...args) { const s = this._listeners[name]; if (!s) return; for (const fn of s) fn(...args); }

  // nodes
  add(node) {
    if (!node.id) node.id = this._nextNodeId++;
    else this._nextNodeId = Math.max(this._nextNodeId, node.id + 1);
    this.nodes.set(node.id, node);
    this.emit("nodeAdded", node);
    this.emit("graphChanged");
    return node;
  }
  remove(node) {
    if (!this.nodes.has(node.id)) return false;
    // remove any connections touching this node
    for (const c of this.connections.slice()) {
      if (c.srcId === node.id || c.dstId === node.id) this._removeConnection(c);
    }
    this.nodes.delete(node.id);
    this.emit("nodeRemoved", node);
    this.emit("graphChanged");
    return true;
  }
  getNode(id) { return this.nodes.get(id); }
  allNodes()  { return [...this.nodes.values()]; }

  // connections
  connect(src, srcSlot, dst, dstSlot) {
    if (!src || !dst) return null;
    const srcOut = src.outputs && src.outputs[srcSlot];
    const dstIn  = dst.inputs  && dst.inputs[dstSlot];
    if (!srcOut || !dstIn) return null;
    if (srcOut.type !== "*" && dstIn.type !== "*" && srcOut.type !== dstIn.type) return null;
    if (src.id === dst.id) return null;
    // an input holds one connection; replace if present
    if (dstIn.connection) this._removeConnection(dstIn.connection);
    const conn = { id: this._nextConnId++, srcId: src.id, srcSlot, dstId: dst.id, dstSlot };
    this.connections.push(conn);
    srcOut.connections = srcOut.connections || [];
    srcOut.connections.push(conn);
    dstIn.connection = conn;
    this.emit("connectionAdded", conn);
    this.emit("graphChanged");
    return conn;
  }
  disconnect(conn) { this._removeConnection(conn); this.emit("graphChanged"); }
  _removeConnection(conn) {
    const i = this.connections.indexOf(conn); if (i < 0) return;
    this.connections.splice(i, 1);
    const src = this.nodes.get(conn.srcId), dst = this.nodes.get(conn.dstId);
    if (src && src.outputs[conn.srcSlot]) {
      const arr = src.outputs[conn.srcSlot].connections || [];
      const j = arr.indexOf(conn); if (j >= 0) arr.splice(j, 1);
    }
    if (dst && dst.inputs[conn.dstSlot] && dst.inputs[conn.dstSlot].connection === conn) {
      dst.inputs[conn.dstSlot].connection = null;
    }
    this.emit("connectionRemoved", conn);
  }
  // upstream helpers
  getInputConnection(node, slot) { return node.inputs[slot] ? node.inputs[slot].connection : null; }
  getInputNode(node, slot)       { const c = this.getInputConnection(node, slot); return c ? this.nodes.get(c.srcId) : null; }

  // clear
  clear() {
    this.nodes.clear();
    this.connections.length = 0;
    this._nextNodeId = 1; this._nextConnId = 1;
    this.emit("graphChanged");
  }

  // serialize to JSON-safe object
  serialize() {
    return {
      nodes: this.allNodes().map(n => ({
        id: n.id, type: n.type, pos: n.pos.slice(), size: n.size.slice(),
        properties: n.properties ? JSON.parse(JSON.stringify(n.properties)) : {},
      })),
      connections: this.connections.map(c => ({ srcId: c.srcId, srcSlot: c.srcSlot, dstId: c.dstId, dstSlot: c.dstSlot })),
    };
  }
  // restore from serialize(); requires node factory (type -> node)
  deserialize(data, factory) {
    this.clear();
    for (const nd of data.nodes || []) {
      const n = factory(nd.type);
      if (!n) continue;
      n.id = nd.id; n.pos = nd.pos.slice(); if (nd.size) n.size = nd.size.slice();
      n.properties = nd.properties || {};
      this.add(n);
    }
    for (const c of data.connections || []) {
      const s = this.getNode(c.srcId), d = this.getNode(c.dstId);
      if (s && d) this.connect(s, c.srcSlot, d, c.dstSlot);
    }
  }
}

// ====================================================================== NodeFlow (canvas + interactions)
class NodeFlow {
  constructor(canvas, options) {
    if (typeof canvas === "string") canvas = document.querySelector(canvas);
    if (!canvas) throw new Error("NodeFlow: canvas element required");
    const opts = options || {};
    this.canvas = canvas;
    this.ctx = canvas.getContext("2d");
    this.graph = new Graph();
    this.types = {};
    this.theme = Object.assign({}, DEFAULT_THEME, opts.theme || {});
    if (opts.theme && opts.theme.socketType) this.theme.socketType = Object.assign({}, DEFAULT_THEME.socketType, opts.theme.socketType);
    this.flow = opts.flow || "horizontal";    // or "vertical"
    this.grid = opts.grid !== false;
    this.minZoom = opts.minZoom || 0.2;
    this.maxZoom = opts.maxZoom || 3;

    // view
    this.pan = { x: 0, y: 0 };
    this.zoom = 1;

    // interaction
    this.selection = new Set();
    this.state = "idle";    // idle | pan | dragNode | drawWire | rubberband
    this.mouse = { sx: 0, sy: 0, gx: 0, gy: 0, buttons: 0 };
    this._lastMouse = { gx: 0, gy: 0 };
    this._pendingWire = null;   // { from: {node, slot, isOutput} }
    this._rubberband = null;    // { x0, y0, x1, y1 }
    this._dragOffsets = null;   // Map(node -> [dx, dy])
    this._spaceDown = false;
    this._moved = false;        // to distinguish click from drag
    this.hoverNode = null;
    this.hoverSocket = null;    // { node, slot, isOutput }
    this.hoverWire = null;

    this._attach();

    this._dpr = Math.max(1, Math.round(devicePixelRatio || 1));
    this.resize();
    this._needsRender = true;
    this._loop = this._loop.bind(this);
    this._raf = requestAnimationFrame(this._loop);
    // repaint whenever graph changes
    this.graph.on("graphChanged", () => this.requestRender());
  }

  // ----- listeners
  on(name, fn)  { return this.graph.on(name, fn); }
  off(name, fn) { this.graph.off(name, fn); }
  emit(name, ...a) { this.graph.emit(name, ...a); }

  // ----- node types
  registerNodeType(typeName, def) {
    this.types[typeName] = Object.assign({ inputs: [], outputs: [], properties: {} }, def);
  }
  createNode(typeName) {
    const def = this.types[typeName]; if (!def) { console.warn("Unknown node type:", typeName); return null; }
    const node = {
      id: 0, type: typeName, title: def.title || typeName,
      pos: [0, 0], size: [MIN_NODE_W, 0],
      inputs:  (def.inputs  || []).map(s => ({ name: s.name, type: s.type || "*", connection: null })),
      outputs: (def.outputs || []).map(s => ({ name: s.name, type: s.type || "*", connections: [] })),
      properties: JSON.parse(JSON.stringify(def.properties || {})),
      def,
    };
    node.size = this._computeNodeSize(node);
    if (def.onCreate) def.onCreate(node);
    return node;
  }

  // ----- public ops
  requestRender() { this._needsRender = true; }
  resize() {
    const r = this.canvas.getBoundingClientRect();
    this.canvas.width  = Math.max(1, Math.round(r.width  * this._dpr));
    this.canvas.height = Math.max(1, Math.round(r.height * this._dpr));
    this.requestRender();
  }
  getSelection() { return [...this.selection]; }
  selectNode(node, additive) {
    if (!additive) this.selection.clear();
    if (node) this.selection.add(node);
    this._emitSelection();
  }
  deselectAll() { if (!this.selection.size) return; this.selection.clear(); this._emitSelection(); }
  deleteSelection() {
    if (!this.selection.size) return;
    const sel = [...this.selection];
    this.selection.clear();
    for (const n of sel) this.graph.remove(n);
    this._emitSelection();
  }
  fitToView(padding) {
    const nodes = this.graph.allNodes(); if (!nodes.length) return;
    let minX = Infinity, minY = Infinity, maxX = -Infinity, maxY = -Infinity;
    for (const n of nodes) {
      minX = Math.min(minX, n.pos[0]); minY = Math.min(minY, n.pos[1]);
      maxX = Math.max(maxX, n.pos[0] + n.size[0]); maxY = Math.max(maxY, n.pos[1] + n.size[1]);
    }
    const pad = padding == null ? 40 : padding;
    const w = this.canvas.width / this._dpr, h = this.canvas.height / this._dpr;
    const zx = w / (maxX - minX + 2 * pad), zy = h / (maxY - minY + 2 * pad);
    this.zoom = Math.max(this.minZoom, Math.min(this.maxZoom, Math.min(zx, zy)));
    const cx = (minX + maxX) / 2, cy = (minY + maxY) / 2;
    this.pan.x = w / 2 - cx * this.zoom;
    this.pan.y = h / 2 - cy * this.zoom;
    this.requestRender();
  }
  // coord conversions
  screenToGraph(sx, sy) { return [(sx - this.pan.x) / this.zoom, (sy - this.pan.y) / this.zoom]; }
  graphToScreen(gx, gy) { return [gx * this.zoom + this.pan.x, gy * this.zoom + this.pan.y]; }

  // ----- node size + socket position
  _computeNodeSize(node) {
    const nSlots = Math.max(node.inputs.length, node.outputs.length);
    const w = node.size && node.size[0] > MIN_NODE_W ? node.size[0] : MIN_NODE_W;
    const extra = node.def && node.def.bodyHeight ? node.def.bodyHeight : 0;
    const h = TITLE_H + NODE_PAD_Y + Math.max(SOCKET_GAP, nSlots * SOCKET_GAP) + extra + NODE_PAD_Y;
    return [w, h];
  }
  // can `from` connect to `to`? Used by UI feedback while drawing a wire.
  _canConnect(from, to) {
    if (!from || !to) return false;
    if (from.isOutput === to.isOutput) return false; // same direction (in→in or out→out)
    if (from.node === to.node) return false;         // can't connect a node to itself
    const out = from.isOutput ? from : to;
    const inn = from.isOutput ? to   : from;
    const outType = out.node.outputs[out.slot].type;
    const inType  = inn.node.inputs[inn.slot].type;
    return outType === "*" || inType === "*" || outType === inType;
  }

  // socket center in graph coords
  socketPos(node, slot, isOutput) {
    const [w, h] = node.size;
    const y0 = node.pos[1] + TITLE_H + NODE_PAD_Y + SOCKET_GAP / 2;
    const y = y0 + slot * SOCKET_GAP;
    const x = isOutput ? node.pos[0] + w : node.pos[0];
    return [x, y];
  }

  // ====================================================================== rendering
  _loop() { if (this._needsRender) { this._needsRender = false; this._render(); } this._raf = requestAnimationFrame(this._loop); }
  _render() {
    const ctx = this.ctx, w = this.canvas.width, h = this.canvas.height;
    ctx.save();
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    ctx.fillStyle = this.theme.background;
    ctx.fillRect(0, 0, w, h);
    ctx.scale(this._dpr, this._dpr);
    ctx.translate(this.pan.x, this.pan.y);
    ctx.scale(this.zoom, this.zoom);

    if (this.grid) this._drawGrid();

    // wires
    for (const c of this.graph.connections) this._drawConnection(c);
    // pending wire
    if (this._pendingWire) this._drawPendingWire();

    // nodes (draw selected on top)
    const nodes = this.graph.allNodes();
    for (const n of nodes) if (!this.selection.has(n)) this._drawNode(n, false);
    for (const n of nodes) if (this.selection.has(n))  this._drawNode(n, true);

    // rubber-band in screen-space overlay
    ctx.restore();
    if (this._rubberband) this._drawRubberband();
    if (this.hoverSocket) this._drawSocketTooltip();
  }

  _drawGrid() {
    const ctx = this.ctx;
    const w = this.canvas.width / this._dpr, h = this.canvas.height / this._dpr;
    const [x0, y0] = this.screenToGraph(0, 0);
    const [x1, y1] = this.screenToGraph(w, h);
    const step = 20;
    ctx.strokeStyle = this.theme.grid; ctx.lineWidth = 1 / this.zoom;
    ctx.beginPath();
    const sx = Math.floor(x0 / step) * step, sy = Math.floor(y0 / step) * step;
    for (let x = sx; x <= x1; x += step) { ctx.moveTo(x, y0); ctx.lineTo(x, y1); }
    for (let y = sy; y <= y1; y += step) { ctx.moveTo(x0, y); ctx.lineTo(x1, y); }
    ctx.stroke();
    ctx.strokeStyle = this.theme.gridMajor;
    ctx.beginPath();
    const mstep = 100;
    const mx = Math.floor(x0 / mstep) * mstep, my = Math.floor(y0 / mstep) * mstep;
    for (let x = mx; x <= x1; x += mstep) { ctx.moveTo(x, y0); ctx.lineTo(x, y1); }
    for (let y = my; y <= y1; y += mstep) { ctx.moveTo(x0, y); ctx.lineTo(x1, y); }
    ctx.stroke();
  }

  _drawNode(node, selected) {
    const ctx = this.ctx, [x, y] = node.pos, [w, h] = node.size;
    // shadow
    ctx.save();
    ctx.shadowColor = this.theme.nodeShadow; ctx.shadowBlur = 8; ctx.shadowOffsetY = 2;
    ctx.fillStyle = selected ? this.theme.nodeFillSelected : this.theme.nodeFill;
    this._roundRect(x, y, w, h, 5); ctx.fill();
    ctx.restore();
    // title bar
    ctx.fillStyle = this.theme.nodeTitleBg;
    this._roundRect(x, y, w, TITLE_H, 5, true);
    ctx.fill();
    // title text
    ctx.fillStyle = selected ? this.theme.nodeBorderSelected : this.theme.nodeTitle;
    ctx.font = "600 12px system-ui, sans-serif"; ctx.textBaseline = "middle"; ctx.textAlign = "left";
    ctx.fillText(node.title, x + 10, y + TITLE_H / 2);
    // border
    ctx.strokeStyle = selected ? this.theme.nodeBorderSelected : this.theme.nodeBorder;
    ctx.lineWidth = selected ? 2 : 1;
    this._roundRect(x, y, w, h, 5); ctx.stroke();
    // sockets + labels
    ctx.textBaseline = "middle"; ctx.font = "11px system-ui, sans-serif";
    const pend = this._pendingWire && this._pendingWire.from;
    for (let i = 0; i < node.inputs.length; i++) {
      const s = node.inputs[i], [sx, sy] = this.socketPos(node, i, false);
      const cand = { node, slot: i, isOutput: false };
      const state = pend ? (this._canConnect(pend, cand) ? "ok" : "dim") : "normal";
      this._drawSocket(sx, sy, s.type, this._isHoverSocket(node, i, false), state);
      ctx.fillStyle = this.theme.nodeTextDim; ctx.textAlign = "left";
      ctx.fillText(s.name, x + 12, sy);
    }
    for (let i = 0; i < node.outputs.length; i++) {
      const s = node.outputs[i], [sx, sy] = this.socketPos(node, i, true);
      const cand = { node, slot: i, isOutput: true };
      const state = pend ? (this._canConnect(pend, cand) ? "ok" : "dim") : "normal";
      this._drawSocket(sx, sy, s.type, this._isHoverSocket(node, i, true), state);
      ctx.fillStyle = this.theme.nodeTextDim; ctx.textAlign = "right";
      ctx.fillText(s.name, x + w - 12, sy);
    }
    // optional custom body
    if (node.def && node.def.onDrawBody) {
      const bodyY = y + TITLE_H + NODE_PAD_Y + Math.max(SOCKET_GAP, Math.max(node.inputs.length, node.outputs.length) * SOCKET_GAP);
      node.def.onDrawBody(node, ctx, { x: x + 8, y: bodyY, w: w - 16, h: h - (bodyY - y) - NODE_PAD_Y });
    }
  }
  _drawSocket(x, y, type, hover, state) {
    const ctx = this.ctx;
    const dim = state === "dim";
    const ok  = state === "ok";
    const typeColor = this.theme.socketType[type] || this.theme.socketType["*"];
    // outer glow ring for ok (compatible target)
    if (ok) {
      ctx.strokeStyle = this.theme.socketOk; ctx.lineWidth = 2;
      ctx.beginPath(); ctx.arc(x, y, SOCKET_R + 4, 0, Math.PI * 2); ctx.stroke();
    }
    ctx.fillStyle = dim ? this.theme.socketDim : typeColor;
    ctx.beginPath(); ctx.arc(x, y, SOCKET_R + (hover ? 2 : 0), 0, Math.PI * 2); ctx.fill();
    ctx.strokeStyle = this.theme.socketStroke; ctx.lineWidth = 1; ctx.stroke();
  }
  _isHoverSocket(node, slot, isOutput) {
    const h = this.hoverSocket; return h && h.node === node && h.slot === slot && h.isOutput === isOutput;
  }
  _drawConnection(c) {
    const src = this.graph.getNode(c.srcId), dst = this.graph.getNode(c.dstId);
    if (!src || !dst) return;
    const [x1, y1] = this.socketPos(src, c.srcSlot, true);
    const [x2, y2] = this.socketPos(dst, c.dstSlot, false);
    const type = (src.outputs[c.srcSlot] && src.outputs[c.srcSlot].type) || "*";
    this._drawBezier(x1, y1, x2, y2, type);
  }
  _drawPendingWire() {
    const p = this._pendingWire, from = p.from;
    const [fx, fy] = this.socketPos(from.node, from.slot, from.isOutput);
    const [tx, ty] = [this._lastMouse.gx, this._lastMouse.gy];
    const slot = from.isOutput ? from.node.outputs[from.slot] : from.node.inputs[from.slot];
    const type = slot && slot.type || "*";
    // reject-colour if currently hovering over an incompatible socket
    const hs = this.hoverSocket;
    const reject = hs && !this._canConnect(from, hs);
    if (reject) {
      const ctx = this.ctx, dx = Math.max(60, Math.abs(tx - fx) * 0.5);
      ctx.strokeStyle = this.theme.wireReject;
      ctx.setLineDash([6, 4]);
      ctx.lineWidth = 2 / Math.max(0.5, this.zoom * 0.5);
      ctx.beginPath(); ctx.moveTo(fx, fy);
      const [x1, y1, x2, y2] = from.isOutput ? [fx, fy, tx, ty] : [tx, ty, fx, fy];
      ctx.bezierCurveTo(x1 + dx, y1, x2 - dx, y2, x2, y2);
      ctx.stroke(); ctx.setLineDash([]);
      return;
    }
    if (from.isOutput) this._drawBezier(fx, fy, tx, ty, type, true);
    else               this._drawBezier(tx, ty, fx, fy, type, true);
  }
  _drawSocketTooltip() {
    if (!this.hoverSocket) return;
    const { node, slot, isOutput } = this.hoverSocket;
    const sdef = isOutput ? node.outputs[slot] : node.inputs[slot];
    if (!sdef) return;
    const [gx, gy] = this.socketPos(node, slot, isOutput);
    const [sx, sy] = this.graphToScreen(gx, gy);
    const ctx = this.ctx;
    ctx.save();
    ctx.setTransform(this._dpr, 0, 0, this._dpr, 0, 0);
    const label = `${sdef.name} : ${sdef.type}  (${isOutput ? "output" : "input"})`;
    ctx.font = "11px system-ui, sans-serif"; ctx.textBaseline = "middle";
    const padX = 6, padY = 4, textW = ctx.measureText(label).width;
    const bw = textW + padX * 2, bh = 18;
    let tx = sx + (isOutput ? 10 : -bw - 10), ty = sy - bh / 2;
    // keep on-screen
    const maxW = this.canvas.width / this._dpr;
    if (tx + bw > maxW - 4) tx = maxW - bw - 4;
    if (tx < 4) tx = 4;
    if (ty < 4) ty = 4;
    ctx.fillStyle = this.theme.tooltipBg; ctx.strokeStyle = this.theme.tooltipBorder; ctx.lineWidth = 1;
    ctx.fillRect(tx, ty, bw, bh); ctx.strokeRect(tx + 0.5, ty + 0.5, bw, bh);
    ctx.fillStyle = this.theme.tooltipFg;
    ctx.fillText(label, tx + padX, ty + bh / 2);
    ctx.restore();
  }
  _drawBezier(x1, y1, x2, y2, type, active) {
    const ctx = this.ctx, dx = Math.max(60, Math.abs(x2 - x1) * 0.5);
    ctx.strokeStyle = active ? this.theme.wireActive : (this.theme.socketType[type] || this.theme.wire);
    ctx.lineWidth = 2 / Math.max(0.5, this.zoom * 0.5);
    ctx.beginPath(); ctx.moveTo(x1, y1);
    ctx.bezierCurveTo(x1 + dx, y1, x2 - dx, y2, x2, y2);
    ctx.stroke();
  }
  _drawRubberband() {
    const ctx = this.ctx, r = this._rubberband;
    const [x1, y1] = this.graphToScreen(r.x0, r.y0);
    const [x2, y2] = this.graphToScreen(r.x1, r.y1);
    const x = Math.min(x1, x2), y = Math.min(y1, y2), w = Math.abs(x2 - x1), h = Math.abs(y2 - y1);
    ctx.save();
    ctx.setTransform(this._dpr, 0, 0, this._dpr, 0, 0);
    ctx.fillStyle = this.theme.rubberband; ctx.fillRect(x, y, w, h);
    ctx.strokeStyle = this.theme.rubberbandBorder; ctx.lineWidth = 1; ctx.strokeRect(x + 0.5, y + 0.5, w, h);
    ctx.restore();
  }
  _roundRect(x, y, w, h, r, topOnly) {
    const ctx = this.ctx;
    ctx.beginPath();
    ctx.moveTo(x + r, y);
    ctx.lineTo(x + w - r, y); ctx.quadraticCurveTo(x + w, y, x + w, y + r);
    if (topOnly) { ctx.lineTo(x + w, y + h); ctx.lineTo(x, y + h); }
    else { ctx.lineTo(x + w, y + h - r); ctx.quadraticCurveTo(x + w, y + h, x + w - r, y + h);
           ctx.lineTo(x + r, y + h); ctx.quadraticCurveTo(x, y + h, x, y + h - r); }
    ctx.lineTo(x, y + r); ctx.quadraticCurveTo(x, y, x + r, y);
    ctx.closePath();
  }

  // ====================================================================== hit testing
  nodeAt(gx, gy) {
    const nodes = this.graph.allNodes();
    for (let i = nodes.length - 1; i >= 0; i--) {
      const n = nodes[i], [x, y] = n.pos, [w, h] = n.size;
      if (gx >= x && gx <= x + w && gy >= y && gy <= y + h) return n;
    }
    return null;
  }
  socketAt(gx, gy, tol) {
    const t = tol || SOCKET_R + 4;
    for (const n of this.graph.allNodes()) {
      for (let i = 0; i < n.inputs.length; i++) {
        const [sx, sy] = this.socketPos(n, i, false);
        if ((gx - sx) ** 2 + (gy - sy) ** 2 <= t * t) return { node: n, slot: i, isOutput: false };
      }
      for (let i = 0; i < n.outputs.length; i++) {
        const [sx, sy] = this.socketPos(n, i, true);
        if ((gx - sx) ** 2 + (gy - sy) ** 2 <= t * t) return { node: n, slot: i, isOutput: true };
      }
    }
    return null;
  }

  // ====================================================================== interaction
  _attach() {
    const c = this.canvas;
    c.addEventListener("mousedown",  e => this._onMouseDown(e));
    c.addEventListener("mousemove",  e => this._onMouseMove(e));
    addEventListener("mouseup",      e => this._onMouseUp(e));
    c.addEventListener("wheel",      e => this._onWheel(e), { passive: false });
    c.addEventListener("dblclick",   e => this._onDblClick(e));
    c.addEventListener("contextmenu", e => { e.preventDefault(); this._onContextMenu(e); });
    addEventListener("keydown",      e => this._onKeyDown(e));
    addEventListener("keyup",        e => this._onKeyUp(e));
    addEventListener("resize",       () => this.resize());
  }
  _screenPos(e) {
    const r = this.canvas.getBoundingClientRect();
    return [e.clientX - r.left, e.clientY - r.top];
  }
  _onMouseDown(e) {
    const [sx, sy] = this._screenPos(e); const [gx, gy] = this.screenToGraph(sx, sy);
    this.mouse.sx = sx; this.mouse.sy = sy; this.mouse.gx = gx; this.mouse.gy = gy;
    this._lastMouse.gx = gx; this._lastMouse.gy = gy;
    this._moved = false;
    this.canvas.focus && this.canvas.focus();

    // pan: middle mouse or Space+left
    if (e.button === 1 || (e.button === 0 && this._spaceDown)) {
      this.state = "pan"; this._panStart = { x: this.pan.x, y: this.pan.y, sx, sy };
      e.preventDefault(); return;
    }
    // right-click: emit event
    if (e.button === 2) return; // handled by contextmenu
    if (e.button !== 0) return;

    const sock = this.socketAt(gx, gy);
    if (sock) {
      // dragging from a socket starts a wire. If starting from an input that already has a connection, pick up the wire.
      if (!sock.isOutput && sock.node.inputs[sock.slot].connection) {
        const existing = sock.node.inputs[sock.slot].connection;
        const srcNode = this.graph.getNode(existing.srcId);
        this.graph.disconnect(existing);
        this._pendingWire = { from: { node: srcNode, slot: existing.srcSlot, isOutput: true } };
      } else {
        this._pendingWire = { from: sock };
      }
      this.state = "drawWire";
      this.requestRender(); return;
    }
    const node = this.nodeAt(gx, gy);
    if (node) {
      if (e.shiftKey)       { this.selection.add(node); this._emitSelection(); }
      else if (!this.selection.has(node)) { this.selection.clear(); this.selection.add(node); this._emitSelection(); }
      // drag all selected
      this._dragOffsets = new Map();
      for (const n of this.selection) this._dragOffsets.set(n, [gx - n.pos[0], gy - n.pos[1]]);
      this.state = "dragNode";
      this.requestRender(); return;
    }
    // empty canvas: rubber-band unless shift+empty-click (do nothing)
    this._rubberband = { x0: gx, y0: gy, x1: gx, y1: gy };
    if (!e.shiftKey) { this.selection.clear(); this._emitSelection(); }
    this.state = "rubberband";
    this.requestRender();
  }
  _onMouseMove(e) {
    const [sx, sy] = this._screenPos(e); const [gx, gy] = this.screenToGraph(sx, sy);
    this.mouse.sx = sx; this.mouse.sy = sy; this.mouse.gx = gx; this.mouse.gy = gy;
    const dx = gx - this._lastMouse.gx, dy = gy - this._lastMouse.gy;
    this._lastMouse.gx = gx; this._lastMouse.gy = gy;
    if (Math.abs(sx - this.mouse.sx) + Math.abs(sy - this.mouse.sy) > 2) this._moved = true;
    const prevHover = this.hoverSocket, prevHoverNode = this.hoverNode;
    this.hoverSocket = this.socketAt(gx, gy);
    this.hoverNode = this.hoverSocket ? null : this.nodeAt(gx, gy);
    if (prevHover !== this.hoverSocket || prevHoverNode !== this.hoverNode) this.requestRender();
    if (this.state === "pan") {
      this.pan.x = this._panStart.x + (sx - this._panStart.sx);
      this.pan.y = this._panStart.y + (sy - this._panStart.sy);
      this.requestRender();
    } else if (this.state === "dragNode") {
      for (const n of this.selection) {
        const off = this._dragOffsets.get(n); if (!off) continue;
        n.pos[0] = gx - off[0]; n.pos[1] = gy - off[1];
      }
      this.emit("nodeMoved", [...this.selection]);
      this.requestRender();
    } else if (this.state === "drawWire") {
      this.requestRender();
    } else if (this.state === "rubberband") {
      this._rubberband.x1 = gx; this._rubberband.y1 = gy;
      this.requestRender();
    }
  }
  _onMouseUp(e) {
    if (this.state === "drawWire" && this._pendingWire) {
      const [sx, sy] = this._screenPos(e); const [gx, gy] = this.screenToGraph(sx, sy);
      const target = this.socketAt(gx, gy);
      if (target && target.isOutput !== this._pendingWire.from.isOutput) {
        // connect
        const out = this._pendingWire.from.isOutput ? this._pendingWire.from : target;
        const inn = this._pendingWire.from.isOutput ? target : this._pendingWire.from;
        this.graph.connect(out.node, out.slot, inn.node, inn.slot);
      }
      this._pendingWire = null;
    } else if (this.state === "rubberband") {
      const r = this._rubberband;
      const minX = Math.min(r.x0, r.x1), maxX = Math.max(r.x0, r.x1);
      const minY = Math.min(r.y0, r.y1), maxY = Math.max(r.y0, r.y1);
      const additive = e.shiftKey;
      if (!additive) this.selection.clear();
      for (const n of this.graph.allNodes()) {
        const [x, y] = n.pos, [w, h] = n.size;
        if (x + w >= minX && x <= maxX && y + h >= minY && y <= maxY) this.selection.add(n);
      }
      this._rubberband = null;
      this._emitSelection();
    }
    this.state = "idle";
    this.requestRender();
  }
  _onWheel(e) {
    e.preventDefault();
    const [sx, sy] = this._screenPos(e);
    const [gxBefore, gyBefore] = this.screenToGraph(sx, sy);
    const factor = e.deltaY < 0 ? 1.1 : 1 / 1.1;
    this.zoom = Math.max(this.minZoom, Math.min(this.maxZoom, this.zoom * factor));
    const [gxAfter, gyAfter] = this.screenToGraph(sx, sy);
    this.pan.x += (gxAfter - gxBefore) * this.zoom;
    this.pan.y += (gyAfter - gyBefore) * this.zoom;
    this.requestRender();
  }
  _onDblClick(e) {
    const [sx, sy] = this._screenPos(e); const [gx, gy] = this.screenToGraph(sx, sy);
    const node = this.nodeAt(gx, gy);
    if (node) this.emit("nodeDblClick", node, e);
  }
  _onContextMenu(e) {
    const [sx, sy] = this._screenPos(e); const [gx, gy] = this.screenToGraph(sx, sy);
    this.emit("contextMenu", {
      screenX: e.clientX, screenY: e.clientY, graphX: gx, graphY: gy,
      hoverNode: this.nodeAt(gx, gy),
      hoverSocket: this.socketAt(gx, gy),
      hoverWire: null,
      originalEvent: e,
    });
  }
  _onKeyDown(e) {
    if (e.key === " " && !this._isTextInput(e.target)) { this._spaceDown = true; this.canvas.style.cursor = "grab"; }
    this.emit("keyDown", e);
  }
  _onKeyUp(e) {
    if (e.key === " ") { this._spaceDown = false; this.canvas.style.cursor = ""; }
  }
  _isTextInput(t) {
    if (!t) return false;
    const tag = t.tagName;
    return tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || t.isContentEditable;
  }
  _emitSelection() {
    this.emit("selectionChanged", [...this.selection]);
    // for convenience also emit nodeSelected for the primary node (first in set)
    const primary = this.selection.size === 1 ? [...this.selection][0] : null;
    this.emit("nodeSelected", primary);
    this.requestRender();
  }
}

// ------ expose
global.NodeFlow = NodeFlow;
global.NodeFlow.Graph = Graph;
global.NodeFlow.version = "0.1.0";

})(typeof window !== "undefined" ? window : globalThis);
