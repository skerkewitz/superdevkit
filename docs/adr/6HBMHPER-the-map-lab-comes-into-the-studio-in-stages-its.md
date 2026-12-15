# ADR-6HBMHPER: The Map Lab comes into the studio in stages, its looks from a Rust port of the level converter

**Context.** After the BRR Lab (ADR-6HBDC88Z) the Map Lab is the next lab to move into the studio
(ADR-6HB88C5F). `tools/map_lab.html` is one page of about 2,000 lines with some 60 browser tests: painting,
undo, the layer behind, objects, the rules of auto-tiling, palettes, new pictures, kinds and levels. It carries
its own copy of the rules that choose how a cell looks (ruleFor, variant and drawCell), which a test of the Lab
compares with the build's converter, `superdevkit map` (`cli/src/main/java/superdevkit/map/MapToC.java`). The
studio's server is Rust and cannot call the Java.

**Decision.** The converter is ported to Rust as the crate `superdevkit-map` in the server's workspace
(`server/map`), with the kit's PNG reader, and the studio takes the look of every cell from it. The page is
rewritten for the studio's React app in stages, one pull request each:

1. The converter and the API: `POST /api/map/looks` (the build's verdict on a level file, the text being edited
   or the file's, and the look of every cell) and `GET /api/map/picture` (a picture's size, palette and pixels).
2. A Maps view with an explorer of the level files, and the editor's core: painting, filling, erasing, undo,
   saving, the kinds and the numbers of a level.
3. The layer behind and the objects.
4. The rules of auto-tiling, the colours, and new pictures, kinds, types and levels.

How the crate is held to the Java is the sound converter's way (ADR-6HBDC88Z):

- It gives the Java's header and messages, word for word and in the same order. The Gradle task
  `studioMapDiff` runs `superdevkit map` and `superdevkit-map` on every example's level files and on the
  cases in `server/map/tests/cases` (the Java test's level and its mistakes, and more), and compares what they
  print and write. It is part of `./gradlew build`.
- The looks of `tiles` and `edges`, which the header leaves to the game, are the Lab's drawCell, and a test
  holds the looks of the other kinds to those in the header.
- The JSON reader moves out of the sound converter into a crate of its own, `superdevkit-json`, which both use.

**Alternatives.**

- The page keeps the rules in TypeScript, held to the Rust by a test: no wait for the server while painting,
  but a second copy of the rules in the studio, which ADR-6HB88C5F wants gone. A request on this machine takes
  milliseconds, and the painted kind shows at once while its look follows.
- The Lab's page embedded in the studio as it is, on the studio's files instead of the browser's folder: every
  feature at once, but two ways of building pages in one app, and the copy of the rules stays.
- The server runs `superdevkit map` for every change: a JVM start a stroke, and the command writes a header,
  not the looks of the cells.

**Consequences.** Two converters until the build is Rust; a change to the format or the header is made in both,
and the build fails until they agree. Where the Java fails with an exception (a type of object that is no
object, with objects of it), the Rust names the mistake; no case compares those. `tools/map_lab.html` stays the
whole editor until the fourth stage, and for the release as long as the release does not ship the studio.
