#!/usr/bin/env node
// prepare-assets.mjs <appDir> — generates the git-ignored app/ assets from a packed
// Silvernia 1.7.6.11 app dir:
//   app/ui              — out/renderer of resources/app.asar + bridge.js (as before)
//   app/resources/silver — mod-loader / HotReload / freecam-dither payload trees copied
//                          byte-for-byte, plus embedded/ binaries extracted from the
//                          bundle's base64 `_r` table (hot-mode wrapper/loader,
//                          AutoReload.dll, main.lua). Every file is verified against
//                          tools/silver-manifest.sha256; any mismatch aborts.
import fs from 'fs';
import path from 'path';
import crypto from 'crypto';

const appDir = process.argv[2];
if (!appDir) { console.error('usage: prepare-assets.mjs <appDir>'); process.exit(2); }
const asarPath = path.join(appDir, 'resources', 'app.asar');
const repoRoot = path.resolve(path.dirname(new URL(import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, '$1')), '..');
const outDir = path.join(repoRoot, 'app', 'ui');

function readAsar(file) {
  const b = fs.readFileSync(file);
  const headerSize = b.readUInt32LE(12);
  const header = JSON.parse(b.subarray(16, 16 + headerSize).toString('utf8'));
  const dataOff = 8 + b.readUInt32LE(4);
  const files = new Map();
  (function walk(d, p) {
    for (const [k, v] of Object.entries(d.files)) {
      if (v.files) walk(v, p + k + '/');
      else if (v.offset !== undefined) files.set(p + k, b.subarray(dataOff + Number(v.offset), dataOff + Number(v.offset) + v.size));
    }
  })(header, '');
  return files;
}

function sha256(buf) {
  return crypto.createHash('sha256').update(buf).digest('hex');
}

function loadManifest() {
  const p = path.join(repoRoot, 'tools', 'silver-manifest.sha256');
  const map = new Map();
  for (const line of fs.readFileSync(p, 'utf8').split(/\r?\n/)) {
    const m = /^([a-f0-9]{64})\s\s(.+)$/.exec(line.trim());
    if (m) map.set(m[2], m[1]);
  }
  return map;
}

// ---------- part 1: UI (unchanged prepare-ui logic) ----------
const files = readAsar(asarPath);
const renderer = [...files.keys()].filter((k) => k.startsWith('out/renderer/'));
const preloadKey = 'out/preload/index.cjs';
if (!renderer.length) { console.error('no out/renderer in asar'); process.exit(1); }
if (!files.has(preloadKey)) { console.error('no preload in asar'); process.exit(1); }

fs.rmSync(outDir, { recursive: true, force: true });
for (const k of renderer) {
  const rel = k.slice('out/renderer/'.length);
  const dest = path.join(outDir, rel);
  fs.mkdirSync(path.dirname(dest), { recursive: true });
  fs.writeFileSync(dest, files.get(k));
}

const indexPath = path.join(outDir, 'index.html');
let html = fs.readFileSync(indexPath, 'utf8');
if (html.includes('bridge.js')) { console.error('already prepared?'); process.exit(1); }
html = html.replace(/(<script type="module")/, '<script src="bridge.js"></script>\n    $1');
html = html.replace(/connect-src 'self'/, "connect-src 'self' ipc: http://ipc.localhost");
fs.writeFileSync(indexPath, html);

const template = fs.readFileSync(path.join(repoRoot, 'app', 'bridge.js'), 'utf8');
const preloadSource = files.get(preloadKey).toString('utf8');
if (preloadSource.includes('__rec')) { console.error('instrumented test build, use a clean packed app dir'); process.exit(1); }
if (!template.includes('/*__PRELOAD_SOURCE__*/')) { console.error('bridge.js template missing marker'); process.exit(1); }
const bridge = template.replace('/*__PRELOAD_SOURCE__*/', () => preloadSource);
fs.writeFileSync(path.join(outDir, 'bridge.js'), bridge);
console.log('ui prepared:', renderer.length + 1, 'files,', Math.round((fs.statSync(indexPath).size + bridge.length) / 1024) + 'k html+bridge');

// ---------- part 2: silver payloads ----------
const manifest = loadManifest();
const silverOut = path.join(repoRoot, 'app', 'resources', 'silver');
fs.rmSync(silverOut, { recursive: true, force: true });

const trees = ['mod-loader', 'HotReload', 'freecam-dither', 'anti-dither', 'mfg6x', 'filters', 'addons', 'scripts'];
const written = new Map();
for (const tree of trees) {
  const srcDir = path.join(appDir, 'resources', 'silver', tree);
  if (!fs.statSync(srcDir, { throwIfNoEntry: false })?.isDirectory()) {
    console.error('missing payload tree:', srcDir);
    process.exit(1);
  }
  (function walk(d) {
    for (const ent of fs.readdirSync(d, { withFileTypes: true })) {
      const p = path.join(d, ent.name);
      if (ent.isDirectory()) { walk(p); continue; }
      const rel = tree + '/' + path.relative(srcDir, p).replace(/\\/g, '/');
      const dest = path.join(silverOut, rel);
      fs.mkdirSync(path.dirname(dest), { recursive: true });
      const bytes = fs.readFileSync(p);
      fs.writeFileSync(dest, bytes);
      written.set(rel, sha256(bytes));
    }
  })(srcDir);
}

// embedded binaries: the `_r` table in the bundle (base64) + the lua template literal
const bundle = files.get('out/main/index.cjs').toString('utf8');
function grabStringKey(key, source) {
  const re = new RegExp('[,{]' + key + ':"');
  const m = re.exec(source);
  if (!m) return null;
  let j = m.index + m[0].length;
  let s = '';
  for (;; j++) {
    const c = source[j];
    if (c === '\\') { s += c + source[j + 1]; j++; continue; }
    if (c === '"') break;
    s += c;
  }
  return JSON.parse('"' + s + '"');
}
const ri = bundle.indexOf('var _r={wrapper:');
if (ri < 0) { console.error('no _r table in bundle'); process.exit(1); }
const rseg = bundle.slice(ri, ri + 930000);

const blobs = [
  ['wrapper', 'embedded/dbghelp-wrapper.dll'],
  ['loader', 'embedded/everlight-hot.asi'],
  ['dll', 'embedded/AutoReload.dll'],
];
for (const [key, rel] of blobs) {
  const v = grabStringKey(key, rseg);
  if (!v) { console.error('missing _r.' + key); process.exit(1); }
  const bytes = Buffer.from(v, 'base64');
  const dest = path.join(silverOut, rel);
  fs.mkdirSync(path.dirname(dest), { recursive: true });
  fs.writeFileSync(dest, bytes);
  written.set(rel, sha256(bytes));
}
// lua: template literal, evaluated with exact JS semantics
const lm = /[,{]lua:`/.exec(rseg);
if (!lm) { console.error('no _r.lua'); process.exit(1); }
let j = lm.index + lm[0].length;
let raw = '';
for (;; j++) {
  const c = rseg[j];
  if (c === '\\') { raw += c + rseg[j + 1]; j++; continue; }
  if (c === '`') break;
  raw += c;
}
if (raw.includes('${')) { console.error('lua template has interpolation — refusing'); process.exit(1); }
const luaVal = eval('`' + raw + '`');
{
  const dest = path.join(silverOut, 'embedded/main.lua');
  fs.mkdirSync(path.dirname(dest), { recursive: true });
  const bytes = Buffer.from(luaVal, 'utf8');
  fs.writeFileSync(dest, bytes);
  written.set('embedded/main.lua', sha256(bytes));
}

// ---------- verify against the manifest ----------
let bad = 0;
for (const [rel, expect] of manifest) {
  const actual = written.get(rel);
  if (!actual) { console.error('manifest file not produced:', rel); bad++; continue; }
  if (actual !== expect) { console.error('sha256 mismatch:', rel, actual, '!=', expect); bad++; }
}
for (const rel of written.keys()) {
  if (!manifest.has(rel)) { console.error('produced file missing from manifest:', rel); bad++; }

// ---------- our own sp-helper build (not part of the sha manifest) ----------
{
  const triple = 'x86_64-pc-windows-gnu';
  const cands = [
    path.join(repoRoot, 'target', triple, 'release', 'sp-helper.exe'),
    path.join(repoRoot, 'target', triple, 'debug', 'sp-helper.exe'),
  ];
  const src = cands.find((c) => fs.existsSync(c));
  const destDir = path.join(silverOut, 'bin');
  fs.mkdirSync(destDir, { recursive: true });
  if (src) {
    fs.copyFileSync(src, path.join(destDir, 'sp-helper.exe'));
    console.log('sp-helper copied from', path.relative(repoRoot, src));
  } else {
    console.error('WARNING: no sp-helper.exe build found (target/' + triple + '/{release,debug}); run cargo build --target ' + triple + ' --bin sp-helper — bin/sp-helper.exe NOT refreshed');
  }
}
}
if (bad) {
  fs.rmSync(silverOut, { recursive: true, force: true });
  console.error('silver payload verification failed — output removed');
  process.exit(1);
}
console.log('silver payloads prepared:', written.size, 'files, all sha256-verified');
