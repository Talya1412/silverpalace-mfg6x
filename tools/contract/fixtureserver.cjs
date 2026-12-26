// local fixture server for differential network scenarios: serves the
// GameBanana API shape + archive downloads so both sides exercise their full
// download/install pipeline without touching the real network.
// both sides are pointed here via SILVERNIA_GB_API_BASE / SILVERNIA_NEXUS_API_BASE /
// SILVERNIA_TRANSLATE_BASE + SILVERNIA_DL_EXTRA_HOSTS=127.0.0.1.
const http = require('http');
const { execSync } = require('child_process');

const PORT = parseInt(process.argv[2] || '8471', 10);

// the test archive: a valid pak-set mod zip, embedded (deterministic bytes)
const ZIP = Buffer.from(
  "UEsDBBQAAAAAAHxOml18bYDiCwAAAAsAAAASAAAAR2JUZXN0TW9kXzExX1AucGFrZ2ItcGFrLWRhdGFQSwMEFAAAAAAAfE6aXUc6xWQMAAAADAAAABMAAABHYlRlc3RNb2RfMTFfUC51Y2FzZ2ItdWNhcy1kYXRhUEsDBBQAAAAAAHxOml2ze1JBDAAAAAwAAAATAAAAR2JUZXN0TW9kXzExX1AudXRvY2diLXV0b2MtZGF0YVBLAQIUABQAAAAAAHxOml18bYDiCwAAAAsAAAASAAAAAAAAAAAAAACAAQAAAABHYlRlc3RNb2RfMTFfUC5wYWtQSwECFAAUAAAAAAB8TppdRzrFZAwAAAAMAAAAEwAAAAAAAAAAAAAAgAE7AAAAR2JUZXN0TW9kXzExX1AudWNhc1BLAQIUABQAAAAAAHxOml2ze1JBDAAAAAwAAAATAAAAAAAAAAAAAACAAXgAAABHYlRlc3RNb2RfMTFfUC51dG9jUEsFBgAAAAADAAMAwgAAALUAAAAAAA==",
  "base64"
);

const gbProfile = (id) => ({
  _idRow: id,
  _sName: 'dich thuat',
  _aFiles: [
    {
      _idRow: 9001,
      _sFile: 'gbfixt.zip',
      _nFilesize: ZIP.length,
      _sDownloadUrl: `http://127.0.0.1:${PORT}/dl/gbfixt.zip`,
      _tsAdded: 1798100000,
      _bIsArchived: false,
    },
  ],
});


// ---------- signed synthetic module catalog + .sppack packs ----------
// The .sppack layout mirrors the production format: SPPACK01 magic,
// u32le header length, header json, then the concatenated blob. Entries are
// the minimal valid dlss5 component set (ka_validate + zs constraints).
const crypto = require('crypto');
const fsx = require('fs');
const pathx = require('path');

function sha256hex(b) { return crypto.createHash('sha256').update(b).digest('hex'); }

function buildSppack(id, version, entries) {
  // entries: [{component, name, data(Buffer)}]
  let blob = Buffer.alloc(0);
  const metas = [];
  for (const e of entries) {
    metas.push({ component: e.component, name: e.name, sha256: sha256hex(e.data), size: e.data.length, offset: blob.length });
    blob = Buffer.concat([blob, e.data]);
  }
  const header = Buffer.from(JSON.stringify({ schemaVersion: 1, product: 'sp-module', id, version, entries: metas }), 'utf8');
  const len = Buffer.alloc(4);
  len.writeUInt32LE(header.length, 0);
  return Buffer.concat([Buffer.from('SPPACK01', 'ascii'), len, header, blob]);
}

function dlss5Entries(salt) {
  const b = (x) => Buffer.from(x + salt, 'utf8');
  const ini = [
    '[GENERAL]',
    'EffectSearchPaths=.\\reshade-shaders\\Shaders',
    'PresetPath=.\\ReShadePreset.ini',
    '',
    '[RenoDX.DLSS5]',
    'NRFrameGen=1',
    'NRXeFg=1',
    '',
    '[FGStats]',
    '',
    '[INPUT]',
    '',
  ].join('\r\n');
  return [
    { component: 'dlss5', name: 'game/dxgi.dll', data: b('proxy-dll-') },
    { component: 'dlss5', name: 'game/nvngx_dlssnr.dll', data: b('nvngx-') },
    { component: 'dlss5', name: 'game/fg-stats.addon64', data: b('fgstats-') },
    { component: 'dlss5', name: 'game/dlss5-nr.addon64', data: b('nr-addon-') },
    { component: 'dlss5', name: 'game/ReShade.ini', data: Buffer.from(ini + salt, 'utf8') },
    { component: 'dlss5', name: 'game/DLSS5-XeFG-ReShade/Shaders/a.fx', data: b('shader-') },
    { component: 'dlss5', name: 'runtime/libxess_fg.dll', data: b('xess-') },
    { component: 'dlss5', name: 'runtime/libxell.dll', data: b('xell-') },
  ];
}

const PACKS = {};
for (const id of ['quality-rtx2040', 'quality-rtx50']) {
  const version = '1.0.0';
  const buf = buildSppack(id, version, dlss5Entries(id));
  PACKS[id] = { version, buf, file: `${id}-${version}.sppack` };
}

function signedCatalog(port) {
  const modules = Object.entries(PACKS).map(([id, p]) => ({
    id,
    version: p.version,
    size: p.buf.length,
    sha256: sha256hex(p.buf),
    path: `modules/${p.file}`,
    minApp: '1.0.0',
    notes: 'fixture pack',
  }));
  const manifest = JSON.stringify({ schemaVersion: 1, product: 'silverpalace-toolbox-modules', modules });
  const key = JSON.parse(fsx.readFileSync(pathx.join(__dirname, 'testkey.json'), 'utf8'));
  const priv = crypto.createPrivateKey({ key: Buffer.from(key.privateKey, 'base64'), format: 'der', type: 'pkcs8' });
  const sig = crypto.sign(null, Buffer.from(manifest, 'utf8'), priv).toString('base64');
  return JSON.stringify({ schemaVersion: 2, manifest, signature: sig });
}

function serveRange(req, res, buf, ctype) {
  const range = req.headers.range;
  if (range) {
    const m = range.match(/bytes=(\d+)-(\d*)/);
    if (m) {
      const start = parseInt(m[1], 10);
      const end = m[2] ? Math.min(parseInt(m[2], 10), buf.length - 1) : buf.length - 1;
      if (start >= buf.length) {
        res.writeHead(416, { 'content-range': `bytes */${buf.length}` });
        res.end();
        return;
      }
      res.writeHead(206, {
        'content-type': ctype,
        'content-length': end - start + 1,
        'content-range': `bytes ${start}-${end}/${buf.length}`,
        'accept-ranges': 'bytes',
      });
      res.end(buf.subarray(start, end + 1));
      return;
    }
  }
  res.writeHead(200, { 'content-type': ctype, 'content-length': buf.length, 'accept-ranges': 'bytes' });
  res.end(buf);
}

const srv = http.createServer((req, res) => {
  const u = new URL(req.url, 'http://x');
  // signed module catalog + .sppack downloads (both v2 and legacy path serve
  // the identical envelope so whichever the client tries first matches)
  if (u.pathname === '/sp/modules/modules-v2.json' || u.pathname === '/sp/modules/modules.json') {
    res.writeHead(200, { 'content-type': 'application/json' });
    res.end(signedCatalog(PORT));
    return;
  }
  const pm = u.pathname.match(/^\/sp\/modules\/(quality-[a-z0-9]+)-1\.0\.0\.sppack$/);
  if (pm && PACKS[pm[1]]) {
    serveRange(req, res, PACKS[pm[1]].buf, 'application/octet-stream');
    return;
  }
  // GameBanana apiv11 shape: /Mod/<id>/ProfilePage — files may be top-level or under _aFiles
  const m = u.pathname.match(/^\/gb\/Mod\/(\d+)\/ProfilePage/);
  if (m) {
    const prof = gbProfile(parseInt(m[1], 10));
    // the downloader reads either _aFiles or a files array — serve both keys
    const body = JSON.stringify({ ...prof, files: prof._aFiles });
    res.writeHead(200, { 'content-type': 'application/json' });
    res.end(body);
    return;
  }
  // GameBanana catalog Index — the startup sync re-fetches this on both sides;
  // serving exactly the one fixture item keeps the extra cache fixture-controlled.
  if (u.pathname.match(/^\/gb\/Mod\/Index/)) {
    const rec = {
      _idRow: 555001,
      _sName: 'dich thuat',
      _sProfileUrl: 'https://gamebanana.com/mods/555001',
      _bIsObsolete: false,
      _sVersion: '1.0',
      _nViewCount: 10,
      _tsDateModified: 1798100000,
      _aSubmitter: { _sName: 'fixture' },
      _aRootCategory: { _sName: 'Mod' },
      _aFiles: [
        {
          _idRow: 9001,
          _sFile: 'gbfixt.zip',
          _nFilesize: ZIP.length,
          _sDownloadUrl: `http://127.0.0.1:${PORT}/dl/gbfixt.zip`,
          _tsAdded: 1798100000,
          _bIsArchived: false,
        },
      ],
    };
    // fewer than 50 records => the fetcher stops after page 1
    res.writeHead(200, { 'content-type': 'application/json' });
    res.end(JSON.stringify({ _aRecords: [rec] }));
    return;
  }
  if (u.pathname === '/dl/gbfixt.zip') {
    res.writeHead(200, { 'content-type': 'application/zip', 'content-length': ZIP.length, etag: '"fixture1"' });
    res.end(ZIP);
    return;
  }
  // nexus v1 minimal — validate endpoint used for the key check
  if (u.pathname.startsWith('/nexus/v1/users/validate')) {
    res.writeHead(200, { 'content-type': 'application/json' });
    res.end(JSON.stringify({ user_id: 1, key: 'fixture', name: 'fixture', is_premium: true }));
    return;
  }
  // translate endpoint — google transpose shape: [[["translated","src",null,null,1]],null,"en"]
  if (u.pathname.startsWith('/translate')) {
    res.writeHead(200, { 'content-type': 'application/json' });
    res.end(JSON.stringify([[['dich thuat', 'hello', null, null, 1]], null, 'en']));
    return;
  }
  res.writeHead(404);
  res.end('nf');
});
srv.listen(PORT, '127.0.0.1', () => console.log(`fixture-server ready port=${PORT}`));
