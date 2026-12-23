// Simulated time per wall-clock second through the wasm module, as a Markdown table.
// Usage: node bench.mjs <nodejs wasm-bindgen output> <seconds> <netlist.cir>...
import { createRequire } from 'node:module';
import { readFileSync } from 'node:fs';
import { basename } from 'node:path';

const require = createRequire(import.meta.url);
const [pkg, secondsArg, ...files] = process.argv.slice(2);
const { Sim } = require(pkg);
const seconds = Number(secondsArg);

const eng = (t) => {
  const [scale, unit] = t >= 1 ? [1, 's'] : t >= 1e-3 ? [1e3, 'ms'] : t >= 1e-6 ? [1e6, 'us'] : [1e9, 'ns'];
  return `${(t * scale).toFixed(2)} ${unit}`;
};

console.log('| circuit | simulated time per wall second |');
console.log('|---|---|');
for (const f of files) {
  const sim = new Sim(readFileSync(f, 'utf8'), 0);
  const chunk = sim.hmax() * 1000;
  let t = performance.now();
  while (performance.now() - t < 200) sim.step(chunk);
  const t0 = sim.time();
  t = performance.now();
  let wall = 0;
  do {
    sim.step(chunk);
    wall = (performance.now() - t) / 1000;
  } while (wall < seconds);
  console.log(`| ${basename(f, '.cir')} | ${eng((sim.time() - t0) / wall)} |`);
}
