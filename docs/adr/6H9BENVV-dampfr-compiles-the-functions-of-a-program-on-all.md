# ADR-6H9BENVV: dampfr compiles the functions of a program on all processors, to the same result

**Context.** dampfr's code generator took 70 to 85 % of the time of a build, one function after the other.
Most of that is the frames: a function's frame lies above those of all it calls, so its callees come first,
and their worst cases, which its own needs, as well. The other steps treat each function by itself. A game
has a hundred functions or more, most of which do not call each other, and machines have many processors.

**Decision.** The steps that treat one function at a time run on as many threads as there are processors
(`DAMPFR_THREADS` sets another number). A function starts as soon as its callees are done, and it reads only
what they left; of the functions that could start, the one earliest in dampf's order goes first. So the
result is the same, byte for byte, for any number of threads, and on one thread the order is dampf's. A limit
of the passes (`--opt-limit`) counts their applications in dampf's order and runs on one thread. An error ends
the build with the message the order would have given; a panic in a thread ends it too. dampfr's shared data
uses `Arc` instead of `Rc`, and the count of the limit is atomic.

**Alternatives.**

- rayon, or another crate for the threads: a second dependency for what the standard library's scoped
  threads and a queue do in 150 lines.
- One thread per program and several programs at once, as the build's tasks do: the user builds one program.
- The frames of all functions first, then the rest: the steps are interleaved in dampf, and the worst case of
  a function needs its callees' finished code.

**Consequences.** The 12 examples build in 5.2 s instead of 8.9 s, the largest in 1.8 s instead of 3.6 s; a
program on one thread takes about 2 % longer, and a large one takes up to 100 MB more memory. dampf, the
compiler in Java, stays as it is: the two must give the same files, and they do.
