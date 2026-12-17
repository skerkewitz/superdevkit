/**
 * The drawing parts the Maps view's panels share (MapLab.tsx, MapSettings.tsx): a sheet in a palette, a block,
 * a cell's look, a small preview, and the picker of a sheet's blocks.
 */
import { useCallback, useEffect, useRef, useState } from 'react';
import type { MapLook } from './api';
import type { Maps } from './MapLab';
import type { Stamp } from './maps';

export const TILE = 8;

/** The picture of a sheet in a palette, as a canvas; colour 0 is transparent, as on the SNES. */
export function useImages(maps: Maps) {
  const cache = useRef(new Map<string, { colours: string; canvas: HTMLCanvasElement }>());
  const { doc, pictures } = maps;
  return useCallback((sheet: string, paletteName: string): HTMLCanvasElement | null => {
    const p = pictures.get(sheet);
    if (!p || !doc) return null;
    const colours = doc.palettes?.[paletteName] ?? pictures.get(paletteName)?.colours ?? p.colours;
    const key = `${sheet}/${paletteName}`, text = colours?.join() ?? '';
    const old = cache.current.get(key);
    if (old && old.colours === text && old.canvas.width === p.width && old.canvas.height === p.height) return old.canvas;
    const canvas = document.createElement('canvas');
    canvas.width = p.width;
    canvas.height = p.height;
    const g = canvas.getContext('2d');
    if (!g) return null;
    const image = g.createImageData(p.width, p.height);
    if (p.indices && colours) {
      const rgb = colours.map((c) => parseInt(c.slice(1), 16));
      p.indices.forEach((n, i) => {
        const c = rgb[n] ?? 0;
        image.data.set([c >> 16, (c >> 8) & 255, c & 255, n === 0 ? 0 : 255], i * 4);
      });
    } else if (p.rgba) {
      image.data.set(p.rgba);
    }
    g.putImageData(image, 0, 0);
    cache.current.set(key, { colours: text, canvas });
    return canvas;
    // (a new map of pictures or a new document makes new images: their colours may have changed)
  }, [doc, pictures]);
}

/** Draws block `block` of sheet `s`, a cell large, at (px, py), mirrored left to right, top to bottom or both. */
export function drawBlock(g: CanvasRenderingContext2D, s: HTMLCanvasElement, block: number, px: number, py: number, cell: number, mx = false, my = false) {
  const across = Math.floor(s.width / cell);
  if (across === 0) return;
  const sx = (block % across) * cell, sy = Math.floor(block / across) * cell;
  g.save();
  g.translate(px + (mx ? cell : 0), py + (my ? cell : 0));
  g.scale(mx ? -1 : 1, my ? -1 : 1);
  g.drawImage(s, sx, sy, cell, cell, 0, 0, cell, cell);
  g.restore();
}

/** Draws a look at (px, py): the backdrop (or nothing, for the level over the layer behind), then its block or tiles. */
export function drawLook(g: CanvasRenderingContext2D, look: MapLook | undefined, px: number, py: number, cell: number, backdrop: string | null,
  image: (sheet: string) => HTMLCanvasElement | null) {
  if (backdrop === null) g.clearRect(px, py, cell, cell);
  else {
    g.fillStyle = backdrop;
    g.fillRect(px, py, cell, cell);
  }
  if (!look || look.sheet === null) return;
  const s = image(look.sheet);
  if (!s) return;
  if (look.block !== null) {
    drawBlock(g, s, look.block, px, py, cell, look.x, look.y);
    return;
  }
  const n = cell / TILE, across = Math.floor(s.width / TILE);
  look.tiles?.forEach((t, i) => {
    if (t === null || across === 0) return;
    g.drawImage(s, (t % across) * TILE, Math.floor(t / across) * TILE, TILE, TILE, px + (i % n) * TILE, py + Math.floor(i / n) * TILE, TILE, TILE);
  });
}


/** A small canvas with a picture drawn by `draw`, as the lists show kinds and types. */
export function Preview({ size, draw }: { size: number; draw: (g: CanvasRenderingContext2D) => void }) {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const g = ref.current?.getContext('2d');
    if (!g) return;
    g.clearRect(0, 0, size, size);
    draw(g);
  }, [size, draw]);
  return <canvas ref={ref} className="map-kind-look" width={size} height={size} />;
}


/**
 * A sheet's blocks to choose from: a click chooses one, dragging several, which are painted as one stamp. With
 * `marks`, those are shown instead of the stamp (the blocks of a rule); Shift or Ctrl with the click adds a block.
 * `cell` is the size of a block: 8 picks the sheet's 8 x 8 tiles.
 */
export function SheetPicker({ sheet, cell, stamp, onStamp, marks, single }: {
  sheet: HTMLCanvasElement | null; cell: number; stamp: Stamp | null; onStamp: (s: Stamp, add: boolean) => void;
  marks?: Stamp[]; single?: boolean;
}) {
  const ref = useRef<HTMLCanvasElement>(null);
  const [from, setFrom] = useState<{ x: number; y: number } | null>(null);
  const [area, setArea] = useState<Stamp | null>(null);
  const add = useRef(false);
  const shown = area ? [area] : marks ?? (stamp ? [stamp] : []);
  const w = sheet?.width ?? cell, h = sheet?.height ?? cell;
  const scale = Math.max(1, Math.floor((196 * 2) / w) / 2);
  useEffect(() => {
    const g = ref.current?.getContext('2d');
    if (!g) return;
    g.clearRect(0, 0, w, h);
    if (sheet) g.drawImage(sheet, 0, 0);
    g.strokeStyle = '#fff';
    g.lineWidth = 1;
    for (const m of shown) g.strokeRect(m.x * cell + 0.5, m.y * cell + 0.5, m.w * cell - 1, m.h * cell - 1);
  }, [sheet, w, h, cell, shown]);
  const blockOf = (e: React.PointerEvent) => {
    const r = ref.current!.getBoundingClientRect();
    return {
      x: Math.max(0, Math.min(Math.floor(w / cell) - 1, Math.floor((e.clientX - r.left) / scale / cell))),
      y: Math.max(0, Math.min(Math.floor(h / cell) - 1, Math.floor((e.clientY - r.top) / scale / cell))),
    };
  };
  const areaOf = (a: { x: number; y: number }, b: { x: number; y: number }): Stamp =>
    (single ? { x: b.x, y: b.y, w: 1, h: 1 } : { x: Math.min(a.x, b.x), y: Math.min(a.y, b.y), w: Math.abs(a.x - b.x) + 1, h: Math.abs(a.y - b.y) + 1 });
  return (
    <canvas ref={ref} className="map-sheet" width={w} height={h} style={{ width: w * scale, height: h * scale }} aria-label="The blocks"
      onPointerDown={(e) => {
        const b = blockOf(e);
        add.current = e.shiftKey || e.ctrlKey || e.metaKey;
        e.currentTarget.setPointerCapture(e.pointerId);
        setFrom(b);
        setArea(areaOf(b, b));
      }}
      onPointerMove={(e) => { if (from) setArea(areaOf(from, blockOf(e))); }}
      onPointerUp={() => {
        if (area) onStamp(area, add.current);
        setFrom(null);
        setArea(null);
      }} />
  );
}

/** A kind's look in the list. */
export function KindPreview({ look, cell, backdrop, image, palette }: {
  look: MapLook | undefined; cell: number; backdrop: string;
  image: (sheet: string, palette: string) => HTMLCanvasElement | null; palette: (look: MapLook) => string;
}) {
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const g = ref.current?.getContext('2d');
    if (g) drawLook(g, look, 0, 0, cell, backdrop, (sheet) => image(sheet, look ? palette(look) : sheet));
  }, [look, cell, backdrop, image, palette]);
  return <canvas ref={ref} className="map-kind-look" width={cell} height={cell} />;
}

