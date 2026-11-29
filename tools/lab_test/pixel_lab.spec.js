// The tests of tools/pixel_lab.html in a real browser (Chromium, headless): loading a picture,
// every preset, the limits of the palette, transparency and outlines, merging tiles, the recipe,
// and at the end the PNG it saves, converted by the installed `superdevkit png` into the same
// palette. README.md in this folder says how to run them.
const { test, expect } = require("@playwright/test");
const fs = require("fs");
const os = require("os");
const path = require("path");
const { execFileSync } = require("child_process");

const ROOT = path.resolve(__dirname, "../..");
const LAB = "file://" + path.join(ROOT, "tools/pixel_lab.html");
const CLI = path.join(ROOT, "build/install/superdevkit/bin/superdevkit");

let errors;
test.beforeEach(async ({ page }) => {
  errors = [];
  page.on("pageerror", e => errors.push(e.message));
  page.on("console", m => { if (m.type() === "error") errors.push(m.text()); });
  await page.goto(LAB);
});
test.afterEach(() => expect(errors).toEqual([]));

/* Waits until the page has computed a result for the current settings. */
async function settle(page) {
  await page.waitForFunction(() => window.pixelLab.result);
  await page.waitForTimeout(150);
}
/* Sets settings directly and computes at once. */
async function set(page, s) {
  await page.evaluate(s => { Object.assign(pixelLab.S, s); pixelLab.syncUI(); pixelLab.run(); }, s);
}
/* What the result is made of: size, palette, the indices used, tiles. */
function summary(page) {
  return page.evaluate(() => {
    const r = pixelLab.result;
    return { w: r.w, h: r.h, n: r.pal.n, cap: r.cap, useTrans: r.useTrans, tiles: r.tiles, tilesBefore: r.tilesBefore,
             rgb: r.pal.cols.map(c => c.rgb), c5: r.pal.cols.map(c => c.c5),
             max: Math.max(...r.idx), min: Math.min(...r.idx), transparent: r.idx.filter(v => v < 0).length };
  });
}
/* A picture made in the page: a red disc with a dark rim on a transparent ground. */
async function transparentPicture(page) {
  await page.evaluate(() => new Promise(done => {
    const c = document.createElement("canvas"); c.width = 200; c.height = 200; const x = c.getContext("2d");
    const g = x.createRadialGradient(80, 80, 5, 100, 100, 90); g.addColorStop(0, "#ffc0c0"); g.addColorStop(1, "#801020");
    x.fillStyle = g; x.beginPath(); x.arc(100, 100, 90, 0, 7); x.fill();
    const img = new Image(); img.onload = () => { pixelLab.setImage(img, "disc.png"); done(); }; img.src = c.toDataURL();
  }));
}

test("a picture opened through the file dialog is converted", async ({ page }) => {
  const chooser = page.waitForEvent("filechooser");
  await page.click("#btnOpen");
  await (await chooser).setFiles(path.join(ROOT, "examples/hello/assets/ball_gfx.png"));
  await settle(page);
  await expect(page.locator("#views")).toBeVisible();
  await expect(page.locator("#drop")).toBeHidden();
  const s = await summary(page);
  expect(s.w % 8).toBe(0); expect(s.h % 8).toBe(0);
  await expect(page.locator("#stats")).toContainText(`${s.w}×${s.h}`);
});

test("every preset keeps the picture within the palette and 15-bit colours", async ({ page }) => {
  await page.click("#btnTest"); await settle(page);
  for (const preset of ["technisch", "sprite", "hintergrund", "weich"]) {
    await page.selectOption("#preset", preset); await page.waitForTimeout(300);
    const s = await summary(page);
    expect(s.n, preset).toBeGreaterThan(1);
    expect(s.n, preset).toBeLessThanOrEqual(s.cap);
    expect(s.max, preset).toBeLessThan(s.n);
    expect(s.cap + (s.useTrans ? 1 : 0), preset).toBe(16);
    for (const [i, c] of s.rgb.entries()) for (let k = 0; k < 3; k++) expect(c[k], preset).toBe((s.c5[i][k] << 3) | (s.c5[i][k] >> 2));
  }
});

test("the presets look different: ramps, dither and merged tiles take effect", async ({ page }) => {
  await page.click("#btnTest"); await settle(page);
  await page.selectOption("#preset", "technisch"); await page.waitForTimeout(300);
  const tech = await summary(page);
  await page.selectOption("#preset", "hintergrund"); await page.waitForTimeout(300);
  const bg = await summary(page);
  expect(bg.tilesBefore).toBeLessThan(tech.tiles);     // ordered dither and ramps repeat, error diffusion does not
  expect(bg.tiles).toBeLessThan(bg.tilesBefore);        // the preset merges similar tiles
  expect(await page.locator("#pal .ramp").count()).toBeGreaterThanOrEqual(5);
});

test("bits per pixel limit the palette", async ({ page }) => {
  await page.click("#btnTest"); await settle(page);
  await set(page, { bpp: "2", index0: "color" });
  let s = await summary(page);
  expect(s.n).toBeLessThanOrEqual(4); expect(s.transparent).toBe(0);
  await set(page, { bpp: "8", palMode: "kmeans", colors: 200, dither: "none" });
  s = await summary(page);
  expect(s.n).toBeGreaterThan(16); expect(s.n).toBeLessThanOrEqual(200);
});

test("transparency takes index 0 and the outline goes round the shape", async ({ page }) => {
  await transparentPicture(page); await settle(page);
  await set(page, { w: 64, dither: "none", despeckle: 0, outlineOuter: false, outlineInner: 0 });
  const plain = await summary(page);
  expect(plain.useTrans).toBe(true); expect(plain.cap).toBe(15); expect(plain.transparent).toBeGreaterThan(0);
  await set(page, { outlineOuter: true, outlineColor: "global" });
  const rim = await page.evaluate(() => {
    const r = pixelLab.result, { w, h, idx, pal } = r;
    let darkest = 0; for (let i = 1; i < pal.n; i++) if (pal.L[i] < pal.L[darkest]) darkest = i;
    let edge = 0, dark = 0;
    for (let y = 1; y < h - 1; y++) for (let x = 1; x < w - 1; x++) {
      const i = y * w + x; if (idx[i] < 0) continue;
      if (idx[i - 1] < 0 || idx[i + 1] < 0 || idx[i - w] < 0 || idx[i + w] < 0) { edge++; if (idx[i] === darkest) dark++; }
    }
    return { edge, dark };
  });
  expect(rim.edge).toBeGreaterThan(20);
  expect(rim.dark / rim.edge).toBeGreaterThan(0.6);   // pixel-perfect leaves the corners of the L shapes
});

test("an edited colour stays until the palette is computed again", async ({ page }) => {
  await page.click("#btnTest"); await settle(page);
  await page.evaluate(() => { document.getElementById("colorPick").click = () => {}; });
  await page.locator("#pal .sw:not(.t)").first().click();
  await page.evaluate(() => { const p = document.getElementById("colorPick"); p.value = "#ff00ff"; p.dispatchEvent(new Event("input")); });
  await page.waitForTimeout(200);
  expect((await summary(page)).c5).toContainEqual([31, 0, 31]);
  await set(page, { dither: "bayer8" });                 // not a palette setting: the edit stays
  expect((await summary(page)).c5).toContainEqual([31, 0, 31]);
  await set(page, { hueShift: 0.9 });                     // a palette setting: computed again
  expect((await summary(page)).c5).not.toContainEqual([31, 0, 31]);
});

test("the snapshot B and the view options", async ({ page }) => {
  await page.click("#btnTest"); await settle(page);
  await page.click("#btnSnap");
  await expect(page.locator("#vSnap")).toBeVisible();
  await page.click("#crt"); await page.click("#grid"); await page.click("#showOrig");
  await expect(page.locator("#vOrig")).toBeHidden();
  await page.click("#btnSnapClear");
  await expect(page.locator("#vSnap")).toBeHidden();
  await page.locator("#cRes").hover();
  await expect(page.locator("#hover")).toContainText("Index");
});

test("a recipe saved and loaded again restores the settings", async ({ page }) => {
  await page.click("#btnTest"); await settle(page);
  await page.selectOption("#preset", "sprite"); await page.waitForTimeout(300);
  const before = await page.evaluate(() => ({ ...pixelLab.S }));
  const dl = page.waitForEvent("download");
  await page.click("#btnRecipe");
  const file = path.join(os.tmpdir(), `pixel_lab_${process.pid}.pixel.json`);
  await (await dl).saveAs(file);
  const recipe = JSON.parse(fs.readFileSync(file, "utf8"));
  expect(recipe.settings).toEqual(before);
  expect(recipe.source.name).toBe("test_picture.png");
  await page.selectOption("#preset", "technisch"); await page.waitForTimeout(300);
  const chooser = page.waitForEvent("filechooser");
  await page.click("#btnLoadRecipe");
  await (await chooser).setFiles(file);
  await page.waitForTimeout(300);
  expect(await page.evaluate(() => ({ ...pixelLab.S }))).toEqual(before);
  fs.rmSync(file);
});

test("the saved PNG converts with superdevkit png into the palette the Lab shows", async ({ page }) => {
  test.skip(!fs.existsSync(CLI), "the distribution is not installed (./gradlew installDist)");
  await transparentPicture(page); await settle(page);
  await set(page, { w: 32 });
  const s = await summary(page);
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "pixel_lab_"));
  const dl = page.waitForEvent("download");
  await page.click("#btnPng");
  const download = await dl;
  expect(download.suggestedFilename()).toBe("disc_gfx.png");
  const png = path.join(dir, "disc_gfx.png");
  await download.saveAs(png);
  execFileSync(CLI, ["png", "tiles", png, "disc", dir]);
  const c = fs.readFileSync(path.join(dir, "disc.c"), "utf8"), h = fs.readFileSync(path.join(dir, "disc.h"), "utf8");
  expect(h).toContain(`#define DISC_TILE_COUNT ${(s.w / 8) * (s.h / 8)}`);
  const bytes = c.match(/disc_pal\[\d+\] = \{([^}]*)\}/)[1].match(/0x[0-9A-F]{2}/g).map(v => parseInt(v, 16));
  const words = []; for (let i = 0; i < bytes.length; i += 2) words.push(bytes[i] | (bytes[i + 1] << 8));
  const expected = [0].concat(s.c5.map(([r, g, b]) => r | (g << 5) | (b << 10)));
  expect(words.slice(0, expected.length)).toEqual(expected);
  fs.rmSync(dir, { recursive: true });
});
