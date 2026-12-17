import { readdirSync } from 'node:fs';
import { expect, it } from 'vitest';

// Windows takes `output.ts` and `Output.tsx` for one module ('./output' and './Output' are one file there), and
// the page is built on Windows too, for its release zip (ADR-6HEFQG2N).
it('has no two source files whose names differ only in case', () => {
  const dir = new URL('.', import.meta.url);
  const seen = new Map<string, string>();
  const clashes: string[] = [];
  for (const name of readdirSync(dir, { recursive: true }) as string[]) {
    const module = name.replace(/\.(tsx?|css)$/, '').toLowerCase();
    const other = seen.get(module);
    if (other !== undefined && other !== name) clashes.push(`${other} and ${name}`);
    seen.set(module, name);
  }
  expect(clashes).toEqual([]);
});
