// Shoots every screen of the live player (PlayIt.dc.html from the design board) at Big and Huge.
// usage: NODE_PATH=<dir with playwright> node capture.js PlayIt.dc.html [out dir]
// Screens and the script that opens each come from names.tsv (first and last columns).
const fs = require('fs'), path = require('path'), http = require('http');
const { chromium } = require('playwright');

const src = process.argv[2];
const out = process.argv[3] || path.join(__dirname, '../../player/out/live/shots');
if (!src) { console.error('usage: node capture.js PlayIt.dc.html [out dir]'); process.exit(2); }
fs.mkdirSync(out, { recursive: true });

// The page exposes its component so a script can open any screen.
const html = fs.readFileSync(src, 'utf8').replace('super(p);', 'super(p); window.__c = this;');
if (!html.includes('window.__c')) { console.error('no "super(p);" in ' + src + ': the hook did not go in'); process.exit(1); }
const rows = fs.readFileSync(path.join(__dirname, 'names.tsv'), 'utf8').split('\n')
  .filter((l) => l && !l.startsWith('#')).map((l) => l.split('\t')).filter((c) => c[0] && c[3]);

// The page loads support.js and tokens.json from its own folder.
const dir = path.dirname(path.resolve(src)), TYPES = { '.js': 'text/javascript', '.json': 'application/json', '.html': 'text/html' };
const server = http.createServer((req, res) => {
  const name = decodeURIComponent(req.url.split('?')[0]).replace(/^\/+/, '') || 'index';
  if (name === 'index') { res.setHeader('content-type', 'text/html'); return res.end(html); }
  const file = path.join(dir, path.normalize(name));
  if (!file.startsWith(dir + path.sep) || !fs.existsSync(file)) { res.statusCode = 404; return res.end(); }
  res.setHeader('content-type', TYPES[path.extname(file)] || 'application/octet-stream');
  res.end(fs.readFileSync(file));
});
server.listen(0, '127.0.0.1', async () => {
  const url = `http://127.0.0.1:${server.address().port}/index`;
  const b = await chromium.launch();
  const p = await b.newPage({ viewport: { width: 480, height: 800 } });
  p.on('pageerror', (e) => console.log('PAGEERROR', String(e).slice(0, 200)));
  let n = 0;
  for (const size of ['Big', 'Huge']) for (const [name, , , js] of rows) {
    await p.goto(url);
    await p.waitForFunction(() => !!window.__c, null, { timeout: 8000 });
    await p.evaluate((sz) => window.__c.setState({ sizeOverride: sz }), size);
    try { await p.evaluate((js) => { const c = window.__c; return eval(js); }, js); } catch (e) { console.log(name, String(e).slice(0, 160)); }
    await p.waitForTimeout(600);
    await p.screenshot({ path: path.join(out, `${name}-${size.toLowerCase()}.png`), clip: { x: 0, y: 0, width: 480, height: 800 } });
    n++;
  }
  await b.close(); server.close();
  console.log(n + ' shots in ' + out);
});
