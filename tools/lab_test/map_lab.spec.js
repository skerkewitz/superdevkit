// The tests of tools/map_lab.html in a real browser (Chromium, headless), on the level files of
// examples/catchme and examples/steinschlag: opening, painting, undoing and saving. README.md in this folder says how to
// run them.
//
// "Open game folder" gets a stand-in for the File System Access API (window.__files, path to
// base64); the fallback of other browsers opens the real folder through Playwright's file chooser.
const { test, expect } = require("@playwright/test");
const fs = require("fs");
const path = require("path");

const ROOT = path.resolve(__dirname, "../..");
const LAB = "file://" + path.join(ROOT, "tools/map_lab.html");
const GAME = path.join(ROOT, "examples/catchme");
const MAP = "assets/maze.map.json", SHEET = "assets/maze_gfx.png";
const mapText = fs.readFileSync(path.join(GAME, MAP), "utf8");
const sheet = fs.readFileSync(path.join(GAME, SHEET));

test.beforeEach(async ({ page }) => {
  await page.addInitScript(() => {
    const bytes = s => Uint8Array.from(atob(s), c => c.charCodeAt(0));
    const disk = () => new Promise(done => setTimeout(done, window.__disk || 0));   // how slow it is, in ms
    const missing = () => new DOMException("not found", "NotFoundError");
    const file = p => ({
      kind: "file",
      getFile: async () => { await disk(); return new File([bytes(window.__files[p])], p); },
      createWritable: async () => {
        let text = "";
        return { write: async t => { text += t; }, close: async () => { await disk(); window.__files[p] = btoa(text); } };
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
      getFileHandle: async name => { if (!(prefix + name in window.__files)) throw missing(); return file(prefix + name); },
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
  const all = { "superdevkit.toml": "", [MAP]: mapText, [SHEET]: sheet, ...files };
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

// Until the build makes the game's tables from the level file, the maze is in both.
test("the level file of CatchMe holds the maze of maze.c", () => {
  const c = fs.readFileSync(path.join(GAME, "src/maze.c"), "utf8");
  const layout = /LAYOUT\[MAZE_H\] = \{(.*?)\};/s.exec(c)[1];
  expect(JSON.parse(mapText).levels[0].rows).toEqual([...layout.matchAll(/"(.*)"/g)].map(m => m[1]));
});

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
  doc.levels[0].objects = [{ kind: "mouse", x: 7, y: 8 }];
  await open(page, { [MAP]: JSON.stringify(doc) });
  await click(page, 1, 3, "right");
  await page.keyboard.press("Control+s");
  await expect(page.locator("#save")).toBeDisabled();
  expect(JSON.parse(await saved(page)).levels[0].objects).toEqual(doc.levels[0].objects);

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
  const other = mapText.replace('"maze",\n      "rows"', '"changed",\n      "rows"');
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

// Until the build makes the game's tables from the level file, the caves are in both.
test("the level file of Steinschlag holds the caves of cave.c", () => {
  const c = fs.readFileSync(path.join(CAVES_DIR, "src/cave.c"), "utf8");
  const maps = /MAPS\[.*?= \{(.*?)\n\};/s.exec(c)[1], numbers = n => new RegExp(n + "\\[CAVES\\]\\s*= \\{(.*?)\\}").exec(c)[1].split(",").map(Number);
  const levels = JSON.parse(cavesText).levels;
  expect(levels.flatMap(l => l.rows)).toEqual([...maps.matchAll(/"(.*)"/g)].map(m => m[1]));
  expect(levels.map(l => l.values["gems needed"])).toEqual(numbers("NEEDED"));
  expect(levels.map(l => l.values.seconds)).toEqual(numbers("SECONDS"));
});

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
