# Mandelbrot (hand-rolled fixed-point)

The sibling of `examples/mandelbrot` that keeps every 4.12 value as a plain `int16_t` and writes
every shift and multiply inline, instead of including `sdevkit/optional/fixed4_12.h`. The two
draw the same picture with the same checksums; `dev/bench_examples.sh` runs them both and reports
their cycles per tick, so the kit's optional tier can be measured against the inline form
(ADR-6FNPPCSX).

Everything else — the picture, the views, the controls — is identical to `examples/mandelbrot`;
see its README for what the example demonstrates. This folder exists only to be the control case
for the benchmark.

```bash
superdevkit build snes examples/mandelbrot_handrolled
superdevkit run examples/mandelbrot_handrolled
```
