# ADR-6H93K8W0: dampfr takes its memory from mimalloc, its first dependency

**Context.** dampfr had no dependency from outside the repository. It makes and drops millions of small
objects, as the Java code it follows does, and the allocator of the system showed in its profile. An
allocator of its own cannot be written without `unsafe`, which the workspace forbids.

**Decision.** The command `dampfr` uses mimalloc, Microsoft's allocator, through the crate `mimalloc` with
its features off. Only the program has it (`#[global_allocator]` in `codegen/src/main.rs`), not the
crates it is made of. Another dependency needs a decision of its own.

**Alternatives.**

- The system's allocator: nothing to add, but the 12 examples take 12.8 s instead of 11.3 s.
- Fewer small objects: that may gain more, but dampfr then no longer follows dampf's code method by
  method, by which the two are kept in step. It stays possible, and mimalloc does not stand in its way.

**Consequences.**

- The 12 examples build 12 % faster. The files dampfr writes are the same.
- A run takes 26 to 44 MB more memory: 147 MB instead of 121 MB for the largest example.
- Building dampfr needs a C compiler, for mimalloc's source, and the first build on a machine needs the
  network: Cargo fetches mimalloc, libmimalloc-sys, and for their build cc, shlex and find-msvc-tools.
  `Cargo.lock` holds their versions and checksums. The tests of the kit need a C compiler already.
- `unsafe_code = "forbid"` holds for dampfr's own crates. The dependency has unsafe code and C code.
- All five are under the MIT licence or may be used under it. No release holds dampfr yet; the first that does
  must name mimalloc in `NOTICE`.
