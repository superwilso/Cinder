// Draws every theme on every screen with the wasm module (a shared one with its own files, from
// THEMES) and compares it with the PNGs
// `cinder-host --site` wrote (a channel may be one level off, see below). Prints the pictures that
// differ; exits 1 if any do.
//
//   cargo build --profile wasm -p cinder-wasm --target wasm32-unknown-unknown
//   cargo run --release -p cinder-host -- --site THEMES PALETTES OUT
//   node cinder-wasm/check.mjs [OUT] [path/to/cinder_wasm.wasm] [THEMES]   (no THEMES: built-in ones only)
import fs from 'node:fs';
import zlib from 'node:zlib';

const out = process.argv[2] ?? 'site-out';
const wasm = process.argv[3] ?? new URL('../target/wasm32-unknown-unknown/wasm/cinder_wasm.wasm', import.meta.url).pathname;
const themes = process.argv[4];
const W = 480, H = 800;

// Just the PNGs cinder-host writes: 8-bit RGB, no interlace, any of the five filters.
function decode(file) {
  const b = fs.readFileSync(file);
  let p = 8, idat = [];
  while (p < b.length) {
    const n = b.readUInt32BE(p), type = b.toString('latin1', p + 4, p + 8);
    if (type === 'IHDR' && (b[p + 16] !== 8 || b[p + 17] !== 2 || b[p + 20] !== 0)) throw new Error(file + ': not 8-bit RGB');
    if (type === 'IDAT') idat.push(b.subarray(p + 8, p + 8 + n));
    p += 12 + n;
  }
  const raw = zlib.inflateSync(Buffer.concat(idat)), px = Buffer.alloc(W * H * 3), s = W * 3;
  for (let y = 0; y < H; y++) {
    const f = raw[y * (s + 1)], line = raw.subarray(y * (s + 1) + 1, (y + 1) * (s + 1));
    for (let i = 0; i < s; i++) {
      const a = i >= 3 ? px[y * s + i - 3] : 0, u = y ? px[(y - 1) * s + i] : 0, c = i >= 3 && y ? px[(y - 1) * s + i - 3] : 0;
      let v = line[i];
      if (f === 1) v += a; else if (f === 2) v += u; else if (f === 3) v += (a + u) >> 1;
      else if (f === 4) { const q = a + u - c, pa = Math.abs(q - a), pb = Math.abs(q - u), pc = Math.abs(q - c); v += pa <= pb && pa <= pc ? a : pb <= pc ? u : c; }
      px[y * s + i] = v;
    }
  }
  return px;
}

const x = new WebAssembly.Instance(new WebAssembly.Module(fs.readFileSync(wasm)), {}).exports;
const site = JSON.parse(fs.readFileSync(`${out}/site.json`));
let pictures = 0, differ = 0, skipped = 0, ms = 0;
const give = b => { const p = x.alloc(b.length); new Uint8Array(x.memory.buffer, p, b.length).set(b); return p; };
for (const t of site.themes.filter(t => t.builtin || themes)) {
  x.unfile(give(Buffer.alloc(0)), 0);
  for (const f of t.builtin ? [] : t.files.filter(f => f !== 'theme.conf')) {
    const name = Buffer.from(f), bytes = fs.readFileSync(`${themes}/${t.id}/${f}`);
    x.file(give(name), name.length, give(bytes), bytes.length);
  }
  const text = Buffer.from(t.conf), ptr = give(text);
  site.screens.forEach((sc, screen) => {
    for (const [huge, size] of [[0, 'big'], [1, 'huge']]) for (const [night, mode] of [[0, 'day'], [1, 'night']]) {
      // The gallery opens Now Playing on the theme's starting cover, the module on the layout being edited.
      if (sc.id === 'np' && size === 'big' && /^np\.cover\s*=\s*crop/m.test(t.conf)) { skipped++; continue; }
      const t0 = performance.now();
      const o = x.draw(ptr, text.length, screen, huge, night, 0);
      ms += performance.now() - t0;
      const rgba = new Uint8Array(x.memory.buffer, o, W * H * 4), want = decode(`${out}/shots/themes/${t.id}/${sc.id}-${size}-${mode}.png`);
      let bad = 0;
      // One level off is the same float arithmetic rounding the other way (wasm's libm against the
      // host's): a glyph's edge pixel now and then. Two or more is a real difference.
      for (let i = 0; i < W * H; i++) for (let k = 0; k < 3; k++) if (Math.abs(rgba[i * 4 + k] - want[i * 3 + k]) > 1) { bad++; break; }
      pictures++;
      if (bad) { differ++; console.log(`DIFFERS ${t.id}/${sc.id}-${size}-${mode}: ${bad} pixels`); }
    }
  });
  x.free(ptr, text.length);
}
console.log(`${pictures} pictures, ${differ} differing, ${skipped} skipped (starts cropped), draw ${(ms / pictures).toFixed(1)} ms each`);
process.exit(differ ? 1 : 0);
