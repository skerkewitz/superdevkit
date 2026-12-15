// The tests of tools/map_lab.html in a real browser (Chromium, headless), on the level files of
// examples/catchme, examples/steinschlag and examples/ertuep: opening, painting, undoing and saving. README.md in this folder says how to
// run them.
//
// "Open game folder" gets a stand-in for the File System Access API (window.__files, path to
// base64); the fallback of other browsers opens the real folder through Playwright's file chooser.
const { test, expect } = require("@playwright/test");
const fs = require("fs");
const os = require("os");
const path = require("path");
const { execFileSync } = require("child_process");

const ROOT = path.resolve(__dirname, "../..");
const LAB = "file://" + path.join(ROOT, "tools/map_lab.html");
const CLI = path.join(ROOT, "build/install/superdevkit/bin/superdevkit");
const GAME = path.join(ROOT, "examples/catchme");
const MAP = "assets/maze.map.json", SHEET = "assets/maze_gfx.png";
const mapText = fs.readFileSync(path.join(GAME, MAP), "utf8");
const sheet = fs.readFileSync(path.join(GAME, SHEET));

let crashes = [];
test.afterEach(() => { expect(crashes).toEqual([]); });
test.beforeEach(async ({ page }) => {
  crashes = [];
  page.on("pageerror", e => crashes.push(e.stack));
  await page.addInitScript(() => {
    const bytes = s => Uint8Array.from(atob(s), c => c.charCodeAt(0));
    const disk = () => new Promise(done => setTimeout(done, window.__disk || 0));   // how slow it is, in ms
    const missing = () => new DOMException("not found", "NotFoundError");
    const file = p => ({
      kind: "file",
      getFile: async () => { await disk(); return new File([bytes(window.__files[p])], p, { lastModified: window.__changed?.[p] || 1 }); },
      createWritable: async () => {
        const parts = [];
        return { write: async t => { parts.push(t); }, close: async () => {
          await disk();
          window.__files[p] = btoa([...new Uint8Array(await new Blob(parts).arrayBuffer())].map(b => String.fromCharCode(b)).join(""));
        } };
      },
    });
    const folder = prefix => ({
      kind: "directory", name: "catchme",
      entries: async function* () {
        const seen = new Set();
        for (const p of Object.keys(window.__files).filter(p => p.startsWith(prefix))) {
          const [name, ...rest] = p.slice(prefix.length).split("/");
          if (seen.has(name)) continue;
          seen.add(name);
          yield [name, rest.length ? folder(prefix + name + "/") : file(p)];
        }
      },
      getDirectoryHandle: async name => folder(prefix + name + "/"),
      getFileHandle: async (name, o) => { if (!(prefix + name in window.__files) && !o?.create) throw missing(); return file(prefix + name); },
    });
    window.showDirectoryPicker = async () => folder("");
  });
  await page.goto(LAB);
  // The page names the file before it has read it and its pictures: the tests wait for the end.
  await page.evaluate(ms => {
    window.__disk = ms; window.__opened = 0;
    const read = openFile;
    openFile = async p => { await read(p); window.__opened++; };
  }, +(process.env.SLOW_DISK || 0));
});

/* Does what opens a file, and waits until it is read, shown or refused. */
async function opening(page, action) {
  const before = await page.evaluate(() => window.__opened);
  await action();
  await page.waitForFunction(n => window.__opened > n, before);
}

async function open(page, files = {}) {
  const all = { "superdevkit.toml": "", [MAP]: mapText, ...files };
  for (const p of Object.values(JSON.parse(mapText).sheets)) all[p] ??= fs.readFileSync(path.join(GAME, p));
  await page.evaluate(f => { window.__files = f; },
    Object.fromEntries(Object.entries(all).map(([p, d]) => [p, Buffer.from(d).toString("base64")])));
  await opening(page, () => page.click("#open"));
  await expect(page.locator("#folder")).toContainText("catchme/");
}
const saved = (page, p = MAP) => page.evaluate(p => atob(window.__files[p]), p);
const rows = page => page.evaluate(() => doc.levels[level].rows);
const kind = (page, name) => page.locator("#kinds button", { hasText: name });
const errors = page => page.locator("#errors li").allTextContents();

/* The middle of a cell on the screen, at zoom 3. */
async function at(page, x, y) {
  const b = await page.locator("#map").boundingBox();
  return [b.x + (x + 0.5) * 48, b.y + (y + 0.5) * 48];
}
async function click(page, x, y, button = "left") { await page.mouse.click(...await at(page, x, y), { button }); }

/* Is the 8 x 8 tile at (tx, ty) of the map drawn as tile n of the sheet, on the backdrop? */
const shows = (page, tx, ty, n) => page.evaluate(async ([tx, ty, n]) => {
  const want = new OffscreenCanvas(8, 8).getContext("2d");
  want.fillStyle = "#0e0c22"; want.fillRect(0, 0, 8, 8);
  want.drawImage(sheets.maze, n % 16 * 8, (n >> 4) * 8, 8, 8, 0, 0, 8, 8);
  const a = want.getImageData(0, 0, 8, 8).data;
  const b = document.getElementById("map").getContext("2d").getImageData(tx * 8, ty * 8, 8, 8).data;
  return a.every((v, i) => v === b[i]);
}, [tx, ty, n]);

test("every tile is the one maze.c chooses", async ({ page }) => {
  await open(page);
  expect(await errors(page)).toEqual([]);
  const r = await rows(page);
  const wall = (tx, ty) => r[ty >> 1]?.[tx >> 1] === "#";
  const four = { ".": [17, 0, 0, 0], "o": [20, 21, 22, 23], "-": [18, 18, 0, 0], "H": [0, 0, 0, 0] };
  for (let ty = 0; ty < 26; ty++) {
    for (let tx = 0; tx < 32; tx++) {
      const tile = wall(tx, ty)
        ? 1 + wall(tx, ty - 1) + 2 * wall(tx + 1, ty) + 4 * wall(tx, ty + 1) + 8 * wall(tx - 1, ty)
        : four[r[ty >> 1][tx >> 1]][(ty & 1) * 2 + (tx & 1)];
      expect(await shows(page, tx, ty, tile), `tile ${tx}, ${ty}`).toBe(true);
    }
  }
});

test("painting a wall changes the walls around it", async ({ page }) => {
  await open(page);
  expect(await shows(page, 2, 2, 20)).toBe(true);              // a chili
  await kind(page, "wall").click();
  await click(page, 1, 1);
  expect((await rows(page))[1]).toBe("##.....##.....o#");
  expect(await shows(page, 2, 2, 1 + 15)).toBe(true);          // walls on all sides of this tile
  expect(await shows(page, 1, 2, 1 + 15)).toBe(true);          // and the left neighbour has one on its right
  await expect(kind(page, "chili").locator(".count")).toHaveText("3");
});

test("a quick stroke has no holes and is one undo", async ({ page }) => {
  await open(page);
  await page.keyboard.press("4");                              // the chili
  await page.mouse.move(...await at(page, 1, 3));
  await page.mouse.down();
  await page.mouse.move(...await at(page, 14, 3));
  await page.mouse.up();
  expect((await rows(page))[3]).toBe("#oooooooooooooo#");
  await page.keyboard.press("Control+z");
  expect((await rows(page))[3]).toBe("#..............#");
  expect(await shows(page, 2, 6, 17)).toBe(true);
  await page.keyboard.press("Control+Shift+Z");
  expect((await rows(page))[3]).toBe("#oooooooooooooo#");
});

test("the right button erases, the middle one takes the kind", async ({ page }) => {
  await open(page);
  await click(page, 1, 3, "right");
  expect((await rows(page))[3]).toBe("# .............#");
  await click(page, 7, 6, "middle");
  await expect(kind(page, "house")).toHaveAttribute("aria-pressed", "true");
});

test("fill stays within its area and is one undo", async ({ page }) => {
  await open(page);
  await page.keyboard.press("f");
  await kind(page, "door").click();
  await click(page, 7, 6);                                     // the house: two cells
  expect((await rows(page))[6]).toBe("......#--#......");
  expect((await rows(page)).join("").split("-").length - 1).toBe(4);
  await click(page, 7, 6);                                     // the same kind again: nothing to do
  await page.click("#undo");
  expect((await rows(page))[6]).toBe("......#HH#......");
  await expect(page.locator("#undo")).toBeDisabled();
});

test("saving changes only the painted row, and keeps keys the page does not know", async ({ page }) => {
  const doc = JSON.parse(mapText);
  doc.levels[0].music = { track: "chase", "from": [3, 4] };
  await open(page, { [MAP]: JSON.stringify(doc) });
  await click(page, 1, 3, "right");
  await page.keyboard.press("Control+s");
  await expect(page.locator("#save")).toBeDisabled();
  expect(JSON.parse(await saved(page)).levels[0].music).toEqual(doc.levels[0].music);

  await open(page);
  await click(page, 1, 3, "right");
  await page.click("#save");
  await expect(page.locator("#folder")).toContainText("saved at");
  expect(await saved(page)).toBe(mapText.replace('"#..............#"', '"# .............#"'));
});

test("what is unsaved follows undo and redo", async ({ page }) => {
  await open(page);
  const save = page.locator("#save");
  await expect(save).toBeDisabled();
  await click(page, 1, 3, "right");
  await page.click("#save");
  await expect(save).toBeDisabled();
  await page.click("#undo");
  await expect(save).toBeEnabled();
  await page.click("#redo");
  await expect(save).toBeDisabled();
  await page.click("#undo");
  await click(page, 2, 3, "right");                            // the saved state is gone for good
  await page.click("#undo");
  await expect(save).toBeEnabled();
  await page.click("#save");
  await expect(save).toBeDisabled();                           // the file is written
  expect(await saved(page)).toBe(mapText);
});

test("saving twice while the disk is slow writes once and asks nothing", async ({ page }) => {
  await open(page);
  await page.evaluate(() => {
    const write = project.write;
    window.__writes = 0;
    project.write = async (p, text) => {
      window.__writes++;
      await write(p, text);
      await new Promise(done => { window.__finish = done; });
    };
  });
  const asked = [];
  page.on("dialog", d => { asked.push(d.message()); d.dismiss(); });
  await click(page, 1, 3, "right");
  await page.keyboard.press("Control+s");
  await page.waitForFunction(() => window.__finish);
  await page.keyboard.press("Control+s");
  await page.waitForTimeout(100);                              // time for a second save to go wrong
  await page.evaluate(() => window.__finish());
  await expect(page.locator("#save")).toBeDisabled();
  expect(asked).toEqual([]);
  expect(await page.evaluate(() => window.__writes)).toBe(1);
});

test("a file changed on disk is overwritten only after asking", async ({ page }) => {
  await open(page);
  await click(page, 1, 3, "right");
  const other = mapText.replace('"name": "maze"', '"name": "changed"');
  expect(other).not.toBe(mapText);
  await page.evaluate(([p, t]) => { window.__files[p] = btoa(t); }, [MAP, other]);
  const asked = page.waitForEvent("dialog");
  const pressed = page.click("#save");
  await (await asked).dismiss();
  await pressed;
  await page.waitForFunction(() => !saving);
  expect(await saved(page)).toBe(other);
  await expect(page.locator("#save")).toBeEnabled();
  page.once("dialog", d => d.accept());
  await page.click("#save");
  await expect(page.locator("#save")).toBeDisabled();
  expect((await rows(page))[3]).toBe("# .............#");
  expect(await saved(page)).toContain('"# .............#"');
});

test("several files and levels: each keeps its changes or asks", async ({ page }) => {
  const doc = JSON.parse(mapText);
  doc.levels.push({ name: "small", rows: ["###", "#.#", "###"] });
  await open(page, { "assets/a.map.json": JSON.stringify(doc), "build/b.map.json": "{}" });
  await expect(page.locator("#file option")).toHaveText(["assets/a.map.json", MAP]);
  await page.selectOption("#level", { label: "small" });
  await click(page, 1, 1, "right");
  await page.selectOption("#level", { label: "maze" });
  await page.keyboard.press("Control+z");                      // goes to the level it undoes
  await expect(page.locator("#level")).toHaveValue("1");
  expect(await rows(page)).toEqual(["###", "#.#", "###"]);
  await page.keyboard.press("Control+y");
  page.once("dialog", d => d.dismiss());
  await page.selectOption("#file", MAP);
  await expect(page.locator("#file")).toHaveValue("assets/a.map.json");
  expect(await rows(page)).toEqual(["###", "# #", "###"]);
  page.once("dialog", d => d.accept());
  await opening(page, () => page.selectOption("#file", MAP));
  await expect(page.locator("#folder")).toContainText(MAP);
  await expect(page.locator("#save")).toBeDisabled();
});

test("a file with mistakes is refused, and says where", async ({ page }) => {
  const broken = f => { const d = JSON.parse(mapText); f(d); return { [MAP]: JSON.stringify(d) }; };
  const cases = [
    [d => { d.levels[0].rows[2] = "#.#"; }, "level maze, row 3: 3 cells, the first row has 16"],
    [d => { d.levels[0].rows[2] = "#.##.#.##.#.##.?"; }, "level maze, row 3: no kind has the character '?'"],
    [d => { d.kinds[2].char = "#"; }, "kind crumb: the character '#' is taken"],
    [d => { d.kinds[2].tiles = [17]; }, "kind crumb: \"tiles\" needs 4 entries"],
    [d => { d.kinds[2].tiles[0] = 160; }, "kind crumb: a tile is not in the sheet, which has 160"],
    [d => { d.kinds[1].edges = 150; }, "kind wall: \"edges\" needs 16 tiles of the sheet, which has 160"],
    [d => { d.map_lab = 2; }, "\"map_lab\" is 2, this page knows version 1"],
    [d => { d.sheets.maze = "assets/gone.png"; }, "sheet maze (assets/gone.png): not in the folder"],
  ];
  for (const [f, message] of cases) {
    await open(page, broken(f));
    expect(await errors(page)).toContain(message);
    await expect(page.locator("#stage")).toBeHidden();
  }
  await open(page, { [MAP]: "{" });
  await expect(page.locator("#errors")).toContainText(MAP + " cannot be read");
  await open(page);
  await expect(page.locator("#stage")).toBeVisible();
  expect(await errors(page)).toEqual([]);
});

test("a browser that cannot write into a folder downloads the file", async ({ page }) => {
  await page.evaluate(() => { window.showDirectoryPicker = undefined; });
  const [chooser] = await Promise.all([page.waitForEvent("filechooser"), page.click("#open")]);
  await opening(page, () => chooser.setFiles(GAME));           // the real folder
  await expect(page.locator("#folder")).toContainText("catchme/" + MAP);
  expect(await errors(page)).toEqual([]);
  await click(page, 1, 3, "right");
  const [download] = await Promise.all([page.waitForEvent("download"), page.click("#save")]);
  expect(download.suggestedFilename()).toBe("maze.map.json");
  expect(fs.readFileSync(await download.path(), "utf8")).toBe(mapText.replace('"#..............#"', '"# .............#"'));
});

/* ---- Steinschlag: several levels, kinds there is one of, numbers per level ---- */

const CAVES_DIR = path.join(ROOT, "examples/steinschlag"), CAVES = "assets/caves.map.json";
const cavesText = fs.readFileSync(path.join(CAVES_DIR, CAVES), "utf8");
async function openCaves(page, text = cavesText) {
  const files = { [CAVES]: text };
  for (const n of ["cave_a", "cave_b", "cave_c", "miner"]) files[`assets/${n}_gfx.png`] = fs.readFileSync(path.join(CAVES_DIR, `assets/${n}_gfx.png`));
  await page.evaluate(f => { window.__files = f; },
    Object.fromEntries(Object.entries(files).map(([p, d]) => [p, Buffer.from(d).toString("base64")])));
  await opening(page, () => page.click("#open"));
}
const where = async (page, c) => (await rows(page)).flatMap((r, y) => [...r].flatMap((k, x) => k === c ? [[x, y]] : []));

test("the miner moves: painting or dragging it leaves one, and one undo brings it back", async ({ page }) => {
  await openCaves(page);
  expect(await errors(page)).toEqual([]);
  const before = await rows(page);
  expect(await where(page, "M")).toEqual([[3, 2]]);
  await kind(page, "miner").click();
  await page.mouse.move(...await at(page, 2, 4));
  await page.mouse.down();
  await page.mouse.move(...await at(page, 12, 4));
  await page.mouse.up();
  expect(await where(page, "M")).toEqual([[12, 4]]);
  const after = await rows(page);
  expect(after[2]).toBe(before[2].replace("M", " "));          // space where it was
  expect(after[4].replace("M", before[4][12])).toBe(before[4]);   // and no trail
  await page.click("#undo");
  expect(await rows(page)).toEqual(before);
  await page.click("#fill");                                    // filling with it moves it, too
  await click(page, 5, 1);
  expect(await where(page, "M")).toEqual([[5, 1]]);
});

test("a level without its miner is marked", async ({ page }) => {
  await openCaves(page);
  const count = kind(page, "miner").locator(".count");
  await expect(count).not.toHaveClass(/wrong/);
  await click(page, 3, 2, "right");
  await expect(count).toHaveText("0");
  await expect(count).toHaveClass(/wrong/);
  await page.click("#undo");
  await expect(count).not.toHaveClass(/wrong/);
});

test("the numbers belong to their level, with undo, and are saved", async ({ page }) => {
  await openCaves(page);
  const gems = page.getByLabel("gems needed"), seconds = page.getByLabel("seconds");
  await expect(gems).toHaveValue("10");
  await gems.fill("12");
  await page.click("#save");                                   // straight from the field
  await page.waitForFunction(() => !saving);
  await expect(page.locator("#save")).toBeDisabled();
  expect(await saved(page, CAVES)).toBe(cavesText.replace('"gems needed": 10', '"gems needed": 12'));
  await page.selectOption("#level", { label: "cave 3" });
  await expect(gems).toHaveValue("18");
  await seconds.fill("200");
  await seconds.press("Control+s");
  await page.waitForFunction(() => !isDirty());
  expect(JSON.parse(await saved(page, CAVES)).levels.map(l => l.values.seconds)).toEqual([150, 150, 200]);
  await page.click("#undo");
  await expect(seconds).toHaveValue("180");
  await page.click("#undo");                                   // goes back to cave 1
  await expect(page.locator("#level")).toHaveValue("0");
  await expect(gems).toHaveValue("10");
});

test("a number out of range is not taken", async ({ page }) => {
  await openCaves(page);
  const seconds = page.getByLabel("seconds");
  for (const bad of ["0", "256", "1.5", ""]) {
    await seconds.fill(bad);
    await seconds.press("Enter");
    await expect(seconds).toHaveValue("150");
    await expect(page.locator("#status")).toHaveText("seconds has to be a whole number from 1 to 255.");
  }
  await expect(page.locator("#undo")).toBeDisabled();
  await expect(page.locator("#save")).toBeDisabled();
  const doc = JSON.parse(cavesText);
  doc.levels[1].values.seconds = 300;
  await openCaves(page, JSON.stringify(doc));
  expect(await errors(page)).toEqual(["level cave 2: seconds has to be a number from 1 to 255"]);
});

/* ---- Er-Tüp: blocks with a top, middle and bottom, the wall behind, objects with fields ---- */

const ERTUEP = path.join(ROOT, "examples/ertuep");
const stageFile = n => `assets/stage${n}.map.json`;
const stageText = n => fs.readFileSync(path.join(ERTUEP, stageFile(n)), "utf8");
async function openStage(page, n, text = stageText(n)) {
  const files = { [stageFile(n)]: text };
  for (const p of Object.values(JSON.parse(stageText(n)).sheets)) files[p] = fs.readFileSync(path.join(ERTUEP, p));
  await page.evaluate(f => { window.__files = f; },
    Object.fromEntries(Object.entries(files).map(([p, d]) => [p, Buffer.from(d).toString("base64")])));
  await opening(page, () => page.click("#open"));
  expect(await errors(page)).toEqual([]);
}
const list = (page, type) => page.evaluate(t => doc.levels[level].objects.filter(o => o.type === t), type);
const layerOf = (page, name) => page.locator(`#layers [data-layer=${name}]`);
async function tool(page, type) { await layerOf(page, "objects").click(); await page.locator(`#types [data-type=${type}]`).click(); }
const scrollTo = (page, x) => page.evaluate(x => { document.getElementById("view").scrollLeft = x * 3; }, x);

test("a block gets its top, middle and bottom, and goes on beyond the level's edge", async ({ page }) => {
  await openStage(page, 1);
  /* which block of the bar room's sheet is at cell (x, y) */
  const block = (x, y) => page.evaluate(([x, y]) => {
    const g = new OffscreenCanvas(16, 16).getContext("2d");
    const b = document.getElementById("map").getContext("2d").getImageData(x * 16, y * 16, 16, 16).data;
    for (let k = 0; k < 32; k++) {
      g.clearRect(0, 0, 16, 16);
      g.drawImage(sheets.stage_bar, k % 8 * 16, (k >> 3) * 16, 16, 16, 0, 0, 16, 16);
      if (g.getImageData(0, 0, 16, 16).data.every((v, i) => v === b[i])) return k;
    }
    return -1;
  }, [x, y]);
  expect([await block(16, 9), await block(16, 10), await block(16, 11)]).toEqual([4, 5, 6]);   // the bar
  expect([await block(0, 12), await block(0, 13)]).toEqual([1, 2]);   // the floor: its last row is a middle
  expect([await block(0, 0), await block(0, 1)]).toEqual([2, 3]);     // the ceiling: its first row, too
  await click(page, 16, 11, "right");
  expect([await block(16, 10), await block(16, 11)]).toEqual([6, 0]);
});

test("the wall behind moves at half the speed and changes with the room", async ({ page }) => {
  await openStage(page, 1);
  /* the column of the wall picture at the left edge of the view, with the camera at x */
  const behind = async (x, sheet) => {
    await scrollTo(page, x);
    return page.evaluate(async ([x, sheet]) => {
      await new Promise(requestAnimationFrame);
      drawBehind();
      const p = doc.behind.pictures.find(p => p.sheet === sheet), g = new OffscreenCanvas(256, 224).getContext("2d");
      p.rows.forEach((r, y) => r.split(" ").forEach((b, i) => drawBlock(g, sheets[sheet], parseInt(b), i * 16, y * 16, b.endsWith("m"))));
      const left = Math.round((document.getElementById("view").getBoundingClientRect().left - document.getElementById("map").getBoundingClientRect().left) / 3);
      const got = document.getElementById("behind").getContext("2d").getImageData(left, 0, 1, 224).data;
      const fits = [];
      for (let c = 0; c < 256; c++) if (g.getImageData(c, 0, 1, 224).data.every((v, i) => v === got[i])) fits.push(c);
      return { left, fits };
    }, [x, sheet]);
  };
  let b = await behind(400, "wall_bar");
  expect(b.fits).toContain((b.left >> 1) % 256);
  b = await behind(1800, "wall_cellar");
  expect(b.fits).toContain((b.left >> 1) % 256);
});

test("a wave is placed, set, moved and deleted, each with undo", async ({ page }) => {
  await openStage(page, 1);
  const before = await list(page, "wave");
  expect(before.length).toBe(40);
  await tool(page, "wave");
  await click(page, 3, 5);                                     // an empty place
  let waves = await list(page, "wave");
  expect(waves.length).toBe(41);
  expect(waves[0]).toEqual({ type: "wave", x: 48, y: 80, enemy: "beermat", count: 1, param: 0, drop: "none" });   // sorted
  await page.locator("#object select[name=enemy]").selectOption("fly");
  await page.locator("#object input[name=count]").fill("6");
  await page.locator("#object input[name=count]").press("Enter");
  await page.locator("#object select[name=drop]").selectOption("sekt");
  expect((await list(page, "wave"))[0]).toEqual({ type: "wave", x: 48, y: 80, enemy: "fly", count: 6, param: 0, drop: "sekt" });
  await page.mouse.move(...await at(page, 3, 5));
  await page.mouse.down();
  await page.mouse.move(...await at(page, 8, 7), { steps: 4 });
  await page.mouse.up();
  expect((await list(page, "wave"))[0]).toMatchObject({ x: 128, y: 112, enemy: "fly" });
  await click(page, 2, 3);                                     // the next one is like the last
  expect((await list(page, "wave"))[0]).toEqual({ type: "wave", x: 32, y: 48, enemy: "fly", count: 6, param: 0, drop: "sekt" });
  await page.keyboard.press("Delete");
  await click(page, 8, 7, "right");
  expect(await list(page, "wave")).toEqual(before);
  for (let i = 0; i < 8; i++) await page.click("#undo");
  await expect(page.locator("#undo")).toBeDisabled();
  expect(await list(page, "wave")).toEqual(before);
  for (let i = 0; i < 5; i++) await page.click("#redo");
  expect((await list(page, "wave"))[0]).toMatchObject({ x: 128, y: 112, enemy: "fly", drop: "sekt" });
  await page.keyboard.press("l");                              // back to the level: cells, not waves
  await kind(page, "floor").click();
  await click(page, 3, 5);
  expect((await rows(page))[5][3]).toBe("=");
  expect((await list(page, "wave")).length).toBe(41);
});

test("the checkpoints are lines, and too few are marked", async ({ page }) => {
  await openStage(page, 3);
  expect((await list(page, "checkpoint")).map(o => o.x)).toEqual([0, 736, 1472, 2200, 2944]);
  await scrollTo(page, 650);
  await tool(page, "checkpoint");
  const count = page.locator("#types [data-type=checkpoint] .count"), box = await page.locator("#map").boundingBox();
  await page.mouse.move(box.x + 736 * 3 + 1, box.y + 12 * 48);
  await page.mouse.down();
  await page.mouse.move(box.x + 760 * 3 + 1, box.y + 12 * 48, { steps: 3 });
  await page.mouse.up();
  expect((await list(page, "checkpoint"))[1]).toEqual({ type: "checkpoint", x: 760 });
  await expect(count).not.toHaveClass(/wrong/);
  await page.keyboard.press("Delete");
  await expect(count).toHaveText("4");
  await expect(count).toHaveClass(/wrong/);
});

test("a stage saved after a change differs only there", async ({ page }) => {
  await openStage(page, 2);
  await tool(page, "wave");
  await click(page, 18, 6);
  await page.locator("#object input[name=count]").fill("4");
  await page.click("#save");
  await page.waitForFunction(() => !saving && !isDirty());
  const line = '"x": 288, "y": 96, "enemy": "hop", "count": ';
  expect(stageText(2)).toContain(line + 6);
  expect(await saved(page, stageFile(2))).toBe(stageText(2).replace(line + 6, line + 4));
});

/* ---- CatchMe: objects a level has once, in the colours of other pictures ---- */

test("each cat is shown in its own colours, and the build knows where it starts", async ({ page }) => {
  await open(page);
  expect(await errors(page)).toEqual([]);
  const colours = await page.evaluate(() => Object.fromEntries(["mouse", "ginger", "black", "white", "brown"].map(t => objects.find(o => o.type === t)).map(o => {
    const every = objects;                                       // each alone: the cheese lies below the mouse, the white cat below the brown one
    objects = [o]; drawObjects(); objects = every;
    const all = document.getElementById("objects").getContext("2d").getImageData(o.x, o.y, 16, 16).data, seen = new Set();
    for (let i = 0; i < all.length; i += 4) if (all[i + 3]) seen.add(hex(all[i], all[i + 1], all[i + 2]));
    return [o.type, [...seen].every(c => pixels[o.type === "mouse" ? "sprites" : o.type].colours.includes(c)) && seen.size];
  })));
  for (const type of ["mouse", "ginger", "black", "white", "brown"]) expect(colours[type], type).toBeGreaterThan(2);
  await page.keyboard.press("p");                               // a strip of colours is no mistake, and is in use
  await expect(page.locator("#rules .warn")).toHaveCount(0);
  await expect(page.locator("#rules [data-name=ginger]").getByRole("button")).toBeDisabled();
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "maplab"));
  execFileSync(CLI, ["map", path.join(GAME, MAP), "maze", dir]);
  expect(fs.readFileSync(path.join(dir, "maze.h"), "utf8")).toMatch(/MAZE_BLACK_LIST\(X\) \\\n\s*X\(0, 112, 96, 60, TOP_LEFT\)/);
  fs.rmSync(dir, { recursive: true });
});

test("an object a level has once moves, also from below another", async ({ page }) => {
  await open(page);
  await tool(page, "mouse");
  await page.mouse.click(...await at(page, 3.5, 3));            // between two cells, but in a row
  expect(await list(page, "mouse")).toEqual([{ type: "mouse", x: 56, y: 48 }]);
  await page.click("#undo");
  expect(await list(page, "mouse")).toEqual([{ type: "mouse", x: 120, y: 128 }]);
  await tool(page, "white");                                    // it lies below the brown one; its name finds it
  await expect(page.locator("#object input[name=wait]")).toHaveValue("240");
  await page.mouse.move(...await at(page, 8, 6));
  await page.mouse.down();
  await page.mouse.move(...await at(page, 7, 6), { steps: 3 });
  await page.mouse.up();
  expect(await list(page, "white")).toEqual([{ type: "white", x: 112, y: 96, wait: 240, corner: "bottom_right" }]);
  expect(await list(page, "brown")).toEqual([{ type: "brown", x: 128, y: 96, wait: 420, corner: "bottom_left" }]);
  await page.locator("#object input[name=wait]").fill("300");
  await page.click("#save");
  await page.waitForFunction(() => !saving && !isDirty());
  expect(await saved(page)).toBe(mapText.replace('"white", "x": 128, "y": 96, "wait": 240', '"white", "x": 112, "y": 96, "wait": 300'));
});

test("the colours and the grid of a type are set", async ({ page }) => {
  await open(page);
  await tool(page, "ginger");
  await page.keyboard.press("r");
  await setting(page, "Colours").selectOption("white");
  await expect.poll(() => page.evaluate(() => doc.objects.ginger.palette)).toBe("white");
  await setting(page, "Colours").selectOption("");
  await expect.poll(() => page.evaluate(() => "palette" in doc.objects.ginger)).toBe(false);
  await expect(page.locator("#rules").getByLabel("Sheet").locator("option")).toHaveText(["no picture", "maze", "sprites"]);
  await setting(page, "Grid down, in pixels").fill("8");
  await setting(page, "Grid down, in pixels").press("Enter");
  await expect.poll(() => page.evaluate(() => doc.objects.ginger.snap)).toEqual([16, 8]);
});

test("mistakes in the colours and the grid of a type are named", async ({ page }) => {
  const d = JSON.parse(mapText);
  d.objects.ginger.palette = "tabby";
  await open(page, { [MAP]: JSON.stringify(d) });
  expect(await errors(page)).toContain('object ginger: its "palette" has to name a sheet, there is no "tabby"');
  d.objects.ginger.palette = "ginger"; d.objects.ginger.snap = [16, 0];
  await open(page, { [MAP]: JSON.stringify(d) });
  expect(await errors(page)).toEqual(['object ginger: "snap" (pixels) has to be 1 or more, or two such numbers (across, down)']);
});

test("a picture changed in a paint program is shown when the window is used again", async ({ page }) => {
  await openStage(page, 1);
  await click(page, 1, 5);                                     // unsaved work stays
  const pixel = () => page.evaluate(() => [...document.getElementById("map").getContext("2d").getImageData(16 * 16 + 3, 9 * 16 + 8, 1, 1).data]);
  const before = await pixel();
  await page.evaluate(async () => {                            // the bar's sheet, all red
    const c = new OffscreenCanvas(128, 64), g = c.getContext("2d");
    g.fillStyle = "#f00"; g.fillRect(0, 0, 128, 64);
    let text = "";
    for (const b of new Uint8Array(await (await c.convertToBlob()).arrayBuffer())) text += String.fromCharCode(b);
    window.__files["assets/stage_bar.png"] = btoa(text);
    window.__changed = { "assets/stage_bar.png": 2 };
    window.dispatchEvent(new Event("focus"));
  });
  await expect(page.locator("#status")).toContainText("read again");
  expect(before).not.toEqual([255, 0, 0, 255]);
  expect(await pixel()).toEqual([255, 0, 0, 255]);
  await expect(page.locator("#undo")).toBeEnabled();
  await page.evaluate(() => {                                  // half written: the picture from before stays
    window.__files["assets/stage_bar.png"] = btoa("not yet");
    window.__changed = { "assets/stage_bar.png": 3 };
    window.dispatchEvent(new Event("focus"));
  });
  await expect(page.locator("#errors")).toContainText("stage_bar");
  expect(await pixel()).toEqual([255, 0, 0, 255]);
});

test("a level file changed elsewhere is read again, unless there are changes here", async ({ page }) => {
  await open(page);
  const change = (from, to) => page.evaluate(([p, from, to]) => {
    window.__files[p] = btoa(atob(window.__files[p]).replace(from, to));
    window.dispatchEvent(new Event("focus"));
  }, [MAP, from, to]);
  await opening(page, () => change("#o.....##", "#......##"));
  expect((await rows(page))[1]).toBe("#......##.....o#");
  await click(page, 1, 3, "right");
  await change("#......##", "#.o....##");
  await page.waitForFunction(() => !refreshing);
  expect((await rows(page))[1]).toBe("#......##.....o#");
  expect((await rows(page))[3]).toBe("# .............#");
});

test("mistakes in blocks, the layer behind and objects are named", async ({ page }) => {
  const cases = [
    [d => { d.kinds[1].blocks = [1, 2]; }, "kind floor: \"blocks\" needs 1 block or 3 (top, middle, bottom)"],
    [d => { d.kinds[1].blocks = [32]; }, "kind floor: the sheet stage_bar has no block 32"],
    [d => { d.behind.pictures[0].rows[0] = "0 x"; }, "picture 1 behind: \"x\" is no block"],
    [d => { d.behind.pictures[1].from = 0; }, "picture 2 behind: \"from\" has to be 0 for the first, then rise"],
    [d => { d.levels[0].objects[0].enemy = "wasp"; }, "level die Kneipe, object 1: enemy cannot be \"wasp\""],
    [d => { d.levels[0].objects[1].count = 11; }, "level die Kneipe, object 2: count cannot be 11"],
    [d => { d.levels[0].objects[2].x = 224 * 16; }, "level die Kneipe, object 3: its x is not in the level"],
    [d => { d.objects.wave.repeat = "enemy"; }, "object wave: \"repeat\" has to name a field with numbers"],
  ];
  await openStage(page, 1);
  for (const [f, message] of cases) {
    const d = JSON.parse(stageText(1));
    f(d);
    await page.evaluate(([p, t]) => { window.__files[p] = btoa(t); }, [stageFile(1), JSON.stringify(d)]);
    await opening(page, () => page.click("#open"));
    expect(await errors(page)).toContain(message);
  }
});

/* ---- layers ---- */

const behindRow = (page, n, y) => page.evaluate(([n, y]) => doc.behind.pictures[n].rows[y], [n, y]);
/* A point in the middle of block (x, y) of the sheet at the side. */
async function inSheet(page, where, x, y) {
  const b = await page.locator(where + " .sheet canvas").boundingBox(), size = b.width / 8;
  return [b.x + (x + 0.5) * size, b.y + (y + 0.5) * size];
}

test("only the layers a level file has are listed, and each shows what it is edited with", async ({ page }) => {
  await openCaves(page);
  await expect(page.locator("#layers [data-layer]")).toHaveText(["Level"]);
  await page.keyboard.press("o");                              // there are none: nothing happens
  await page.keyboard.press("k");
  await expect(page.locator("#kinds")).toBeVisible();
  await openStage(page, 3);
  await expect(page.locator("#layers [data-layer]")).toHaveText(["Objects", "Level"]);
  await openStage(page, 1);
  await expect(page.locator("#layers [data-layer]")).toHaveText(["Objects", "Level", "Behind"]);
  await page.keyboard.press("o");
  await expect(page.locator("#types")).toBeVisible();
  await expect(page.locator("#kinds")).toBeHidden();
  await page.keyboard.press("k");
  await expect(page.locator("#pictures .sheet")).toBeVisible();
  await expect(page.locator("#map")).toHaveClass("dim");
  await page.keyboard.press("f");                              // the layer behind is filled, too
  await expect(layerOf(page, "behind")).toHaveAttribute("aria-pressed", "true");
});

test("a hidden layer cannot be changed, and choosing it shows it", async ({ page }) => {
  await openStage(page, 1);
  const before = await rows(page);
  await page.locator("[data-eye=level]").click();
  await expect(page.locator("#map")).toHaveCSS("visibility", "hidden");
  await click(page, 5, 5);
  expect(await rows(page)).toEqual(before);
  await expect(page.locator("#status")).toContainText("hidden");
  await layerOf(page, "level").click();
  await expect(page.locator("#map")).toHaveCSS("visibility", "visible");
  await click(page, 5, 5);
  expect((await rows(page))[5][5]).toBe("=");
});

test("the layer behind is painted where it is seen, in every repetition, and saved", async ({ page }) => {
  await openStage(page, 1);
  await scrollTo(page, 403);                                   // half the speed: its blocks are not on the level's grid
  await page.keyboard.press("k");
  await page.mouse.click(...await inSheet(page, "#pictures", 4, 1));   // block 12
  const before = await behindRow(page, 0, 0), want = before.split(" ");
  const point = await page.evaluate(() => {
    const b = document.getElementById("map").getBoundingClientRect(), { shift, left } = behindAt(), col = Math.floor(left / 2 / 16) + 2;
    return { x: b.left + (col * 16 + shift + 8) * 3, y: b.top + 24, col, px: col * 16 + shift };
  });
  await page.mouse.click(point.x, point.y);
  want[point.col % 16] = "12";
  expect(await behindRow(page, 0, 0)).toBe(want.join(" "));
  expect(await page.evaluate(x => {                            // and it is drawn under the pointer
    const g = new OffscreenCanvas(16, 16).getContext("2d");
    drawBlock(g, sheets.wall_bar, 12, 0, 0);
    const a = g.getImageData(0, 0, 16, 16).data, b = document.getElementById("behind").getContext("2d").getImageData(x, 0, 16, 16).data;
    return a.every((v, i) => v === b[i]);
  }, point.px)).toBe(true);
  await page.keyboard.press("Control+s");
  await page.waitForFunction(() => !saving && !isDirty());
  expect(await saved(page, stageFile(1))).toBe(stageText(1).replace(before, want.join(" ")));
  await page.click("#undo");
  expect(await behindRow(page, 0, 0)).toBe(before);
  await page.click("#redo");
  expect(await behindRow(page, 0, 0)).toBe(want.join(" "));
});

test("several blocks are a stamp: mirrored, repeated by dragging, erased, taken with the middle button", async ({ page }) => {
  await openStage(page, 1);
  await page.keyboard.press("k");
  await page.mouse.move(...await inSheet(page, "#pictures", 1, 0));
  await page.mouse.down();
  await page.mouse.move(...await inSheet(page, "#pictures", 3, 1));
  await page.mouse.up();                                       // blocks 1 2 3 over 9 10 11
  await click(page, 0, 0);
  expect((await behindRow(page, 0, 0)).split(" ").slice(0, 5)).toEqual(["1", "2", "3", "0", "0"]);
  expect((await behindRow(page, 0, 1)).split(" ").slice(0, 5)).toEqual(["9", "10", "11", "0", "0"]);
  await page.keyboard.press("x");
  await expect(page.locator("#mirrored")).toHaveAttribute("aria-pressed", "true");
  await click(page, 4, 0);
  expect((await behindRow(page, 0, 0)).split(" ").slice(3, 8)).toEqual(["0", "3m", "2m", "1m", "0"]);
  await page.keyboard.press("x");
  await page.mouse.move(...await at(page, 8, 0));
  await page.mouse.down();
  await page.mouse.move(...await at(page, 11, 0));
  await page.mouse.up();
  expect((await behindRow(page, 0, 0)).split(" ").slice(8, 15)).toEqual(["1", "2", "3", "1", "2", "3", "0"]);
  await click(page, 8, 0, "right");
  expect((await behindRow(page, 0, 0)).split(" ").slice(8, 10)).toEqual(["0", "2"]);
  await click(page, 5, 0, "middle");
  expect(await page.evaluate(() => ({ stamp, mirrored }))).toEqual({ stamp: { x: 2, y: 0, w: 1, h: 1 }, mirrored: true });
  for (let i = 0; i < 4; i++) await page.click("#undo");
  await expect(page.locator("#undo")).toBeDisabled();
  expect(await page.evaluate(() => write(doc))).toBe(stageText(1));
});

test("fill behind stays within blocks that are alike; another picture opens its sheet first", async ({ page }) => {
  await openStage(page, 1);
  await page.keyboard.press("k");
  await page.keyboard.press("f");
  await page.mouse.click(...await inSheet(page, "#pictures", 1, 0));
  await page.evaluate(() => { document.getElementById("view").scrollTop = 999; });
  await click(page, 0, 13);                                    // the last row is all block 29
  expect(await behindRow(page, 0, 13)).toBe(Array(16).fill("1").join(" "));
  expect(await behindRow(page, 0, 12)).toBe(JSON.parse(stageText(1)).behind.pictures[0].rows[12]);
  await page.selectOption("#pictures select", { label: "wall_cellar, from cell 80" });
  await expect(page.locator("#pictures .sheet")).toHaveAttribute("data-sheet", "wall_cellar");
  expect(await page.evaluate(() => pictureAt(Math.ceil(behindAt().left / 2 / 16)))).toBe(1);   // and it is in view
  await scrollTo(page, 0);
  await page.evaluate(() => { document.getElementById("view").scrollTop = 0; });
  const before = await page.evaluate(() => write(doc));
  await click(page, 2, 0);
  await expect(page.locator("#pictures .sheet")).toHaveAttribute("data-sheet", "wall_bar");
  expect(await page.evaluate(() => write(doc))).toBe(before);
});

/* ---- auto-tiling ---- */

const pixels = page => page.evaluate(() => { const c = document.getElementById("map"); return c.toDataURL(); });
const firstKind = page => page.evaluate(() => doc.kinds[1]);
const cell = (page, n, name) => page.locator("#rules .rule").nth(n).getByLabel(new RegExp("^" + name + ":"));

test("every kind of Er-Tüp made of blocks looks the same when rules draw it", async ({ page }) => {
  for (const n of [1, 2]) {
    await openStage(page, n);
    const before = await pixels(page);
    await page.evaluate(() => { for (const k of doc.kinds) if (k.blocks) { k.auto = asRules(k); delete k.blocks; } drawLevel(); });
    expect(await pixels(page)).toBe(before);
    expect(await page.evaluate(() => check(doc, { stage_bar: 128, stage_cellar: 128, stage_kitchen: 128, stage_brew: 128, stage_mett: 128,
      wall_bar: 999, wall_cellar: 999, wall_kitchen: 999, wall_brew: 999, sprites_a: 999, sprites_b: 999, sprites_c: 999 },
    { sprites_a: 128, sprites_b: 128, sprites_c: 128 }))).toEqual([]);
  }
});

test("a kind gets rules: made, changed, ordered and undone", async ({ page }) => {
  await openStage(page, 1);
  const before = await pixels(page);
  await page.keyboard.press("r");
  await expect(page.locator("#rules section h2")).toHaveText("Auto-tiling: floor");
  await page.getByText("Draw it with rules").click();
  expect((await firstKind(page)).auto).toEqual([{ around: "?-? ?+? ???", blocks: [1] }, { around: "??? ?+? ?-?", blocks: [2] }, { around: "??? ?+? ???", blocks: [2] }]);
  expect(await pixels(page)).toBe(before);
  await page.getByText("Add a rule").click();                  // the first one now: a left corner
  await cell(page, 0, "above").click({ button: "right" });
  expect((await firstKind(page)).auto[0].around).toBe("?+? -+? ???");
  await cell(page, 0, "above").click();
  await page.mouse.click(...await inSheet(page, "#rules", 5, 1));
  await page.locator("#rules .rule").nth(0).getByTitle("Also mirrored, left to right").click();
  expect((await firstKind(page)).auto[0]).toEqual({ around: "?-? -+? ???", blocks: [13], mirror: "x" });
  await page.keyboard.press("l");
  await click(page, 4, 5); await click(page, 5, 5); await click(page, 6, 5);
  const drawn = (x, y) => page.evaluate(([x, y]) => {
    const g = new OffscreenCanvas(16, 16).getContext("2d"), b = document.getElementById("map").getContext("2d").getImageData(x * 16, y * 16, 16, 16).data;
    for (const m of [false, true]) for (let k = 0; k < 32; k++) {
      g.clearRect(0, 0, 16, 16); drawBlock(g, sheets.stage_bar, k, 0, 0, m);
      if (g.getImageData(0, 0, 16, 16).data.every((v, i) => v === b[i])) return k + (m ? "m" : "");
    }
  }, [x, y]);
  expect([await drawn(5, 5), await drawn(0, 12)]).toEqual([1, 1].map(String));   // the middle; and the level's edge is no corner
  expect((await drawn(4, 5)).replace("m", "")).toBe("13");
  expect(await page.evaluate(() => [4, 5, 6].map(x => ruleFor(doc.kinds[1], sameAs(x, 5))))).toEqual(
    [{ n: 0, x: false, y: false }, { n: 1, x: false, y: false }, { n: 0, x: true, y: false }]);
  await page.mouse.move(...await at(page, 4, 5));
  await expect(page.locator("#status")).toHaveText("x 4, y 5: floor, rule 1");
  await page.locator("#rules .rule").nth(0).getByTitle("Later").click();
  expect((await firstKind(page)).auto[1].mirror).toBe("x");
  await page.locator("#rules .rule").nth(1).getByTitle("Delete the rule").click();
  expect((await firstKind(page)).auto.length).toBe(3);
  while (await page.locator("#undo").isEnabled()) await page.click("#undo");
  expect(await page.evaluate(() => write(doc))).toBe(stageText(1));
  expect(await pixels(page)).toBe(before);
  await expect(page.locator("#rules")).toContainText("It has a top, a middle and a bottom block.");
});

test("variants are scattered, always the same, and kept in the file", async ({ page }) => {
  await openStage(page, 1);
  await page.keyboard.press("r");
  await page.getByText("Draw it with rules").click();
  await page.locator("#rules .rule").nth(2).click();
  await page.keyboard.down("Shift");
  await page.mouse.click(...await inSheet(page, "#rules", 3, 0));
  await page.keyboard.up("Shift");
  expect((await firstKind(page)).auto[2].blocks).toEqual([2, 3]);
  const twice = await page.evaluate(() => Array.from({ length: 400 }, (_, i) => variant(i % 20, Math.floor(i / 20), 2)));
  expect(twice.filter(v => v).length).toBeGreaterThan(160);
  expect(twice.filter(v => v).length).toBeLessThan(240);
  const look = await pixels(page);
  await page.keyboard.press("Control+s");
  await page.waitForFunction(() => !saving && !isDirty());
  const text = await saved(page, stageFile(1));
  expect(text).toContain('{ "around": "??? ?+? ???", "blocks": [2, 3] }');
  await openStage(page, 1, text);
  expect(await pixels(page)).toBe(look);
  await page.locator("#rules .variants").nth(2).locator("button").nth(0).click();   // taken out again
  expect((await firstKind(page)).auto[2].blocks).toEqual([3]);
});

/* Rules, mirrored ones, variants, joins and blocks over a level without any order in it: the game
   gets from superdevkit map what the page shows, in every cell. */
test("superdevkit map chooses the looks the page shows", async ({ page }) => {
  const d = JSON.parse(stageText(1)), kind = n => d.kinds.find(k => k.name === n);
  delete kind("floor").blocks;
  kind("floor").joins = ["stone"];
  kind("floor").auto = [
    { around: "?-? -+? ???", blocks: [4], mirror: "xy" },
    { around: "?-? ?+? ?+?", blocks: [1, 2, 3], mirror: "y" },
    { around: "??? -+? ?+-", blocks: [5, 6], mirror: "x" },
    { around: "+++ +++ +++", blocks: [7, 8, 9, 10] },
    { around: "??? ?+? ?-?", blocks: [11] },               // and for the rest none: the cell stays open
  ];
  kind("bar").joins = ["floor"];
  let seed = 1;
  const any = text => text[(seed = seed * 48271 % 2147483647) % text.length];
  d.levels = [40, 23].map((w, i) => ({ name: "level " + i, objects: Array.from({ length: 5 }, (_, n) => ({ type: "checkpoint", x: n * 8 })).concat(
    { type: "wave", x: 32, y: 32, enemy: "fly", count: 1, param: 0, drop: "none" }),
  rows: Array.from({ length: 14 - i }, () => Array.from({ length: w }, () => any("=====SSBB #")).join("")) }));
  const text = JSON.stringify(d);
  await openStage(page, 1, text);
  const shown = await page.evaluate(() => {
    const all = [], draw = drawBlock;
    let grid;
    drawBlock = (g, s, n, px, py, x, y) => {
      if (g.canvas.id === "map") grid[py / 16][px / 16] = [Object.keys(sheets).find(k => sheets[k] === s).toUpperCase(), n, +!!x, +!!y].join();
      return draw(g, s, n, px, py, x, y);
    };
    for (let i = 0; i < doc.levels.length; i++) {
      grid = doc.levels[i].rows.map(r => Array(r.length).fill("NONE,0,0,0"));
      all.push(grid);
      showLevel(i); drawLevel();
    }
    return all;
  });
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "map-lab-"));
  try {
    fs.cpSync(path.join(ERTUEP, "assets"), path.join(dir, "assets"), { recursive: true });
    fs.writeFileSync(path.join(dir, "superdevkit.toml"), "");
    fs.writeFileSync(path.join(dir, stageFile(1)), text);
    execFileSync(CLI, ["map", path.join(dir, stageFile(1)), "stage1", path.join(dir, "gen")]);
    const h = fs.readFileSync(path.join(dir, "gen/stage1.h"), "utf8");
    const looks = [...h.match(/LOOK_LIST\(X\)(.*?)\n\n/s)[1].matchAll(/X\((.*?)\)/g)].map(m => m[1].split(", ").filter((_, i) => i === 1 || i > 2 && i < 6).join());
    const cells = [...h.match(/STAGE1_LOOKS \{(.*?)\n\n/s)[1].matchAll(/\{ ([\d,]+) \}/g)].map(m => m[1].split(",").map(n => looks[n]));
    expect(cells.length).toBe(28);
    for (const [i, grid] of shown.entries())
      expect(cells.slice(i * 14, i * 14 + grid.length).map(r => r.slice(0, grid[0].length))).toEqual(grid);
    expect(new Set(shown.flat(2)).size).toBeGreaterThan(20);   // many of them were tried
  } finally { fs.rmSync(dir, { recursive: true }); }
});

test("a kind joins others, which changes blocks and edges", async ({ page }) => {
  await open(page);
  await page.evaluate(() => { doc.kinds[1].joins = ["door"]; drawLevel(); });
  expect(await shows(page, 13, 10, 1 + 2 + 4 + 8)).toBe(true); // joined on its right, not above
  const tile = await page.evaluate(() => { const s = sameAs(6, 5); return [s(1, 0), s(-1, 0), s(0, -1)]; });
  expect(tile).toEqual([true, true, false]);                   // the door on its right
  expect(await shows(page, 13, 11, 1 + 15)).toBe(true);
  await page.keyboard.press("r");
  await expect(page.locator("#rules")).toContainText("already joins its neighbours");
  await kind(page, "house").click();                           // it shows nothing yet
  await page.getByText("Draw it with rules").click();
  await page.locator("#rules summary").click();
  await page.locator("#rules details").getByLabel("wall").check();
  expect(await page.evaluate(() => doc.kinds[5])).toEqual({ char: "H", name: "house", sheet: "maze", auto: [{ around: "??? ?+? ???", blocks: [0] }], joins: ["wall"] });
  await page.locator("#rules details").getByLabel("wall").uncheck();
  expect(await page.evaluate(() => "joins" in doc.kinds[5])).toBe(false);
});

test("mistakes in rules are named", async ({ page }) => {
  const rule = { around: "??? ?+? ???", blocks: [1] };
  const cases = [
    [{ auto: [] }, "kind floor: \"auto\" needs at least one rule"],
    [{ auto: [rule, { ...rule, around: "??? ??? ???" }] }, "kind floor, rule 2: \"around\" needs three times three of + - ? with a + in the middle"],
    [{ auto: [{ ...rule, blocks: [] }] }, "kind floor, rule 1: \"blocks\" needs at least one block"],
    [{ auto: [{ ...rule, blocks: [32] }] }, "kind floor, rule 1: the sheet stage_bar has no block 32"],
    [{ auto: [{ ...rule, mirror: "z" }] }, "kind floor, rule 1: \"mirror\" has to be x, y or xy"],
    [{ auto: [rule], joins: ["flor"] }, "kind floor: \"joins\" has to list names of kinds"],
    [{ auto: [rule], blocks: [1] }, "kind floor has both \"blocks\" and \"auto\""],
  ];
  await openStage(page, 1);
  for (const [change, message] of cases) {
    const d = JSON.parse(stageText(1));
    delete d.kinds[1].blocks;
    Object.assign(d.kinds[1], change);
    await page.evaluate(([p, t]) => { window.__files[p] = btoa(t); }, [stageFile(1), JSON.stringify(d)]);
    await opening(page, () => page.click("#open"));
    expect(await errors(page)).toContain(message);
  }
});

/* ---- colours ---- */

const slider = (page, name) => page.locator("#rules").getByRole("slider", { name, exact: true });
/* Moves a slider as a drag does: input events, then change when it is let go. */
const slide = (page, name, v) => slider(page, name).evaluate((s, v) => {
  for (const x of [v / 2, v]) { s.value = x; s.dispatchEvent(new Event("input", { bubbles: true })); }
  s.dispatchEvent(new Event("change", { bubbles: true }));
}, v);

test("a palette of the same colours shows the same picture", async ({ page }) => {
  for (const n of [1, 2]) {                                      // so the page reads the colour numbers of every sheet right
    await openStage(page, n);
    expect(await page.evaluate(() => {
      const bad = [];
      for (const name of Object.keys(doc.sheets)) {
        doc.palettes = { copy: pixels[name].colours };
        const data = s => { const g = new OffscreenCanvas(s.width, s.height).getContext("2d"); g.drawImage(s, 0, 0); return g.getImageData(0, 0, s.width, s.height).data; };
        const a = data(sheets[name]), b = data(imageOf({ sheet: name, palette: "copy" }));
        for (let i = 0; i < a.length; i += 4) if (b[i + 3] && (a[i] !== b[i] || a[i + 1] !== b[i + 1] || a[i + 2] !== b[i + 2])) { bad.push(name); break; }
      }
      return bad;
    })).toEqual([]);
  }
});

test("one cave gets other colours, the others keep theirs, with undo and in the file", async ({ page }) => {
  const plain = JSON.parse(cavesText);
  delete plain.palettes;
  for (const l of plain.levels) delete l.palettes;
  const text = JSON.stringify(plain);
  await openCaves(page, text);
  const look = i => page.evaluate(i => { showLevel(i); return document.getElementById("map").toDataURL(); }, i);
  const before = [await look(0), await look(1)];
  await page.keyboard.press("c");
  await expect(page.locator("#rules .slot")).toHaveCount(4);
  await page.locator("#rules [data-slot=cave_a]").getByRole("button", { name: "Change these" }).click();
  await expect(page.locator("#status")).toContainText("cave_a 2");
  await slide(page, "Hue", 120);
  await expect(slider(page, "Hue")).toHaveValue("0");            // let go: one edit, and the next one starts here
  const colours = await page.evaluate(() => doc.palettes["cave_a 2"]);
  expect(colours[0]).toBe("#08060c");                            // the backdrop is left alone
  expect(colours[2]).not.toBe("#5c361c");
  expect(colours.slice(1).every(c => [1, 3, 5].every(i => parseInt(c.slice(i, i + 2), 16) % 8 === 0))).toBe(true);
  expect(await page.evaluate(() => doc.levels.map(l => l.palettes))).toEqual([undefined, { cave_a: "cave_a 2" }, undefined]);
  expect(await look(0)).toBe(before[0]);
  expect(await look(1)).not.toBe(before[1]);
  await page.locator("#rules").getByRole("button", { name: "Colour 2", exact: true }).click();      // one colour by itself
  await page.locator("#rules").getByLabel("Colour 2", { exact: true }).and(page.locator("input")).fill("#1199ff");
  await expect.poll(() => page.evaluate(() => doc.palettes["cave_a 2"])).toEqual(colours.map((c, i) => i === 2 ? "#1098f8" : c));
  await page.keyboard.press("Control+z");
  expect(await page.evaluate(() => doc.palettes["cave_a 2"])).toEqual(colours);
  await page.locator("#rules input[name='Name of the palette']").fill("moss");
  await page.locator("#rules input[name='Name of the palette']").press("Enter");
  await expect(page.locator("#rules")).toContainText("Used by cave 2, for cave_a.");
  await page.keyboard.press("Control+s");
  await page.waitForFunction(() => !saving && !isDirty());
  const d = JSON.parse(await saved(page, CAVES));
  expect(d.palettes).toEqual({ moss: colours });
  expect(d.levels[1].palettes).toEqual({ cave_a: "moss" });
  await page.selectOption("#level", { label: "cave 3" });        // the open palette is the one of the level that is shown
  await expect(setting(page, "Palette")).toHaveValue("cave_a");
  await page.selectOption("#level", { label: "cave 2" });
  await setting(page, "Palette").selectOption("moss");
  await page.locator("#rules").getByRole("button", { name: "Delete", exact: true }).click();
  expect(await page.evaluate(() => [doc.palettes, doc.levels[1].palettes])).toEqual([undefined, undefined]);
  expect(await look(1)).toBe(before[1]);
  await page.evaluate(() => { while (undoList.length) undo(); });
  expect(await page.evaluate(() => JSON.stringify(doc))).toBe(text);
});

test("a kind and a picture behind get a palette, and the build gives the game the same colours", async ({ page }) => {
  await openStage(page, 1);
  await page.keyboard.press("c");
  await setting(page, "Palette").selectOption("stage_bar");
  await page.locator("#rules").getByRole("button", { name: "New from this" }).click();
  await slide(page, "Brightness", -50);
  await page.keyboard.press("r");
  const before = await pixels(page);
  await setting(page, "Colours").selectOption("stage_bar 2");   // the floor
  expect(await pixels(page)).not.toBe(before);
  await layerOf(page, "behind").click();
  await setting(page, "Colours").selectOption("wall_cellar");   // the bar's wall in the cellar's colours
  await page.keyboard.press("Control+s");
  await page.waitForFunction(() => !saving && !isDirty());
  const text = await saved(page, stageFile(1));
  const want = await page.evaluate(() => ["stage_bar 2", "stage_bar", "stage_cellar", "stage_kitchen", "wall_cellar", "wall_kitchen"].map(n =>
    coloursOf(n).map(c => parseInt(c.slice(1), 16)).map(v => v >> 19 | (v >> 11 & 31) << 5 | (v >> 3 & 31) << 10)));
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "map-lab-"));
  try {
    fs.cpSync(path.join(ERTUEP, "assets"), path.join(dir, "assets"), { recursive: true });
    fs.writeFileSync(path.join(dir, "superdevkit.toml"), "");
    fs.writeFileSync(path.join(dir, stageFile(1)), text);
    execFileSync(CLI, ["map", path.join(dir, stageFile(1)), "stage1", path.join(dir, "gen")]);
    const h = fs.readFileSync(path.join(dir, "gen/stage1.h"), "utf8");
    expect(h).toContain("X(FLOOR, STAGE_BAR, STAGE_BAR_2, 1, 0, 0, 1)");
    expect(h).toContain("X(0, WALL_BAR, WALL_CELLAR)");
    expect([...h.match(/PALETTES \{(.*?)\n\n/s)[1].matchAll(/\{ (0x[^}]+) \}/g)].map(m => m[1].split(",").map(Number))).toEqual(want);
  } finally { fs.rmSync(dir, { recursive: true }); }
  await page.keyboard.press("v");
  await expect(page.locator("#stage")).toHaveClass(/greys/);
});

test("mistakes in palettes are named", async ({ page }) => {
  const d = JSON.parse(stageText(1));
  d.palettes = { stage_bar: ["#000000"], short: [], wrong: ["red"] };
  d.kinds[1].palette = "gone";
  d.levels[0].palettes = { stage_bar: "nowhere" };
  await openStage(page, 1);
  await page.evaluate(([p, t]) => { window.__files[p] = btoa(unescape(encodeURIComponent(t))); }, [stageFile(1), JSON.stringify(d)]);
  await opening(page, () => page.click("#open"));
  const said = (await errors(page)).join("\n");
  for (const t of ['palette "stage_bar": it needs a name that no sheet has', "palette short needs 1 to 16", "palette wrong needs 1 to 16", 'kind floor: no palette and no sheet "gone"', 'die Kneipe: no palette and no sheet "nowhere"'])
    expect(said).toContain(t);
});

/* ---- new content: pictures, kinds, types of object, levels, files ---- */

const text = page => page.evaluate(() => write(doc));
const setting = (page, name) => page.locator("#rules").getByLabel(name, { exact: true });
const answer = async (page, button, values = {}) => {
  for (const [name, v] of Object.entries(values)) {
    const input = page.locator("#ask").getByLabel(name, { exact: true });
    if (await input.evaluate(i => i.tagName) === "SELECT") await input.selectOption(v); else await input.fill(String(v));
  }
  await page.locator("#ask button", { hasText: new RegExp("^" + button + "$") }).click();
  await page.evaluate(() => new Promise(done => setTimeout(done, 50)));   // the dialog tells its answer a moment later
};
const png = fs.readFileSync(path.join(ERTUEP, "assets/stage_brew.png"));
/* Takes everything back: the file has to be as it was. */
async function undoAll(page, want) {
  while (await page.locator("#undo").isEnabled()) await page.click("#undo");
  expect(await text(page)).toBe(want);
}

test("a picture of the folder becomes a sheet, and a new kind is drawn with it", async ({ page }) => {
  await openStage(page, 1);
  await page.evaluate(([p, d]) => { window.__files[p] = d; }, ["assets/new/stage_brew.png", png.toString("base64")]);
  await page.keyboard.press("p");
  await page.getByText("From the game's folder").click();
  await expect(page.locator("#ask option")).toHaveText(["assets/new/stage_brew.png"]);   // the others are in use
  await answer(page, "Add");
  await expect(page.locator("#rules [data-name=stage_brew]")).toContainText("assets/new/stage_brew.png, 128 x 64");
  await page.locator("#add").click();
  await answer(page, "Add", { Name: "kettle" });
  await expect(setting(page, "Name")).toHaveValue("kettle");
  await page.locator("#rules").getByLabel("Sheet").selectOption("stage_brew");
  await page.mouse.click(...await inSheet(page, "#rules", 7, 0));
  expect(await page.evaluate(() => doc.kinds.at(-1))).toEqual({ char: "k", name: "kettle", solid: true, sheet: "stage_brew", blocks: [7] });
  await setting(page, "solid").uncheck();
  await click(page, 5, 5);
  expect((await rows(page))[5][5]).toBe("k");
  await page.keyboard.press("Control+s");
  await page.waitForFunction(() => !saving && !isDirty());
  const file = await saved(page, stageFile(1));
  expect(file).toContain('"stage_brew": "assets/new/stage_brew.png"');
  expect(file).toContain('{ "char": "k", "name": "kettle", "solid": false, "sheet": "stage_brew", "blocks": [7] }');
  await page.keyboard.press("p");
  await expect(page.locator("#rules [data-name=stage_brew]").getByRole("button")).toBeDisabled();   // in use
  await undoAll(page, stageText(1));
  await page.click("#redo");                                   // the picture is still there to draw with
  expect(await page.evaluate(() => Object.keys(doc.sheets).at(-1))).toBe("stage_brew");
});

test("a PNG from elsewhere is copied into assets, and what the game cannot use is said", async ({ page }) => {
  await openStage(page, 1);
  await page.evaluate(() => { window.__files["superdevkit.toml"] = btoa('tiles = ["assets/stage_bar.png"]'); });
  await page.keyboard.press("p");
  await page.locator("#picture").setInputFiles({ name: "brew.png", mimeType: "image/png", buffer: png });
  await expect(page.locator("#rules [data-name=brew]")).toContainText("Not in superdevkit.toml yet");
  expect(await page.evaluate(() => window.__files["assets/brew.png"])).toBe(png.toString("base64"));
  const colours = await page.evaluate(async () => {            // not indexed, and 20 wide
    const b = await new OffscreenCanvas(20, 16).convertToBlob().catch(() => null) || await (() => { const c = new OffscreenCanvas(20, 16); c.getContext("2d"); return c.convertToBlob(); })();
    return [...new Uint8Array(await b.arrayBuffer())];
  });
  await page.evaluate(d => {                                   // dropped on the page
    const t = new DataTransfer();
    t.items.add(new File([new Uint8Array(d)], "photo.png", { type: "image/png" }));
    window.dispatchEvent(new DragEvent("drop", { dataTransfer: t, cancelable: true }));
  }, colours);
  const part = page.locator("#rules [data-name=photo]");
  await expect(part).toContainText("Not an indexed PNG");
  await expect(part).toContainText("20 x 16, is not a multiple of 8");
  let asked = "";
  page.once("dialog", d => { asked = d.message(); d.dismiss(); });
  await page.locator("#picture").setInputFiles({ name: "brew.png", mimeType: "image/png", buffer: Buffer.from("other") });
  await expect.poll(() => asked).toContain("assets/brew.png is there already");
  expect(await page.evaluate(() => window.__files["assets/brew.png"])).toBe(png.toString("base64"));
  await part.getByRole("button").click();
  await expect(part).toHaveCount(0);
});

test("a level file the build does not know yet is said", async ({ page }) => {
  await open(page, { "superdevkit.toml": 'name = "catchme"' });
  await expect(page.locator("#folder")).toContainText("not in superdevkit.toml yet");
  await open(page, { "superdevkit.toml": fs.readFileSync(path.join(GAME, "superdevkit.toml")) });
  await expect(page.locator("#folder")).not.toContainText("superdevkit.toml");
});

test("a kind is renamed, gets another character and is deleted, in every level", async ({ page }) => {
  const d = JSON.parse(cavesText);
  d.kinds[2].joins = ["dirt"];
  await openCaves(page, JSON.stringify(d));
  const before = await text(page), cells = await rows(page);
  await page.keyboard.press("r");
  await setting(page, "Name").fill("earth");
  await setting(page, "Name").press("Enter");
  await expect(kind(page, "earth")).toBeVisible();
  expect(await page.evaluate(() => doc.kinds[2].joins)).toEqual(["earth"]);
  await setting(page, "Character").fill("$");
  await setting(page, "Character").press("Enter");
  await page.waitForFunction(() => doc.kinds[1].char === "$");
  expect(await rows(page)).toEqual(cells.map(r => r.replaceAll(".", "$")));
  await setting(page, "Character").fill("#");                  // the steel's
  await setting(page, "Character").press("Enter");
  await expect(page.locator("#status")).toContainText("is taken");
  await expect(setting(page, "Character")).toHaveValue("$");
  await setting(page, "Name").fill("steel");
  await setting(page, "Name").press("Enter");
  await expect(page.locator("#status")).toContainText("kind steel is there twice");
  await expect(setting(page, "Name")).toHaveValue("earth");
  await page.locator("#rules").getByText("Delete", { exact: true }).click();
  expect(await page.evaluate(() => [doc.kinds.length, doc.kinds[1].joins, doc.levels.some(l => /[$]/.test(l.rows.join("")))])).toEqual([8, undefined, false]);
  expect(await rows(page)).toEqual(cells.map(r => r.replaceAll(".", " ")));
  await undoAll(page, before);
});

test("what is typed counts when the next click is on a button of the panel, or on Save", async ({ page }) => {
  await openCaves(page);
  await page.keyboard.press("r");
  await setting(page, "Name").fill("soil");
  await page.locator("#rules").getByText("Draw it with rules").click();   // one click does both
  await page.waitForFunction(() => doc.kinds[1].auto && doc.kinds[1].name === "soil");
  await setting(page, "Name").fill("mud");
  await page.click("#save");
  await page.waitForFunction(() => !saving && !isDirty());
  expect(await saved(page, CAVES)).toContain('"name": "mud"');
});

test("a new enemy and a new type of object get their sprites", async ({ page }) => {
  await openStage(page, 1);
  await page.keyboard.press("o");
  await page.keyboard.press("r");
  await page.locator("#rules section", { has: page.locator("[name='Field enemy']") }).getByText("Add a choice").click();
  await page.locator("#rules").getByLabel("Choice new").fill("wasp");
  await page.locator("#rules").getByLabel("Choice new").press("Enter");
  await expect(page.locator("#rules .choice.chosen")).toHaveAttribute("data-choice", "wasp");
  await page.locator("#rules").getByLabel("Sheet").selectOption("sprites_b");
  const b = await page.locator("#rules .sheet canvas").boundingBox(), size = b.width / 8;
  await page.mouse.move(b.x + size * 2.5, b.y + size * 0.5);
  await page.mouse.down();
  await page.mouse.move(b.x + size * 3.5, b.y + size * 1.5);
  await page.mouse.up();
  expect(await page.evaluate(() => doc.objects.wave.fields.enemy.wasp)).toEqual({ sheet: "sprites_b", block: 2, size: [2, 2] });
  await page.locator("#rules").getByLabel("Choice fly").click();   // the name opens the sprite, too
  await expect(page.locator("#rules .choice.chosen")).toHaveAttribute("data-choice", "fly");
  await expect(page.locator("#rules").getByLabel("Choice fly")).toBeFocused();
  await click(page, 3, 5);
  await page.locator("#object select[name=enemy]").selectOption("wasp");
  expect((await list(page, "wave"))[0].enemy).toBe("wasp");
  await page.locator("#rules").getByTitle("Delete the choice wasp").click();
  expect((await list(page, "wave"))[0].enemy).toBe("beermat");   // the first choice

  await page.locator("#add").click();
  await answer(page, "Add", { Name: "door" });
  await expect(setting(page, "Name")).toHaveValue("door");
  await page.locator("#rules").getByLabel("Sheet").first().selectOption("stage_bar");
  await page.mouse.click(...await inSheet(page, "#rules", 4, 0));
  await page.locator("#rules").getByText("Add a number").click();
  await setting(page, "Field").fill("key");
  await setting(page, "Field").press("Enter");
  await setting(page, "Largest").fill("3");
  await setting(page, "Largest").press("Enter");
  await page.waitForFunction(() => doc.objects.door.fields.key?.[1] === 3);
  await click(page, 5, 5);
  expect(await list(page, "door")).toEqual([{ type: "door", x: 80, y: 80, key: 0 }]);
  expect(await page.evaluate(() => doc.objects.door)).toEqual({ snap: 16, sheet: "stage_bar", block: 4, fields: { key: [0, 3] } });
  await setting(page, "Name").fill("gate");
  await setting(page, "Name").press("Enter");
  await page.waitForFunction(() => doc.objects.gate);
  expect(await list(page, "gate")).toEqual([{ type: "gate", x: 80, y: 80, key: 0 }]);
  await page.locator("#rules").getByText("Delete gate").click();
  expect(await page.evaluate(() => [Object.keys(doc.objects), doc.levels[0].objects.some(o => o.type === "gate")])).toEqual([["wave", "checkpoint"], false]);
  await undoAll(page, stageText(1));
});

test("levels: renamed, resized on either side, added, copied, deleted", async ({ page }) => {
  await openStage(page, 1);
  const before = await rows(page), waves = await list(page, "wave");
  await page.click("#levels");
  await answer(page, "Apply", { Name: "bar", "Cells across": 226, "Cells down": 15, "Grow or cut at": "left and top" });
  let now = await rows(page);
  expect([now.length, now[0], now[1]]).toEqual([15, " ".repeat(226), "  " + before[0]]);
  expect((await list(page, "wave"))[0]).toMatchObject({ x: waves[0].x + 32, y: waves[0].y + 16 });
  await page.click("#levels");
  await answer(page, "Apply", { "Cells across": 40 });
  await expect(page.locator("#status")).toContainText("objects were outside");
  expect((await list(page, "wave")).length).toBe(waves.filter(w => w.x + 32 < 640).length);
  await page.click("#levels");
  await answer(page, "Duplicate");
  await expect(page.locator("#level option")).toHaveText(["bar", "bar 2"]);
  await expect(page.locator("#level")).toHaveValue("1");
  await click(page, 5, 5, "right");
  await page.click("#levels");
  await answer(page, "New level", { Name: "cellar", "Cells across": 20, "Cells down": 14 });
  await expect(page.locator("#level")).toHaveValue("2");
  expect(await rows(page)).toEqual(Array(14).fill(" ".repeat(20)));
  await page.click("#levels");
  await answer(page, "Delete");
  await expect(page.locator("#level option")).toHaveText(["bar", "bar 2"]);
  await page.click("#undo");
  await expect(page.locator("#level")).toHaveValue("2");
  await undoAll(page, stageText(1));
  await expect(page.locator("#level")).toBeHidden();
});

test("a new level keeps the numbers every level has", async ({ page }) => {
  await openCaves(page);
  await page.click("#levels");
  await answer(page, "New level", { Name: "cave 4" });
  expect(await page.evaluate(() => [level, doc.levels[1].name, doc.levels[1].values])).toEqual([1, "cave 4", { "gems needed": 10, seconds: 150 }]);
  await undoAll(page, cavesText);
});

test("from an empty folder to a level with every layer", async ({ page }) => {
  await page.evaluate(d => { window.__files = { "superdevkit.toml": btoa(""), "art/stage.png": d }; }, png.toString("base64"));
  await page.click("#open");
  await expect(page.locator("#errors")).toContainText("New file makes one");
  await page.click("#newFile");
  await opening(page, () => answer(page, "Create", { Name: "my level", "Cells across": 20 }));
  expect(await errors(page)).toEqual([]);
  const p = "assets/my_level.map.json";
  await expect(page.locator("#folder")).toContainText(p);
  await page.getByText("From the game's folder").click();      // the pictures come with a new file
  await answer(page, "Add");
  await expect(page.locator("#rules [data-name=stage]")).toBeVisible();
  await page.locator("#add").click();
  await answer(page, "Add", { Name: "wall" });
  await click(page, 2, 2);
  await page.getByText("Add a layer").click();
  await answer(page, "Add", { Layer: "Behind" });
  await answer(page, "Add");
  await expect(page.locator("#layers [data-layer]")).toHaveText(["Level", "Behind"]);
  expect(await page.evaluate(() => [doc.behind.speed, doc.behind.pictures[0].rows.length, doc.behind.pictures[0].rows[0].split(" ").length])).toEqual([0.5, 14, 16]);
  await setting(page, "Speed (1: the level's)").fill("2");
  await setting(page, "Speed (1: the level's)").press("Enter");
  await expect(page.locator("#status")).toContainText("needs a speed above 0 and up to 1");
  await setting(page, "Speed (1: the level's)").fill("0.25");
  await setting(page, "Speed (1: the level's)").press("Enter");
  await setting(page, "Blocks across").fill("8");
  await setting(page, "Blocks across").press("Enter");
  await page.waitForFunction(() => doc.behind.speed === 0.25 && doc.behind.pictures[0].rows[0].split(" ").length === 8);
  await page.locator("#rules").getByText("Add a picture").click();
  await answer(page, "Add", { "From cell": 10 });
  await expect(setting(page, "From cell")).toHaveValue("10");
  await page.getByText("Add a layer").click();                 // only the objects are missing
  await answer(page, "Add", { Name: "door" });
  await click(page, 4, 4);
  await expect(page.getByText("Add a layer")).toHaveCount(0);
  await page.keyboard.press("Control+s");
  await page.waitForFunction(() => !saving && !isDirty());
  const d = JSON.parse(await saved(page, p));
  expect(d.levels[0].objects).toEqual([{ type: "door", x: 64, y: 64 }]);
  expect(d.levels[0].rows[2]).toBe("  w" + " ".repeat(17));
  expect(d.behind.pictures.map(q => q.from)).toEqual([0, 10]);
  await opening(page, () => page.click("#open"));              // and it is a file the page takes
  expect(await errors(page)).toEqual([]);
});
