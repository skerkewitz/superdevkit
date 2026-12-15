# Brainstorm: the studio's asset model, and behaviour that compiles to C

2026-12-16. The studio had grown lab by lab: the editor, the BRR Lab, the first two stages of the
Map Lab. While trying the Map Lab, the user found that the parts felt separate, with no clear
vision behind them. The session asked what the studio is for, and what model of a game it should
offer. Nothing in the repository was changed during the session; the facts about the code were
read from it (develop at d27f2528, with #273 merged and #275 open).

## Problem

Someone who wants to make a classic SNES game (a platformer, an RPG, a shoot 'em up) has to write
all of it in C today. The person the studio is for is concrete: a friend of the user's who is a
good pixel artist and loves retro games, knows what the SNES can do, and does not program and
never will, because it is not how he thinks and he finds it boring. The moment he hears "you
cannot do that" or "you would need to learn C", he is out.

He needs building blocks that build on each other: an image becomes tiles, sprites and palettes;
sprites become animations; animations become actors (the player, the enemies); a map holds tile
layers, spawn points and triggers. And he needs a way to make behaviour from structured choices
instead of code: the level's logic ("if the player touches the door and has the key, open it") and
the actors' behaviour, a boss's attack pattern included. The model the user has in mind is the
trigger editors of StarCraft and Age of Mythology, "if <unit> is <condition> then <statement>",
made of drop-down boxes. Game Maker is the comparison, with C++'s rule: take only what you need,
and what you take does not slow you down.

Constraints:

1. The studio is never required. Everything is plain text files that the build reads without it.
   An expert, or an AI writing a game in C, ignores the studio, and the five examples stay as they
   are, written without it.
2. Every part is optional: a map without triggers, sprites without actors, actors whose behaviour
   is written in C, triggers handled entirely in a game's own code.
3. Never worse than hand-written. Nothing is interpreted while the game runs; every piece compiles
   to C and is measured in cycles and bytes against hand-written code. A user must never have to
   choose between an easy game that is slow and limited, and doing it all in C.
4. A one-way way out: the project can be compiled to C, after which the user owns plain C and
   cannot bring changes back into the studio.
5. It has to feel like crafting. He makes every choice; nothing generates the game for him. This
   is also why the studio is worth having next to an AI that could write the game: a game an AI
   wrote is "a game the AI wrote for me", not "my game".
6. Out of scope for now: levels generated while the game runs (the planned roguelike keeps its own
   generator; showing and tuning it in the studio may come later), dialogue and inventory.

The genres in view are the classic SNES ones, as in the examples CatchMe, Steinschlag and Er-Tüp,
in Blubber Blasen, and in the planned roguelike RPG. Chess is an outlier.

## Who is affected

- **The pixel artist who does not program.** He is the user the studio is built for. Everything
  must be reachable by clicking and choosing, and nothing may end in "you need C".
- **The expert, and the AI that writes a game in C.** They do not use the studio and must not be
  hindered by it. For them the asset files must be readable text, and the generated headers
  usable from hand-written C.
- **An artist and a programmer working together** (the user and his friend). When the menus end,
  the programmer should be able to extend them without the artist leaving the studio.
- **Each genre stresses the model differently.** A shoot 'em up has many simple objects at once
  (Er-Tüp: up to 16 enemies, 16 bullets, shots, items and particles), so the cost per object
  counts. A platformer has few actors but complex movement against tiles (slopes, ladders, one-way
  platforms). An RPG has many characters, most of them idle or off screen, and most of its state
  outside the actors: flags, inventory, dialogue. Triggers therefore need game state to test and
  change, as StarCraft's switches and counters were.

## Shared background

**How assets become C today.** `superdevkit.toml` lists the assets: pictures under `[graphics]`,
level files under `[levels]`, `sfx.json` under `[sound]`. The build converts each into C data in
`build/gen/`. A level file becomes a header of macros, as "superdevkit build makes a header of
macros from a level file, and the game its tables from them" (ADR-6H6C4G77) says: the build
supplies the data, the game decides its layout. Every idea below keeps that principle: the build
writes data and plain C functions, and nothing is interpreted while the game runs. The console API
follows the same rule one level down: a core that reaches the hardware directly, every convenience
an optional layer that a game calls only if it wants it (ADR-6FNPPCSX).

**The speed to beat.** Er-Tüp keeps its objects in fixed tables (`enemies[16]`, `bullets[16]`,
...) of one 14-byte struct, `Obj` (position, speed, `kind`, `state`, `timer`, `hp`, `anim`,
`flags`; [ertuep.h](../../examples/ertuep/src/ertuep.h)). A `switch (e->kind)` in
[objects.c](../../examples/ertuep/src/objects.c) moves each object through a small state machine.
Whatever the studio generates has to be at least this fast.

**Common to all ideas.** One small text file per asset (`player.actor.json`, `walk.anim.json`),
naming the assets it uses, as Godot and GameMaker 2.3 store theirs: git merges it, people and AIs
read it, the build follows the references and shares what can be shared, such as a palette used by
several sprites. The preview is Rachael in the studio's Game tab, which works today: Rachael is the
SNES rebuilt in portable C, and `superdevkit build web` already compiles it to WebAssembly.

## Ideas

**1. Event sheets compiled to C** (the user's idea). Behaviour is rows of "conditions → actions",
every part a drop-down: "Player · touches · Coin" → "Destroy it, add 10 to Score, play sound
`coin`". There is one sheet per actor kind and one per level. Each entry is a small piece of C
with holes for its arguments; the build fills the holes and writes one function per actor kind
(`static void bat_tick(Actor *a) { if (...) { ... } }`), called from a generated `switch`.
Conditions that only make sense once or in one place are prepared by the build: "player enters
area" triggers are sorted by position, so each frame checks only those near the camera.
*Why:* Klik & Play and Construct let people who never programmed finish real games this way, and
one tool covers level logic and behaviour.

**2. Ready-made behaviours with numbers.** A library of behaviours, each a hand-written, measured C
module: platformer movement, eight directions, bullet, sine wave, follow a path, turret, chase the
player. An actor kind picks one or two and sets their numbers (jump height, speed, acceleration).
Only the behaviours a game uses are compiled in. Construct calls them behaviours, Unity components.
*Why:* a jumping character in two minutes, moving as well as an expert's because an expert wrote
it.

**3. State machines per actor kind.** An actor kind is a graph of states (idle, walk, attack, hurt,
dead), drawn as boxes and arrows. Each state has an animation, a behaviour from idea 2 and event
rows from idea 1; the arrows carry conditions ("the timer ran out", "the player is closer than 64
pixels", "hp is 0"). It compiles to what Er-Tüp does by hand: a `state` byte and a `switch`.
*Why:* boss strategies are state machines, and so is every hand-written actor in the examples.
Boxes and arrows suit someone who thinks in pictures.

**4. Timelines, a tracker for waves and bosses.** What happens over time is written as rows of
frames, as in a music tracker: "frame 0: three flies from the right; frame 60: the stein, along
path A; frame 200: wait until all are gone". The same works for a boss phase or a cut scene.
Flight paths are drawn as curves on the map. The build turns a timeline into a table that a few
dozen bytes of C walk through.
*Why:* shoot 'em ups are built this way (Er-Tüp's waves are a timeline, written in C), and it is
the most visual way to choreograph.

**5. Actor structs generated per game: common fields and custom ones.** The user defines pools
with a size ("enemies: 16", "bullets: 24", "player: 1"); each actor kind belongs to one pool. The
build collects the fields a pool needs: those every actor has (position, kind, state), those its
behaviours declare (platformer movement needs `vy` and `on_ground`), and custom numbers the user
adds ("phase, 0 to 3"). A number's range picks its C type. The build writes one struct of exactly
that size per pool and checks the total against the WRAM budget.
*Why:* common fields plus a few custom ones, without a generic struct that wastes bytes; each pool
looks as a pro would write it.

**6. The menus are annotated C.** Every condition and action in the drop-downs is a plain C
function in a library, with a comment that declares it: `/* @action Move {actor} towards {target}
at {speed} */`. The studio reads the comments to build its menus; a programmer adds an entry by
writing one function with such a comment, in the project or in a shared package. GDevelop's
extensions and RPG Maker's plugins work this way.
*Why:* when the artist needs something the menus cannot do, the programmer writes one function
and the artist gets a new entry, without leaving the studio and without touching C.

**7. Ejecting one actor instead of the whole project.** Any actor kind or level sheet can say
"written in C: `boss.c`". The build calls that function instead of generating one; the rest stays
in the studio. It complements the project-wide way out of constraint 4.
*Why:* one hard boss no longer forces the whole game out of the studio.

**8. Genre templates as hand-written engines** (dropped). The studio starts from a genre, each a
complete engine in C at Er-Tüp's quality with slots for assets, numbers and events, as the
Shoot-'Em-Up Construction Kit (1987) and RPG Maker work. It shrinks "any 2D game" to three genres
done very well. The user liked templates, but not as sealed engines.

**8′. Templates as starter projects built from the studio's own parts.** A "platformer template"
is a small, finished game made with ideas 1 to 7. Every piece of it is open, so the user changes
what he likes.
*Why:* no empty page, and if a template matches the hand-written game's frame time, it proves
constraint 3.

**9. The artist talks, the studio writes the events** (dropped). He describes a behaviour in
words, and an AI in the studio turns it into event rows and states, never raw C, which he then
reads and adjusts. Dropped: the friend has no AI subscription, and it works against constraint 5:
if an AI makes the game, it does not feel like his.

**10. Data only, behaviour in C** (optional, later). The studio does assets, animations, maps,
spawn points and triggers as data; a programmer writes behaviour in C against the generated
headers. First dropped, because without behaviour third-party tools would do and the studio would
not be needed; then kept as an option for later. As an option it is constraint 2 and idea 7 at the
scale of a project, and its data layer is what every other idea stands on.

## Ratings

| Idea | Realistic? | Cost (time) | Fragility | Fully solves it? | Works for others? | New problems | Reversible? | Fits the plans? |
|---|---|---|---|---|---|---|---|---|
| 1. Event sheets | Yes: filling C templates is simple, the editor is the work. | Months, open-ended: the editor 2 to 3 weeks; every condition and action written, tested and documented, and the list never ends. | Medium: every entry must compile in every combination, under `-Werror` and matching gcc. | Level logic yes; movement no: a platformer's jump as event rows is long and hard to tune. | The artist, an AI (rows are text); experts can ignore it. Awkward for choreography over time. | A speed trap: "every frame, compare the distance to every enemy" is easy to click and costs O(n²); the build must warn with a cycle estimate. | Hard once games exist: saved rows must keep working, so the format needs versions. | Yes: the build writes C (ADR-6H6C4G77), the code calls only the core. |
| 2. Ready-made behaviours | Yes: C modules, written and measured like the console API. | Days to a week each; a platformer with slopes and one-way platforms a week or more. | Low per module, but each needs agreed fields (idea 5). | Movement only; decisions need 1 or 3. | The artist; experts can call them from plain C. Crafting risk: games move alike unless the numbers are rich (coyote time, variable jump, curves). | Two behaviours on one actor fight over the same fields (platformer and knockback). | Yes: a library. | Yes: the opt-in layer rule (ADR-6FNPPCSX). |
| 3. State machines | Yes: a `switch`, the simplest code to generate. | 1 to 2 weeks for the graph editor, days for the code. | Low: the shape never changes. | The structure of actors and bosses; the contents come from 1 and 2. Level logic fits poorly. | The artist (visual); experts recognise their own `switch`. Big graphs turn into spaghetti. | Box positions in the files add noise to diffs. | Yes. | Yes: the examples are written this way. |
| 4. Timelines | Yes: a table and a small player; Er-Tüp's waves are one, in C. | 1 to 2 weeks, about as much again for drawing paths. | Low. | Only what runs on time: waves, boss phases, cut scenes. | Shoot 'em ups and cut scenes; nothing for platformers or RPGs. Unknown whether the artist thinks in trackers. | Two ways to say "after 60 frames" (here and in 1). | Yes. | Yes. |
| 5. Generated pools | Yes: the build writes headers already; a struct from declared fields is mechanical. | 1 to 2 weeks, with the WRAM budget check. | Medium: changing one kind changes its pool's layout; recordings and the examples' checks hash those tables. | The data side of actors, which 1 to 3 all need. | Everyone: the artist sees only "16 enemies at most", a SNES limit he knows; experts can use the header without the studio. | One boss with ten extra fields bloats every slot of its pool; the build must suggest a pool of its own. | Yes: generated. | Yes. |
| 6. Menus from annotated C | Yes: reading a comment and a prototype is simple. | Days for the reader; the work is designing the kinds of holes (actor, number with a range, sound). | Medium: a changed function breaks its events, unless the build checks every event against the current signatures. | The wall, for anyone with a programmer at hand; not for the artist alone. | Programmers and shared packages; the artist indirectly. Also how the kit defines its own entries: one mechanism, not two. | An entry can be slow or wrong; third parties vary. | Yes. | Yes: the kit is C, its layers opt-in. |
| 7. Ejecting one actor | Yes: the build calls `boss_tick()` from a C file. | Days. | Low: when a pool's layout changes, the compiler points at the C. | The wall for experts; for the artist it means asking someone. | Experts, and a programmer helping the artist. | The studio cannot show that actor's states; the project is half and half. | One-way per actor, unless the C file is thrown away. | Yes: it complements the project-wide way out. |
| 8′. Starter templates | Yes, once 1 to 7 exist: it is content. | Weeks per template, a small game each. | Medium: a change to the model breaks them; they need checks like `ExamplesTest`. | The empty page; it proves constraint 3 if a template matches the hand-written game. | Beginners; experts ignore it. Games that start alike tend to look alike. | Every template is one more game to keep working. | Yes. | Yes: it could be an example rebuilt in the studio. |
| 10. Data only (optional) | Yes: much exists (the picture converter, the Map Lab, `sfx.json`). | Weeks: sprite, animation and actor assets, spawn points and trigger areas in the map. | Low. | Not for the artist alone; fully for an artist–programmer pair and for experts. | Experts, the AI writing a game in C, artist–programmer pairs. | The risk of stopping there. | Yes. | Yes: it continues the Map Lab and ADR-6H6C4G77. |

Ideas 8 and 9 were dropped before the ratings.

## Recommendation

A thin slice through every layer first, then widen it. One small game, about CatchMe's size, made
entirely through the new model:

- image → sprite → animation → actor kind, in generated pools (idea 5, with the data layer of
  idea 10);
- the actors as state machines with three or four states (idea 3), filled with one movement
  behaviour (idea 2) and a handful of event rows (idea 1);
- one trigger in the map;
- the menus built from annotated C from the first day (idea 6), so the kit's own entries and later
  ones from users work alike, and "this state is written in C" (idea 7) comes almost for free.

Then measure it against the hand-written CatchMe, in frame time and ROM size. Timelines (idea 4)
come when a shoot 'em up needs them, templates (idea 8′) when the slice has proven itself; the
slice could become the first one.

Why this combination: state machines as the skeleton give generated code the shape of every
hand-written actor in the examples, which makes "as fast as hand-written" believable. Events alone
run into the speed trap of event systems; behaviours alone make games feel alike, against
constraint 5. A slice instead of layer by layer, because the two biggest unknowns (is the generated
code fast enough, and does the artist get it) are answered early instead of at the very end.

The trade-off: the slice is narrow, so menu entries, behaviours and the editor's comfort come
later. The list of conditions and actions needs care for as long as the studio exists, and saved
event rows need a format with versions. The order serves the artist and artist–programmer pairs
first; experts get the data layer as a by-product; makers of shoot 'em ups wait for timelines.

## Decision

The user agreed with the recommendation: a thin slice (ideas 5 and 10's data layer, 3, 2, 1, 6
and 7) on a CatchMe-sized game, measured against the hand-written one; timelines and starter
templates later; ideas 8 and 9 dropped; idea 10 kept as an option.

After the session the user added how to make the comparison visible: the examples are split in
two. The existing ones stay as they are, written in plain C on the console API and the
converters. Next to them come studio versions of CatchMe, Steinschlag and Er-Tüp, the same games
made with the studio. They show whether the same game is possible, and let a user see both ways
and choose. The slice of the recommendation is then CatchMe's studio version.

- The existing examples keep their folders, since `ExamplesTest`, the book, the release zips and
  the GitHub Pages site know their paths; the studio versions go next to them, for example
  `examples/studio/catchme/`.
- "The same game" can be checked as the examples are checked now: the studio version plays the
  hand-written one's recording, and the pictures must match frame by frame. Frame time and ROM
  size come from the same runs. It is strict (random numbers must be drawn in the same order), and
  that is what shows where the model cannot express something.
- The order: CatchMe (few actors, simple rules), then Steinschlag, then Er-Tüp (many objects,
  bosses, mode 7).

An experiment was proposed as the first step: one Er-Tüp enemy written by hand the way the
generator would write it (states and event rows as filled C templates), its cycles compared with
the current `objects.c`. The user decided to skip it: if speed turns out to be a problem, it is
dealt with then.

## Open questions

- **Is generated behaviour fast enough?** The studio versions of the examples answer it, measured
  against the hand-written ones.
- **What becomes of the Map Lab's remaining stages?** The Map Lab is coming into the studio in four
  stages (ADR-6HBMHPER); stage 3 would draw the layer behind and the objects. In this model, the
  map's objects become spawn points and trigger areas, so stage 3 should wait for the asset model
  rather than build an editor for a format that will change. Stages 1 and 2 (#273, #275) stay:
  painting cells is needed either way. Deciding this needs a new record.
- **Rules for the cells of a grid.** Steinschlag's cave is not actors: every cell follows rules
  (rocks fall, diamonds roll). None of the ideas covers behaviour of map cells; its studio
  version will show what the model needs for it.
- **One fixed actor struct or several?** The user expects common fields plus a few custom ones
  (idea 5); the slice will show whether one pool layout per pool holds.
- **How rich must a behaviour's numbers be** before games stop feeling alike? Only the artist can
  judge that, by making something with them.
- **Game state for triggers** (flags, counters, variables): how they are declared, typed and stored.
- **The format of the asset files and of saved event rows**, including how they are versioned.
- **Dialogue and inventory**, the largest part of an RPG, come later and are not designed yet.
- **The roguelike's generator** might later be shown and tuned in the studio.
- **Which assets, and how they relate.** The list above (image, sprite, animation, actor, map,
  trigger, spawn point) misses scenes, the flow between them, variables, save data, songs, sound
  effects and more. [studio-assets.md](../studio-assets.md) goes through them.
- **The decision itself** wants an ADR when the work starts: the asset model and behaviour
  compiled to C, the studio optional, the examples in two versions.
