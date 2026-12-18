#!/usr/bin/env python3
"""Writes the project folders of studioProjectDiff into cases/: a superdevkit.toml each (and for the sprite
cases asset folders), one for each rule of the kit's TOML reader and of Project's checks, and some that pass
with every key. The gate reads each with the Java (tests/read/Read.java) and the Rust (examples/read.rs) and
compares what they print. The texts are ASCII: the gate compares what both print, and a JVM prints in the
system's encoding. Every case must end the same in both: none where the Java throws an exception other than
Project.Error (README.md lists those). Run it again after changing it; the folders are checked in."""

import os
import re
import shutil

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, 'cases')
ROOT = os.path.join(HERE, '../../..')
# the kit's repository from a case's folder (cases/NAME), for `kit`
KIT = '../../../../..'

with open(os.path.join(ROOT, 'build.gradle.kts')) as f:
    VERSION = re.search(r'version = "([0-9.]+)"', f.read()).group(1)
MAJOR = '.'.join(VERSION.split('.')[:2])

BASE = 'name = "g"\nsuperdevkit = "0.6"\nsources = ["src"]\n'
KITTED = f'name = "g"\nkit = "{KIT}"\nsources = ["src"]\n'

if os.path.isdir(OUT):
    shutil.rmtree(OUT)
os.makedirs(OUT)


def case(name, text, files=()):
    """A folder with this superdevkit.toml (bytes or text) and these files (empty)."""
    d = os.path.join(OUT, name)
    os.makedirs(d)
    with open(os.path.join(d, 'superdevkit.toml'), 'wb') as f:
        f.write(text if isinstance(text, bytes) else text.encode())
    for p in files:
        os.makedirs(os.path.dirname(os.path.join(d, p)), exist_ok=True)
        with open(os.path.join(d, p), 'w') as f:
            f.write('{}\n')


# the TOML reader
case('toml-every-form', '''# a comment
name = "g"          # after a value
superdevkit = '0.6'
sram = 1_024
sources = [
    "src",   # one
    'more',
]
include = []
[build]
before = ["echo \\"tab\\there\\" back\\\\ \\u0041"]
[ snes ]
defines = [ "A" , "B=1" ,]
[graphics]
tiles = ["x.png", { png = "y.png", name = "y_gfx" }]
mode7 = [{png="m.png",first=+33}]
''')
case('toml-empty-inline', BASE + '[graphics]\nmode7 = [{ }]\n')
case('toml-crlf', BASE.replace('\n', '\r\n') + '[sound]\r\nsfx = "s.json"   # x\r\n')
case('toml-no-newline-at-end', BASE + 'sram = 2')
case('toml-open-string', 'name = "g"\nkit = "open\n')
case('toml-open-string-at-end', 'name = "g\\')
case('toml-twice', BASE + 'sram = 1\nsram = 2\n')
case('toml-twice-inline', BASE + '[graphics]\ntiles = [{ png = "a", png = "b" }]\n')
case('toml-float', BASE + 'sram = 1.5\n')
case('toml-date', BASE + 'sram = 2026-12-18\n')
case('toml-bare-word', BASE + 'compiler = dampfr\n')
case('toml-array-comma', BASE + 'include = ["a" "b"]\n')
case('toml-array-open', BASE + 'include = ["a",\n')
case('toml-more', BASE + 'sram = 1 b\n')
case('toml-more-strip', BASE + 'sram = 1 \tb\x1c\x0b\n')
case('toml-table-twice', BASE + '[graphics]\n[graphics]\n')
case('toml-table-and-key', BASE + 'build = 1\n[build]\n')
case('toml-no-key', BASE + '= 3\n')
case('toml-no-key-at-end', BASE + '[')
case('toml-dotted', BASE + 'graphics.tiles = []\n')
case('toml-nested-table', BASE + '[graphics.more]\n')
case('toml-header-junk', BASE + '[graphics] tiles = []\n')
case('toml-header-open', BASE + '[graphics')
case('toml-no-equals', BASE + 'sram 2\n')
case('toml-no-value', BASE + 'sram =\n')
case('toml-no-value-at-end', BASE + 'sram = ')
case('toml-inline-open', BASE + '[graphics]\ntiles = [{ png = "a"\n]\n')
case('toml-inline-trailing-comma', BASE + '[graphics]\ntiles = [{ png = "a", }]\n')
case('toml-escape', BASE + 'kit = "x\\qy"\n')
case('toml-unicode-short', BASE + 'kit = "\\u12"\n')
case('toml-unicode-not-hex', BASE + 'kit = "\\u12g4"\n')
case('toml-literal-open', BASE + "kit = 'x\n")
case('toml-literal-two-lines', BASE + "kit = 'x\ny'\n")
case('toml-too-large', BASE + 'sram = 99999999999999999999\n')
case('toml-largest', BASE + 'sram = -9223372036854775808\n')
case('toml-underscore-wrong', BASE + 'sram = 1__0\n')
case('toml-plus-minus', BASE + 'sram = +-1\n')
case('toml-true', BASE + 'sram = true\n')

# Project: the top keys
case('project-unknown-key', BASE + 'colour = 1\n')
case('project-unknown-before-name', 'colour = 1\nname = "g g"\n')
case('project-no-name', 'superdevkit = "0.6"\nsources = ["src"]\n')
case('project-name-space', BASE.replace('"g"', '"g g"'))
case('project-name-empty', BASE.replace('"g"', '""'))
case('project-name-number', BASE.replace('"g"', '1'))
case('project-no-version', 'name = "g"\nsources = ["src"]\n')
case('project-version-word', BASE.replace('0.6', 'six'))
case('project-version-four', BASE.replace('0.6', '0.6.1.2'))
case('project-version-one', BASE.replace('0.6', '1'))
case('project-version-three', BASE.replace('0.6', '0.12.1'))
case('project-version-major', BASE.replace('0.6', MAJOR))
case('project-version-current', BASE.replace('0.6', VERSION))
case('project-kit', KITTED + 'superdevkit = "0.1"\n')
case('project-kit-nowhere', 'name = "g"\nkit = "nowhere"\nsources = ["src"]\n')
case('project-kit-number', 'name = "g"\nkit = 3\nsources = ["src"]\n')
case('project-compiler-gcc', 'compiler = "gcc"\n' + BASE)
case('project-compiler-number', 'compiler = 1\n' + BASE)
case('project-compiler-dampfr', 'compiler = "dampfr"\n' + BASE)
case('project-sram-large', BASE + 'sram = 40000\n')
case('project-sram-negative', BASE + 'sram = -1\n')
case('project-sram-string', BASE + 'sram = "8"\n')
case('project-sram-most', BASE + 'sram = 32768\n')
case('project-sources-empty', BASE.replace('["src"]', '[]'))
case('project-sources-string', BASE.replace('["src"]', '"src"'))
case('project-sources-number', BASE.replace('["src"]', '["src", 1]'))
case('project-sources-files', BASE.replace('["src"]', '["src/main.c", "src/more.c", "./lib/x.c", "a/../b", "top.c"]'))
case('project-include', BASE + 'include = ["inc", "src/x/../y"]\n')
case('project-include-string', BASE + 'include = "inc"\n')

# [graphics]
case('graphics-every-mode', BASE + '''[graphics]
palette = ["p/pal.png"]
tiles8 = ["t/eight.png"]
mode7 = ["m/seven.png", { png = "m/eighty.png", first = 255 }, { png = "m/x.png", name = "nine", first = 1 }]
tiles2 = [{ png = "t/two.png", name = "two_gfx" }]
tiles = ["t/one.png", "noext", "dir.png/pic.png", "trailing/"]
''')
case('graphics-not-table', BASE + 'graphics = 1\n')
case('graphics-unknown', BASE + '[graphics]\ntile = []\n')
case('graphics-not-array', BASE + '[graphics]\ntiles = "a.png"\n')
case('graphics-entry-number', BASE + '[graphics]\ntiles = [1]\n')
case('graphics-entry-array', BASE + '[graphics]\ntiles = [["a.png"]]\n')
case('graphics-no-png', BASE + '[graphics]\ntiles = [{ name = "x" }]\n')
case('graphics-png-number', BASE + '[graphics]\ntiles = [{ png = 1 }]\n')
case('graphics-first-in-tiles', BASE + '[graphics]\ntiles = [{ png = "a.png", first = 2 }]\n')
case('graphics-no-c-name', BASE + '[graphics]\ntiles = ["a/x-y.png"]\n')
case('graphics-upper-ext', BASE + '[graphics]\ntiles = ["a/x.PNG"]\n')
case('graphics-name-bad', BASE + '[graphics]\npalette = [{ png = "a.png", name = "1x" }]\n')
case('graphics-first-0', BASE + '[graphics]\nmode7 = [{ png = "m.png", first = 0 }]\n')
case('graphics-first-256', BASE + '[graphics]\nmode7 = [{ png = "m.png", first = 256 }]\n')
case('graphics-first-string', BASE + '[graphics]\nmode7 = [{ png = "m.png", first = "2" }]\n')
case('graphics-two-called-x', BASE + '[graphics]\ntiles = ["a/x.png"]\npalette = ["b/x.png"]\n')
case('graphics-mode7-before-tiles', BASE + '[graphics]\ntiles = [1]\nmode7 = [2]\n')

# [levels]
case('levels-maps', BASE + '[levels]\nmaps = ["a/stage1.map.json", { map = "a/2.json", name = "caves" }, "b/x.json", "c/y.map.json.map.json"]\n')
case('levels-not-table', BASE + 'levels = []\n')
case('levels-not-array', BASE + '[levels]\nmaps = "a/s.map.json"\n')
case('levels-no-map', BASE + '[levels]\nmaps = [{ name = "x" }]\n')
case('levels-entry-number', BASE + '[levels]\nmaps = [7]\n')
case('levels-unknown', BASE + '[levels]\nmap = []\n')
case('levels-entry-unknown', BASE + '[levels]\nmaps = [{ map = "a", file = "b" }]\n')
case('levels-no-c-name', BASE + '[levels]\nmaps = ["a/1.map.json"]\n')
case('levels-taken-by-picture', BASE + '[graphics]\ntiles = ["a/Maze.png"]\n[levels]\nmaps = ["a/maze.map.json"]\n')
case('levels-taken-twice', BASE + '[levels]\nmaps = ["a/s.map.json", "b/s.map.json"]\n')
case('levels-taken-by-sound', BASE + '[sound]\nsfx = "s.json"\n[levels]\nmaps = ["a/SFX.map.json"]\n')
case('levels-taken-by-music', BASE + '[sound]\nmusic = ["t.ogg"]\n[levels]\nmaps = ["a/music.map.json"]\n')

# [assets] and the sprite files in its folders
SPRITES = ['a/more/hero.sprite.json', 'a/.old/old.sprite.json', 'a/more/.hidden.sprite.json',
           'a/bad-name.sprite.json', 'a/zed.sprite.json', 'a/other.json', 'b/hero2.sprite.json']
case('assets-sprites', KITTED + '[assets]\nfolders = ["a", "./b", "nope"]\n[graphics]\ntiles = ["a/maze.png"]\n', SPRITES)
case('assets-alone', 'name = "g"\nsuperdevkit = "0.6"\n[assets]\nfolders = ["a/"]\n', SPRITES)
case('assets-twice', BASE + '[assets]\nfolders = ["a", "a/../a"]\n', SPRITES)
case('assets-sprite-and-picture', BASE + '[assets]\nfolders = ["a"]\n[graphics]\ntiles = ["b/hero.png"]\n', SPRITES)
case('assets-two-heroes', BASE + '[assets]\nfolders = ["a", "c"]\n', SPRITES + ['c/hero.sprite.json'])
case('assets-empty', BASE + '[assets]\nfolders = []\n')
case('assets-unknown', BASE + '[assets]\nfolder = ["a"]\n')
case('assets-picture-called-assets', BASE + '[graphics]\ntiles = ["a/assets.png"]\n[assets]\nfolders = ["a"]\n')
case('assets-nothing-to-build', 'name = "g"\nsuperdevkit = "0.6"\n')

# [sound]
case('sound-every-key', BASE + '[sound]\nsfx = "a/sfx/sfx.json"\nmusic = ["a/music/title.ogg", { file = "a/music/1-boss.xm", name = "boss" }, "a/s/Song.ZIP", { file = "noext" }, "a.b/c"]\n')
case('sound-unknown', BASE + '[sound]\nvoices = 2\n')
case('sound-sfx-number', BASE + '[sound]\nsfx = 1\n')
case('sound-music-not-array', BASE + '[sound]\nmusic = 1\n')
case('sound-music-entry-number', BASE + '[sound]\nmusic = [1]\n')
case('sound-music-no-file', BASE + '[sound]\nmusic = [{ name = "x" }]\n')
case('sound-music-entry-unknown', BASE + '[sound]\nmusic = [{ file = "x.ogg", loop = true }]\n')
case('sound-music-no-c-name', BASE + '[sound]\nmusic = ["a/1.ogg"]\n')
case('sound-music-two-names', BASE + '[sound]\nmusic = ["a/x.ogg", "b/X.wav"]\n')
case('sound-music-two-files', BASE + '[sound]\nmusic = [{ file = "a/t.ogg", name = "one" }, { file = "b/t.ogg", name = "two" }]\n')
case('sound-music-255', BASE + '[sound]\nmusic = [' + ', '.join(f'"m/t{i}.ogg"' for i in range(255)) + ']\n')
case('sound-music-256', BASE + '[sound]\nmusic = [' + ', '.join(f'"m/t{i}.ogg"' for i in range(256)) + ']\n')
case('sound-picture-called-sfx', BASE + '[graphics]\ntiles = ["a/sfx.png"]\n[sound]\nsfx = "s.json"\n')

# [build] and the defines of the targets
case('build-before', BASE + '[build]\nbefore = ["./make_levels.sh", "python3 x.py --out src"]\n')
case('build-unknown', BASE + '[build]\nafter = ["x"]\n')
case('build-before-string', BASE + '[build]\nbefore = "x"\n')
case('defines-every-target', BASE + '[snes]\ndefines = ["SNES_ONLY"]\n[desktop]\ndefines = ["DEV_TOOLS", "LEVELS=3", "EMPTY=", "_U=a=b"]\n[web]\ndefines = []\n')
case('defines-space', BASE + '[desktop]\ndefines = ["A B"]\n')
case('defines-value-space', BASE + '[web]\ndefines = ["A=1 2"]\n')
case('defines-quote', BASE + '[snes]\ndefines = ["A=\\"x\\""]\n')
case('defines-tab', BASE + '[snes]\ndefines = ["A=\\tx"]\n')
case('defines-digit', BASE + '[snes]\ndefines = ["1A"]\n')
case('defines-unknown', BASE + '[snes]\ndefine = ["A"]\n')
case('defines-not-table', BASE + 'web = 1\n')
case('defines-not-strings', BASE + '[desktop]\ndefines = [1]\n')
