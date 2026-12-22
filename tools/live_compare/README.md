# live_compare: v0.4 | v0.5 | the live player, side by side

The live player on the design board is the source of truth for v0.5's look and behaviour. This
tool puts each screen of the three builds side by side, so a screen counts as done when its
v0.5 picture matches the live one. The results go in the Feature map in
[`docs/PLAN_v0.5.md`](../../docs/PLAN_v0.5.md), which is the parity tracker.

## Files
- `names.tsv`: one row per screen. Columns:
  1. the live shot's name;
  2. the v0.5 preview (`cinder-host --v5`);
  3. the v0.4 preview (`cinder-host`);
  4. the script that opens the screen on the live player.

  A blank cell means that build has no preview of the screen yet.
- `capture.js`: serves the live player's folder on 127.0.0.1 and shoots every row at Big and
  Huge into `player/out/live/shots/`.
- `pair.py`: writes the three-up images into `player/out/live/pairs/` and the gaps into
  `player/out/live/missing.txt`.

Everything goes under `player/out/`, which git ignores.

## Run it
1. Put the live player's `PlayIt.dc.html`, `support.js` and `tokens.json` in one folder. Fetch
   them fresh from the board each time: they change.
2. Make Playwright 1.40 available once, outside the repo:
   `npm i --prefix ~/.cache/pw playwright@1.40 && npx --prefix ~/.cache/pw playwright install chromium`
3. Render the previews, from `player/`:
   `cargo run --release -p cinder-host` (v0.4), then `cargo run --release -p cinder-host -- --v5`
   (`--v5 cinder` draws Cinder's own theme only, in seconds).
4. Shoot the live player:
   `NODE_PATH=~/.cache/pw/node_modules node tools/live_compare/capture.js <folder>/PlayIt.dc.html`
5. Pair them: `python3 tools/live_compare/pair.py`.

Notes:
- A bundled single-file copy of the design works too, once unpacked to one page with its own
  `support.js`: the player is then drawn inside a frame, and the shot is that frame.
- Four pages shoot at the same time; `capture.js` starts them itself.
- v0.4's previews have one size, so the same v0.4 picture sits beside both Big and Huge.
- A new screen on the board gets a row in `names.tsv`; a new v0.5 preview fills its cell.
