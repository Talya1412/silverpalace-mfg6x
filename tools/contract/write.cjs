// Differential write-test harness (V2_STAGE2 Method).
// Copies the fixture twice, runs one write call in the Electron test instance
// (copy 1) and the Tauri app (copy 2), then compares:
//   (a) the normalized return value
//   (b) events emitted during the call
//   (c) the full tree diff (path/sha256/deletions) of profile+game+library,
//       ignoring journal/receipt folders (.silvernia-tx, silver/mods-v2)
// usage:
//   node write.cjs <scenario.json> [--keep]
// scenario json:
//   { "name": "...", "channel": "silver:workshop-toggle", "args": {...},
//     "repeat": 1, "gameRunning": false,
//     "fixtureProfile": "<abs>", "fixtureGame": "<abs path of fakegame parent>",
//     "electronExe": "<abs>", "tauriExe": "<abs>", "workDir": "<abs>" }
const fs = require('fs');
const path = require('path');
const crypto = require('crypto');
const { spawn, execSync } = require('child_process');
const http = require('http');

const KEEP = process.argv.includes('--keep');
const scenarioPath = process.argv[2];
if (!scenarioPath) {
  console.error('usage: node write.cjs <scenario.json> [--keep]');
  process.exit(2);
}
// scenario data files carry only per-scenario fields; machine-local fixture
// paths live in harness.local.json next to this script and are merged in.
const LOCAL_CFG = (() => {
  try {
    return JSON.parse(fs.readFileSync(path.join(__dirname, 'harness.local.json'), 'utf8'));
  } catch {
    return {};
  }
})();
const SC = { ...LOCAL_CFG, ...JSON.parse(fs.readFileSync(scenarioPath, 'utf8')) };

// harness safety gate (lead item e): the electron test copy must carry the system
// neutralisations — without them scenarios would spawn real UAC/powershell, browser
// and explorer windows, or hit the real GitHub API. Refuse to start if any marker
// is missing from the asar the electronExe actually loads.
{
  const exe = SC.electronExe || '';
  const asarPath = require('path').join(require('path').dirname(exe), 'resources', 'app.asar');
  const MUST = [
    ['powershell-async-neut', 'cb(null)})("powershell.exe"'],
    ['powershell-sync-neut', '(()=>"")("powershell.exe"'],
    ['gh-offline-neut', 'gh offline'],
    ['fltmc-neut', 'Error("neut")'],
    ['documents-sandbox', 'SP_DOCUMENTS_DIR'],
  ];
  const MUSTNOT = [
    ['openExternal-unneutralised', 'm.shell.openExternal'],
    ['openPath-unneutralised', 'm.shell.openPath'],
    ['powershell-async-original', 'uA.execFile("powershell.exe"'],
  ];
  try {
    const data = fs.readFileSync(asarPath);
    const missing = MUST.filter(([, t]) => !data.includes(t)).map(([n]) => n);
    const present = MUSTNOT.filter(([, t]) => data.includes(t)).map(([n]) => n);
    if (missing.length || present.length) {
      console.error('WRITE-HARNESS ABORT: electron test copy is not safely neutralised — missing: ' + (missing.join(',') || 'none') + '; unneutralised: ' + (present.join(',') || 'none') + '. Regenerate with mktest.py + pack.py.');
      process.exit(2);
    }
  } catch (e) {
    console.error('WRITE-HARNESS ABORT: cannot read electron asar at ' + asarPath + ': ' + String(e).slice(0, 120));
    process.exit(2);
  }
}
if (!SC.workDir && SC.workRoot && SC.name) SC.workDir = path.join(SC.workRoot, SC.name);

const playwrightPath = path.join(process.env.APPDATA, 'npm/node_modules/@playwright/cli/node_modules/playwright-core');
const { chromium } = require(playwrightPath);

function log(...a) {
  console.log('[write]', ...a);
}

function rimraf(p) {
  fs.rmSync(p, { recursive: true, force: true });
}

function copyDir(src, dst) {
  fs.cpSync(src, dst, { recursive: true, verbatimSymlinks: false });
}

function sha256File(p) {
  return crypto.createHash('sha256').update(fs.readFileSync(p)).digest('hex');
}

// hash with content normalization for utf-8 text: timestamps/copy-paths/ids inside
// json/ini/cfg/txt files legitimately differ between runs (different times, copy roots);
// binary files are hashed raw.
function sha256FileNorm(p, copyRoot) {
  const buf = fs.readFileSync(p);
  let text = null;
  try {
    text = new TextDecoder('utf-8', { fatal: true }).decode(buf);
  } catch {
    return sha256File(p);
  }
  let norm = normalize(text, copyRoot);
  // launcher-own JSON: compare semantically (key order / whitespace ignored).
  // canonicalize by recursive key-sorted reserialization when it parses as JSON.
  if (p.toLowerCase().endsWith('.json')) {
    try {
      const canon = (v) => {
        if (Array.isArray(v)) return v.map(canon);
        if (v && typeof v === 'object') {
          const o = {};
          for (const k of Object.keys(v).sort()) o[k] = canon(v[k]);
          return o;
        }
        return v;
      };
      norm = JSON.stringify(canon(JSON.parse(norm)));
    } catch {}
  }
  return crypto.createHash('sha256').update(norm, 'utf8').digest('hex');
}

// nondeterministic name scrubbing: random uuid suffixes (.user-preserved-<32hex>),
// archive timestamps (restored-<digits>), crash-state moves (.kept-/.stale-<ms>).
// electron derives these from randomUUID()/Date.now(), so equal behavior still
// yields different names per side.
function scrubNondet(rnorm) {
  return rnorm
    .replace(/\.user-preserved-[0-9a-f]{32}/g, '.user-preserved-<R>')
    .replace(/restored-\d{8}-\d{6}/g, 'restored-<T>')
    .replace(/\.(kept|stale)-\d+/g, '.$1-<T>')
    .replace(/before-mfg6x-\d{14}/gi, 'before-mfg6x-<T>')
    .replace(/("timestamp":\s*")20\d{12}/g, '$1<TS14>');
}

// walk a tree -> map relPath(lower, '/'-separated) -> {sha, size}
function treeMap(root, ignore) {
  const out = new Map();
  const walk = (dir, rel) => {
    let ents;
    try {
      ents = fs.readdirSync(dir, { withFileTypes: true });
    } catch {
      return;
    }
    for (const e of ents) {
      const full = path.join(dir, e.name);
      const r = rel ? rel + '/' + e.name : e.name;
      const rlow = r.toLowerCase();
      if (ignore.some((ig) => rlow.includes(ig))) continue;
      if (e.isDirectory()) {
        if (!ignore.some((ig) => (rlow + '/').includes(ig))) {
          const rnorm = scrubNondet(normalize(rlow, root)) + '/';
          out.set(rnorm, { sha: '<dir>', size: 0, rel: r });
        }
        walk(full, r);
      } else if (e.isFile()) {
        let sha = '';
        try {
          sha = sha256FileNorm(full, root);
        } catch {
          sha = '<unreadable>';
        }
        const rnorm = scrubNondet(normalize(rlow, root)).replace(/\b[0-9a-f]{64}\b/g, '<H>');
        out.set(rnorm, { sha, size: fs.statSync(full).size, rel: r });
      }
    }
  };
  walk(root, '');
  return out;
}

function treeDiff(map1, map2) {
  const diffs = [];
  for (const [k, v1] of map1) {
    const v2 = map2.get(k);
    if (!v2) {
      diffs.push({ kind: 'only-in-electron', path: v1.rel });
    } else if (v1.sha !== v2.sha) {
      diffs.push({ kind: 'content-diff', path: v1.rel, sha1: v1.sha.slice(0, 12), sha2: v2.sha.slice(0, 12) });
    }
  }
  for (const [k, v2] of map2) {
    if (!map1.has(k)) diffs.push({ kind: 'only-in-tauri', path: v2.rel });
  }
  return diffs;
}

// sha256 digests that depend on the copy path: the ".enabled" file stores
// sha256(resolved-library-path-lowercase) as its "library" field, so equal
// behavior still yields different bytes per copy. scrub exactly these.
function libDigests(copyRoot) {
  const out = [];
  try {
    const gp = path.join(copyRoot, 'game');
    const gameSub = fs.readdirSync(gp).find((d) => fs.existsSync(path.join(gp, d, 'SilverPalace'))) || 'Silver Palace';
    const lib = path.join(copyRoot, 'game', gameSub + '.ToolboxMods');
    // Electron preimage verified empirically: the whole resolved path lowercased
    // (drive letter included), backslash separators.
    const res = lib.replace(/\//g, '\\').replace(/[\\/]+$/, '').toLowerCase();
    out.push(crypto.createHash('sha256').update(Buffer.from(res)).digest('hex'));
  } catch {}
  return out;
}

// normalize a json value for comparison: scrub copy roots, timestamps, ids
function normalize(v, copyRoot) {
  if (typeof v === 'number') {
    // epoch-ms timestamps arrive as json numbers, not strings — scrub the same range
    if (v >= 1.6e12 && v < 3e12) return '<MS>';
    return v;
  }
  if (typeof v === 'string') {
    let s = v;
    for (const root of [copyRoot, copyRoot.toLowerCase(), copyRoot.replace(/\\/g, '/'), copyRoot.replace(/\\/g, '\\\\'), copyRoot.toLowerCase().replace(/\\/g, '\\\\')]) {
      s = s.split(root).join('<C>');
    }
    for (const dig of libDigests(copyRoot)) {
      s = s.split(dig).join('<L>');
    }
    s = s.replace(/\d{4}-\d{2}-\d{2}[T ]\d{2}:\d{2}(:\d{2})?(\.\d+)?(Z|[+-]\d{2}:?\d{2})?/g, '<TS>');
    s = s.replace(/mq-[0-9a-z]+-[0-9a-z]{4}/g, '<QID>');
    s = s.replace(/ex-[0-9a-z]+-[0-9a-z]{4}/g, '<EXID>');
    s = s.replace(/backup-\d{8}-\d{6}(-\d+)?/g, '<BKID>');
    s = s.replace(/\b1[6-9]\d{11}\b/g, '<MS>');
    // safeStorage encryption is non-deterministic (fresh IV per write) - even two
    // Electron runs never produce equal bytes; scrub ciphertext, keep the enc: prefix.
    s = s.replace(/enc:[A-Za-z0-9+/=]+/g, 'enc:<ENC>');
    // app version is inherently per-side (Electron 1.7.6.11 vs Rust 2.0.0)
    if (s === '1.7.6.11' || s === '2.0.0') return '<VER>';
    return scrubNondet(s);
  }
  if (Array.isArray(v)) return v.map((x) => normalize(x, copyRoot));
  if (v && typeof v === 'object') {
    const o = {};
    for (const [k, x] of Object.entries(v)) o[k] = normalize(x, copyRoot);
    return o;
  }
  return v;
}


function ignoreListFiltered() {
  let list = ignoreListForPre();
  for (const u of (SC.unignore || [])) {
    list = list.filter((x) => x !== u);
  }
  return list;
}

function ignoreListForPre() {
  return ['.silvernia-tx', 'mods-v2', 'hostlog.jsonl', 'hostscript.json',
    'webview', 'ebwebview', 'cache', 'code cache', 'gpucache', 'dawngraphitecache',
    'dawnwebgpuholder', 'shadercache', 'blob_storage', 'local storage', 'session storage',
    'sessions', 'site engagement', 'shared_proto_db', 'network', 'crashpad', 'partitions',
    'shared dictionary', 'sharedstorage', 'dips', 'devtoolsactiveport', 'local state',
    'preferences', 'shared_db',
    '/logs/', 'auto-repair.log', 'toolbox.log',
    // lockfile: electron single-instance lock, timing-dependent runtime artifact.
    // workshop-seen.json: refreshed by the startup workshop sync job (P4 scope,
    // not a write-op output); declared volatile for this stage.
    'lockfile', 'workshop-seen.json',
    // host-runtime backend artifacts in the sandboxed localappdata: the OS/webview
    // backends drop these outside the compared product tree (tauri: Microsoft/Windows
    // shell dirs; electron: rustyfiles dialog-backend state).
    'localappdata/microsoft', 'rustyfiles',
    'agent-bridge.json'];
}

function cdpConnect(port) {
  return new Promise((resolve, reject) => {
    const deadline = Date.now() + 30000;
    const attempt = () => {
      http
        .get(`http://127.0.0.1:${port}/json/list`, (res) => {
          let data = '';
          res.on('data', (c) => (data += c));
          res.on('end', async () => {
            try {
              const list = JSON.parse(data);
              const page = list.find((t) => t.type === 'page');
              if (!page) throw new Error('no page');
              const browser = await chromium.connectOverCDP(`http://127.0.0.1:${port}`);
              const ctx = browser.contexts()[0];
              const pages = ctx.pages();
              resolve({ browser, page: pages[0] });
            } catch (e) {
              if (Date.now() < deadline) setTimeout(attempt, 500);
              else reject(e);
            }
          });
        })
        .on('error', () => {
          if (Date.now() < deadline) setTimeout(attempt, 500);
          else reject(new Error('cdp connect failed'));
        });
    };
    attempt();
  });
}

function killByPort(name, port) {
  try {
    execSync(
      `powershell -NoProfile -Command "Get-CimInstance Win32_Process | Where-Object { $_.Name -like '${name}*' -and $_.CommandLine -like '*${port}*' } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force }"`,
      { stdio: 'ignore', shell: true }
    );
  } catch {}
}

async function main() {
  const work = SC.workDir;
  const c1 = path.join(work, 'copy1');
  const c2 = path.join(work, 'copy2');
  // a previous read-only run may have left deny-ACLs in the tree: lift them
  // best-effort before removing (inherited denies block rm otherwise).
  if (fs.existsSync(work)) {
    try {
      execSync(`icacls "${work}" /remove:d "${require('os').userInfo().username}" /T /C`, { stdio: 'ignore' });
    } catch {}
    try {
      execSync(`icacls "${work}" /reset /T /C`, { stdio: 'ignore' });
    } catch {}
  }
  rimraf(work);
  fs.mkdirSync(work, { recursive: true });

  // layout per copy: <copy>/profile, <copy>/game/ (the fakegame parent dir,
  // which itself holds "Silver Palace" and "Silver Palace.ToolboxMods")
  for (const [copy, tag] of [
    [c1, 'copy1'],
    [c2, 'copy2'],
  ]) {
    fs.mkdirSync(copy, { recursive: true });
    copyDir(SC.fixtureProfile, path.join(copy, 'profile'));
    copyDir(SC.fixtureGame, path.join(copy, 'game'));
    // rewrite every json file under profile that references the fixture game
    // path, so both apps operate on the copy only (config.json, silver/config.json, ...)
    const oldGameParent = SC.fixtureGame.replace(/\//g, '\\').toLowerCase();
    const newGameParent = path.join(copy, 'game').toLowerCase();
    const rewriteJsonPaths = (dir) => {
      for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
        const fp = path.join(dir, e.name);
        if (e.isDirectory()) {
          if (!/webview|cache|storage|partitions|network|blob/i.test(e.name)) rewriteJsonPaths(fp);
          continue;
        }
        if (!/\.json$/i.test(e.name)) continue;
        let txt;
        try {
          txt = fs.readFileSync(fp, 'utf8');
        } catch {
          continue;
        }
        // variants: raw backslashes, json-escaped backslashes, forward slashes;
        // case-insensitive because config stores the original casing. the json
        // form doubles every backslash, so a plain substring gate cannot see it.
        const rxEsc = (s) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
        const escBs = (s) => s.replace(/\\/g, '\\\\');
        let out = txt.replace(new RegExp(rxEsc(escBs(oldGameParent)), 'gi'), escBs(newGameParent));
        out = out.replace(new RegExp(rxEsc(oldGameParent), 'gi'), newGameParent);
        const fwOld = oldGameParent.replace(/\\/g, '/');
        const fwNew = newGameParent.replace(/\\/g, '/');
        out = out.replace(new RegExp(rxEsc(fwOld), 'gi'), fwNew);
        if (out !== txt) fs.writeFileSync(fp, out);
      }
    };
    rewriteJsonPaths(path.join(copy, 'profile'));
    // hard invariant: after preparation NO file anywhere in the copy may still
    // reference the original fixture paths in ANY encoding (plain/escaped/
    // forward/case). a hit means either the rewrite missed a variant or a seed
    // is wrong — continuing would let the apps write into the real fixtures.
    const assertNoFixtureRefs = (dir) => {
      const needles = [];
      for (const base of [SC.fixtureProfile, SC.fixtureGame]) {
        const B = String.fromCharCode(92);
        const fwd = base.split(B).join("/");
        const esc = base.split(B).join(B + B);
        needles.push([base.toLowerCase(), "plain"]);
        needles.push([fwd.toLowerCase(), "forward"]);
        needles.push([esc.toLowerCase(), "escaped"]);
      }
      const walk = (d) => {
        for (const e of fs.readdirSync(d, { withFileTypes: true })) {
          const fp = path.join(d, e.name);
          if (e.isDirectory()) {
            if (!/webview|cache|storage|partitions|network|blob/i.test(e.name)) walk(fp);
            continue;
          }
          if (!/\.(json|txt|ini|cfg|log)$/i.test(e.name)) continue;
          // append-only log artifacts are never read back as paths by either
          // app — fixture-carried log lines are comparison noise, not leaks
          if (/(^|[\\/])logs([\\/]|$)/i.test(fp)) continue;
          let t;
          try { t = fs.readFileSync(fp, 'utf8').toLowerCase(); } catch { continue; }
          for (const [n, kind] of needles) {
            if (t.includes(n)) {
              throw new Error('fixture-path leak in copy: ' + fp + ' still references original fixture (' + kind + ')');
            }
          }
        }
      };
      walk(dir);
    };
    assertNoFixtureRefs(copy);
    // also remap the lowercased keys of the games map in both config files
    for (const cfgName of ['config.json', path.join('silver', 'config.json')]) {
      const cfgPath = path.join(copy, 'profile', cfgName);
      if (!fs.existsSync(cfgPath)) continue;
      try {
        const cfg = JSON.parse(fs.readFileSync(cfgPath, 'utf8'));
        if (!cfg.games) continue;
        const games = {};
        for (const [k, v] of Object.entries(cfg.games)) {
          games[k.toLowerCase().split(oldGameParent).join(newGameParent)] = v;
        }
        cfg.games = games;
        fs.writeFileSync(cfgPath, JSON.stringify(cfg, null, 2));
      } catch {}
    }
    // scenario-seeded files: {profile:[{rel,text|base64}], game:[...]} -- game rels are
    // relative to the game root "<copy>/game/<gamefolder>" resolved via config key.
    const seedRoot = (rel, val, rootDir) => {
      const fp = path.join(rootDir, rel);
      fs.mkdirSync(path.dirname(fp), { recursive: true });
      if (val.base64) fs.writeFileSync(fp, Buffer.from(val.base64, 'base64'));
      else fs.writeFileSync(fp, val.text || '', 'utf8');
    };
    for (const sf of (SC.seedProfile || [])) seedRoot(sf.rel, sf, path.join(copy, 'profile'));
    for (const sf of (SC.seedLocalAppdata || [])) seedRoot(sf.rel, sf, path.join(copy, 'localappdata'));
    for (const rel of (SC.seedGameDelete || [])) {
      // deletion seeds: remove fixture files so scenarios can start from a
      // cleaner state than the shipped fixture (rels use '/' separators)
      for (const sub of fs.readdirSync(path.join(copy, 'game')).filter((d) => fs.existsSync(path.join(copy, 'game', d, 'SilverPalace')))) {
        rimraf(path.join(copy, 'game', sub, rel.split('/').join(path.sep)));
      }
      rimraf(path.join(copy, 'game', rel.split('/').join(path.sep)));
    }
    for (const sf of (SC.seedGame || [])) {
      // game root = the single "<copy>/game/<something>" dir holding SilverPalace
      const gp = path.join(copy, 'game');
      const sub = fs.readdirSync(gp).find((d) => fs.existsSync(path.join(gp, d, 'SilverPalace')));
      seedRoot(sf.rel, sf, path.join(gp, sub || ''));
    }
    log(tag, 'prepared');
  }

  const report = { name: SC.name, channel: SC.channel, args: SC.args, sides: {} };

  // process isolation: unique CDP ports per scenario run so parallel or
  // back-to-back runs never collide; children tracked and awaited instead of
  // blind timer kills. port base derived from the harness pid.
  const PORT_BASE = 19300 + (process.pid % 180) * 2;
  const port1 = SC.port1 || PORT_BASE;
  const port2 = SC.port2 || PORT_BASE + 1;

  // launch both apps
  const electronExe = SC.electronExe;
  const tauriExe = SC.tauriExe;
  killByPort('SilverniaLauncher', port1);
  killByPort('silvernia', port2);
  // orphans from crashed earlier runs carry a DIFFERENT port in their cmdline
  // (port base derives from the harness pid), so the per-port kill misses them;
  // a leftover tauri instance makes the new one exit immediately (single instance
  // / webview lock) -> "cdp connect failed". kill by exe path instead; the user's
  // own install lives outside the harness target/test-copy paths.
  const killByPath = (exePath) => {
    try {
      execSync(
        'powershell -NoProfile -Command "$p = $env:SLN_KILL_PATH; Get-CimInstance Win32_Process | Where-Object { $_.ExecutablePath -eq $p } | ForEach-Object { Stop-Process -Id $_.ProcessId -Force }"',
        { stdio: 'ignore', shell: true, env: { ...process.env, SLN_KILL_PATH: exePath } }
      );
    } catch {}
  };
  killByPath(electronExe);
  killByPath(tauriExe);
  await new Promise((r) => setTimeout(r, 1500));

  const fakeproc = SC.fakeprocExe;
  let fake1 = null;
  if (SC.gameRunning && fakeproc) {
    fake1 = spawn(fakeproc, [], { detached: true, stdio: 'ignore', windowsHide: true });
    fake1.unref();
  }

  // read-only variant: SC.readOnlyDirs = [rel paths inside each copy] get an
  // ACL write-deny for the current user on BOTH copies (identical conditions);
  // lifted again after the run so cleanup can proceed.
  const readOnlyTargets = [];
  for (const copy of [c1, c2]) {
    for (const rel of (SC.readOnlyDirs || [])) {
      readOnlyTargets.push(path.join(copy, rel));
    }
  }
  const user = require('os').userInfo().username;
  for (const t of readOnlyTargets) {
    try {
      fs.mkdirSync(t, { recursive: true });
      execSync(`icacls "${t}" /deny "${user}:(OI)(CI)(WD,AD,WEA,WA,DE,DC)"`, { stdio: 'ignore' });
    } catch (e) {
      log('read-only acl failed for', t, String(e).slice(0, 120));
    }
  }
  const liftReadOnly = () => {
    for (const t of readOnlyTargets) {
      try {
        execSync(`icacls "${t}" /remove:d "${user}" /T`, { stdio: 'ignore' });
      } catch {}
    }
  };

  let fixtureChild = null;
  const fixtureServerEnv = {};
  if (SC.fixtureServer) {
    const fsPort = SC.fixtureServer.port || 8471;
    fixtureChild = spawn(process.execPath, [require('path').join(__dirname, 'fixtureserver.cjs'), String(fsPort)], { stdio: 'ignore' });
    // wait for the listener before launching either side
    await new Promise((res) => {
      const deadline = Date.now() + 5000;
      const probe = () => {
        http.get(`http://127.0.0.1:${fsPort}/dl/gbfixt.zip`, (r) => {
          r.resume();
          res();
        }).on('error', () => {
          if (Date.now() < deadline) setTimeout(probe, 200);
          else res();
        });
      };
      probe();
    });
    fixtureServerEnv.SILVERNIA_GB_API_BASE = `http://127.0.0.1:${fsPort}/gb`;
    fixtureServerEnv.SILVERNIA_NEXUS_API_BASE = `http://127.0.0.1:${fsPort}/nexus`;
    fixtureServerEnv.SILVERNIA_TRANSLATE_BASE = `http://127.0.0.1:${fsPort}/translate`;
    fixtureServerEnv.SILVERNIA_DL_EXTRA_HOSTS = '127.0.0.1';
    fixtureServerEnv.SILVERNIA_SP_UPDATE_BASE = `http://127.0.0.1:${fsPort}/sp/`;
    try {
      fixtureServerEnv.SILVERNIA_SP_UPDATE_PUBKEY = JSON.parse(fs.readFileSync(path.join(__dirname, 'testkey.json'), 'utf8')).publicKey;
    } catch {}
  }

  const env1 = { ...process.env };
  delete env1.ELECTRON_RUN_AS_NODE;
  env1.AZUR_USERDATA = path.join(c1, 'profile');
  env1.SP_DOCUMENTS_DIR = path.join(c1, 'documents');
  env1.SILVERNIA_DOCUMENTS_DIR = path.join(c1, 'documents');
  env1.LOCALAPPDATA = path.join(c1, 'localappdata');
  env1.SLN_HELPER_RECORD = path.join(c1, 'hostlog.jsonl');
  env1.TEMP = env1.TMP = path.join(work, 'tmp-side1');
  for (const d of [env1.LOCALAPPDATA, env1.TEMP]) fs.mkdirSync(d, { recursive: true });
  env1.SP_TEST_OFFLINE = SC.offlineFlag || '';
  Object.assign(env1, fixtureServerEnv);
  const p1 = spawn(electronExe, [`--remote-debugging-port=${port1}`], { env: env1, detached: false, stdio: 'ignore' });

  const env2 = { ...process.env };
  env2.AZUR_USERDATA = path.join(c2, 'profile');
  env2.SP_DOCUMENTS_DIR = path.join(c2, 'documents');
  env2.SILVERNIA_DOCUMENTS_DIR = path.join(c2, 'documents');
  env2.LOCALAPPDATA = path.join(c2, 'localappdata');
  env2.SLN_HELPER_RECORD = path.join(c2, 'hostlog.jsonl');
  env2.TEMP = env2.TMP = path.join(work, 'tmp-side2');
  for (const d of [env2.LOCALAPPDATA, env2.TEMP]) fs.mkdirSync(d, { recursive: true });
  env2.SLN_HOST_LOG = path.join(c2, 'hostlog.jsonl');
  // sp-helper launch recording (vi-setup/vi-open-app/fast-launch shell launches):
  // the helper is the same binary on both sides; records instead of UAC/app starts.
  if (SC.hostScript) {
    const hsPath = path.join(c2, 'hostscript.json');
    fs.writeFileSync(hsPath, JSON.stringify(SC.hostScript));
    env2.SLN_HOST_SCRIPT = hsPath;
  }
  env2.SILVERNIA_RESOURCES = SC.resourcesDir || '';
  env2.WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = `--remote-debugging-port=${port2}`;
  // per-copy WebView2 user-data folder: the default location is shared across
  // instances, so rapid back-to-back scenario runs collide on the folder lock
  // (second instance's webview never starts -> cdp connect failed flake).
  env2.WEBVIEW2_USER_DATA_FOLDER = path.join(c2, 'webview2');
  env2.SP_TEST_OFFLINE = SC.offlineFlag || '';
  Object.assign(env2, fixtureServerEnv);
  const p2 = spawn(tauriExe, [`--remote-debugging-port=${port2}`], { env: env2, detached: false, stdio: 'ignore' });

  const waitExit = (cp) => new Promise((res) => {
    if (!cp || cp.exitCode !== null || cp.killed) return res();
    const to = setTimeout(res, 4000);
    cp.once('exit', () => { clearTimeout(to); res(); });
  });

  log('both launched, connecting CDP', port1, port2);
  const hookEvents = (page) => page.evaluate(() => {
    window.__spEvents = window.__spEvents || [];
    if (window.__spEventsHooked) return;
    window.__spEventsHooked = true;
    try {
      const api = window.silver || window.spApi || window.azur;
      if (api && typeof api.onModQueueApplied === "function") {
        api.onModQueueApplied((payload) => window.__spEvents.push({ channel: "silver:mod-queue-applied", payload }));
      }
      if (api && typeof api.onModsChanged === "function") {
        api.onModsChanged((payload) => window.__spEvents.push({ channel: "sp:toolbox:on-mods-changed", payload }));
      }
      if (api && typeof api.onProgress === "function") {
        api.onProgress((payload) => window.__spEvents.push({ channel: "sp:toolbox:on-progress", payload }));
      }
      if (api && typeof api.onLog === "function") {
        api.onLog((payload) => window.__spEvents.push({ channel: "sp:toolbox:on-log", payload }));
      }
    } catch (e) {}
    if (window.__TAURI__ && window.__TAURI__.event) {
      for (const ch of ['silver:mod-queue-applied', 'sp:toolbox:on-mods-changed', 'sp:toolbox:on-progress', 'sp:toolbox:on-log']) {
        window.__TAURI__.event.listen(ch, (ev) => window.__spEvents.push({ channel: ch, payload: ev.payload }));
      }
    }
  }).catch(() => {});


  const [side1, side2] = await Promise.all([cdpConnect(port1), cdpConnect(port2)]);
  // install event hooks immediately so watcher/startup events are captured too
  const hookEventsEarly = hookEvents;
  await hookEventsEarly(side1.page);
  await hookEventsEarly(side2.page);

  const resolveArgs = (args, copyRoot) => {
    // resolve harness placeholders against the side's own copy so both sides
    // can use stable logical references to dynamic fixture state.
    const rj = (rel) => {
      try { return JSON.parse(fs.readFileSync(path.join(copyRoot, 'profile', rel), 'utf8')); } catch { return null; }
    };
    const resolveOne = (v) => {
      if (Array.isArray(v)) return v.map(resolveOne);
      if (v && typeof v === 'object') { const o = {}; for (const [k, x] of Object.entries(v)) o[k] = resolveOne(x); return o; }
      if (typeof v !== 'string') return v;
      // copy://<rel> resolves into the side's own copy root — needed for any
      // arg that is an absolute file path (import sources, preview images).
      if (v.startsWith('copy://game/')) {
        const gp = path.join(copyRoot, 'game');
        const sub = fs.readdirSync(gp).find((d) => fs.existsSync(path.join(gp, d, 'SilverPalace'))) || '';
        return path.join(gp, sub, v.slice('copy://game/'.length));
      }
      if (v === 'copy://library') return path.join(copyRoot, 'game', 'Silver Palace.ToolboxMods');
      if (v.startsWith('copy://')) return path.join(copyRoot, v.slice('copy://'.length));
      if (v === '__firstQueueId__') { const q = rj('silver-mod-queue.json') || []; return q[0] && q[0].id || ''; }
      if (v === '__firstExtraId__') { const l = rj('silver-extra-mods.json') || []; return l[0] && l[0].id || ''; }
      if (v === '__firstBackupId__') {
        const sd = path.join(copyRoot, 'profile', 'snapshots');
        try { return fs.readdirSync(sd).filter((d) => d.startsWith('backup-')).sort()[0] || ''; } catch { return ''; }
      }
      return v;
    };
    if (typeof args === 'string') return resolveOne(args);
    if (Array.isArray(args)) return args.map(resolveOne);
    if (args && typeof args === 'object') { const o = {}; for (const [k, v] of Object.entries(args)) o[k] = resolveOne(v); return o; }
    return args;
  };

  const invoke = async (page, port, copyRoot) => {
    const effArgs = resolveArgs(SC.args, copyRoot);
    // capture events: the hook was installed right after connect; re-assert in
    // case the page navigated in between.
    await hookEvents(page);
    const result = await page.evaluate(
      async ({ channel, args, repeat }) => {
        // transport helpers: "u8:<base64>" becomes a real Uint8Array in-page so
        // zod instanceof(Uint8Array) checks pass exactly as in production drag-drop.
        const u8ify = (v) => {
          if (typeof v === 'string' && v.startsWith('u8:')) {
            const bin = atob(v.slice(3));
            const arr = new Uint8Array(bin.length);
            for (let i = 0; i < bin.length; i++) arr[i] = bin.charCodeAt(i);
            return arr;
          }
          if (Array.isArray(v)) return v.map(u8ify);
          if (v && typeof v === 'object') { const o = {}; for (const [k, x] of Object.entries(v)) o[k] = u8ify(x); return o; }
          return v;
        };
        args = u8ify(args);
        const invokeOne = async () => {
          // channel -> preload method on window.silver / window.toolbox.
          // both apps expose the same preload surface (the v2 shim is 1:1),
          // so this exercises exactly the path the UI uses.
          const MAP = {
            "silver:workshop-toggle": ["silver", "workshopToggle"],
            "silver:workshop-uninstall": ["silver", "workshopUninstall"],
            "silver:workshop-open": ["silver", "workshopOpen"],
            "silver:workshop-dismiss": ["silver", "dismissWorkshop"],
            "silver:workshop-nexus-key": ["silver", "workshopNexusKey"],
            "silver:workshop-install": ["silver", "workshopInstall"],
            "silver:mod-set-priority": ["silver", "modSetPriority"],
            "silver:mod-rename": ["silver", "modRename"],
            "silver:mod-bulk-action": ["silver", "modBulkAction"],
            "silver:mod-meta-set": ["silver", "modMetaSet"],
            "silver:mod-queue-remove": ["silver", "modQueueRemove"],
            "silver:mod-queue-flush": ["silver", "modQueueFlush"],
            "silver:mod-queue-apply-restart": ["silver", "modQueueApplyRestart"],
            "silver:extra-mods-toggle": ["silver", "extraModsToggle"],
            "silver:extra-mods-delete": ["silver", "extraModsDelete"],
            "silver:extra-mods-import": ["silver", "extraModsImport"],
            "silver:screenshots-delete": ["silver", "screenshotsDelete"],
            "silver:screenshots-open-dir": ["silver", "screenshotsOpenDir"],
            "silver:screenshot-set-cover": ["silver", "screenshotSetCover"],
            "silver:backup-create": ["silver", "backupCreate"],
            "silver:backup-restore": ["silver", "backupRestore"],
            "silver:backup-delete": ["silver", "backupDelete"],
            "silver:backup-open-dir": ["silver", "backupOpenDir"],
            "sp:toolbox:mods": ["silver", "mods"],
            "mods:workshop-toggle-like": ["toolbox", "modWorkshopToggleLike"],
            "sp:toolbox:select-game": ["silver", "selectGame"],
            "sp:toolbox:browse-game": ["silver", "browseGame"],
            "sp:toolbox:browse-launcher": ["silver", "browseLauncher"],
            "silver:fps-osd-set": ["silver", "fpsOsdSet"],
            "silver:launch-args-set": ["silver", "launchArgsSet"],
            "silver:gemini-key-set": ["silver", "geminiKeySet"],
            "silver:app-update-prefs-set": ["silver", "appUpdatePrefsSet"],
            "silver:gh-star-repo": ["silver", "ghStarRepo"],
            "silver:proxy-dll-set": ["silver", "proxyDllSet"],
            "sp:toolbox:save-settings": ["silver", "saveSettings"],
            "sp:toolbox:set-frame-source": ["silver", "setFrameSource"],
            "sp:toolbox:set-reshade-proxy": ["silver", "setReShadeProxy"],
            "sp:toolbox:set-freecam-dither": ["silver", "setFreeCamDither"],
          "sp:toolbox:vi-enable": ["silver", "viEnable"],
          "sp:toolbox:vi-disable": ["silver", "viDisable"],
            "sp:toolbox:set-ray-tracing": ["silver", "setRayTracing"],
            "sp:toolbox:set-low-latency": ["silver", "setLowLatency"],
            "sp:toolbox:set-fast-boot": ["silver", "setFastBoot"],
            "sp:toolbox:consolidate-ingame": ["silver", "consolidateInGame"],
          "sp:toolbox:vi-enable": ["silver", "viEnable"],
          "sp:toolbox:vi-disable": ["silver", "viDisable"],
          "sp:toolbox:vi-setup": ["silver", "viSetup"],
          "sp:toolbox:vi-open-app": ["silver", "viOpenApp"],
          "sp:toolbox:vi-config-set": ["silver", "viConfigSet"],
          "sp:toolbox:launch": ["silver", "launch"],
          "sp:toolbox:fast-launch": ["silver", "fastLaunch"],
            "sp:toolbox:save-freecam-config": ["silver", "saveFreeCamConfig"],
            "sp:toolbox:install": ["silver", "install"],
            "sp:toolbox:recover": ["silver", "recover"],
            "sp:toolbox:restore": ["silver", "restore"],
            "sp:toolbox:restore-signature": ["silver", "restoreSignature"],
            "sp:toolbox:install-mfg6x": ["silver", "installMfg6x"],
            "sp:toolbox:uninstall-mfg6x": ["silver", "uninstallMfg6x"],
            "sp:toolbox:select-gpu-pack": ["silver", "selectGpuPack"],
            "sp:toolbox:relaunch-admin": ["silver", "relaunchAsAdmin"],
            "sp:toolbox:download-module": ["silver", "downloadModule"],
            "sp:toolbox:import-module": ["silver", "importModule"],
            "sp:toolbox:browse-module": ["silver", "browseModule"],
            "sp:toolbox:remove-module": ["silver", "removeModule"],
            "sp:toolbox:open-module-netdisk": ["silver", "openModuleNetdisk"],
            "sp:toolbox:cancel": ["silver", "cancel"],
            "sp:filters:sync": ["silver", "filterSync"],
            "sp:filters:apply": ["silver", "filterApply"],
            "sp:filters:import-pack": ["silver", "filterImportPack"],
            "sp:filters:browse-pack": ["silver", "filterBrowsePack"],
            "sp:filters:remove-pack": ["silver", "filterRemovePack"],
            "sp:filters:import-presets": ["silver", "filterImportPresets"],
            "sp:filters:browse-presets": ["silver", "filterBrowsePresets"],
            "sp:filters:remove-user-preset": ["silver", "filterRemoveUserPreset"],
            "sp:filters:set-cover": ["silver", "filterSetCover"],
            "sp:filters:open-folder": ["silver", "filterOpenFolder"],
            "sp:filters:open-netdisk": ["silver", "filterOpenNetdisk"],
            "sp:presets:save-current": ["silver", "presetSaveCurrent"],
            "sp:presets:apply": ["silver", "presetApply"],
            "sp:presets:export": ["silver", "presetExport"],
            "sp:presets:import": ["silver", "presetImport"],
            "sp:presets:remove": ["silver", "presetRemove"],
            "sp:presets:sync-to-shared": ["silver", "presetSyncToShared"],
            "sp:presets:adopt-shared": ["silver", "presetAdoptShared"]
          };
          const entry = MAP[channel];
          if (!entry) throw new Error("no method mapping for " + channel);
          const fn = window[entry[0]] && window[entry[0]][entry[1]];
          if (typeof fn !== "function") throw new Error("method missing: " + entry[0] + "." + entry[1]);
          if (Array.isArray(args) && channel === "sp:filters:set-cover") return fn(...args);
          return fn(args);
        };
        const outs = [];
        for (let i = 0; i < (repeat || 1); i++) {
          try {
            outs.push({ ok: true, value: await invokeOne() });
          } catch (e) {
            outs.push({ ok: false, error: String((e && e.message) || e) });
          }
        }
        return outs;
      },
      { channel: SC.channel, args: effArgs, repeat: SC.repeat || 1 }
    );
    await new Promise((r) => setTimeout(r, 1200));
    try {
      const events = await page.evaluate(() => window.__spEvents || []);
      return { result, events };
    } catch (e) {
      if (SC.expectQuit && /Target.*(closed|destroyed)|browser has been closed/i.test(String(e))) {
        return { result, events: [], quit: true };
      }
      throw e;
    }
  };

  // pre-invocations (setup writes whose results are not part of the measured diff)
  const runPre = async (page, copyRoot) => {
    for (const pre of (SC.pre || [])) {
      const preArgs = resolveArgs(pre.args, copyRoot);
      await page.evaluate(async ({ channel, args }) => {
        const MAP = {
          "silver:workshop-toggle": ["silver", "workshopToggle"],
          "silver:workshop-uninstall": ["silver", "workshopUninstall"],
          "silver:backup-create": ["silver", "backupCreate"],
          "silver:backup-restore": ["silver", "backupRestore"],
          "silver:backup-delete": ["silver", "backupDelete"],
          "silver:mod-meta-set": ["silver", "modMetaSet"],
          "silver:mod-rename": ["silver", "modRename"],
          "silver:mod-bulk-action": ["silver", "modBulkAction"],
          "silver:mod-set-priority": ["silver", "modSetPriority"],
          "silver:extra-mods-toggle": ["silver", "extraModsToggle"],
          "silver:extra-mods-delete": ["silver", "extraModsDelete"],
          "silver:mod-queue-remove": ["silver", "modQueueRemove"],
          "silver:mod-queue-flush": ["silver", "modQueueFlush"],
          "sp:toolbox:mods": ["silver", "mods"],
          "sp:toolbox:install": ["silver", "install"],
          "sp:toolbox:recover": ["silver", "recover"],
          "sp:toolbox:restore": ["silver", "restore"],
          "sp:toolbox:download-module": ["silver", "downloadModule"],
          "sp:toolbox:import-module": ["silver", "importModule"],
          "sp:toolbox:remove-module": ["silver", "removeModule"],
          "sp:toolbox:select-gpu-pack": ["silver", "selectGpuPack"],
          "sp:toolbox:set-freecam-dither": ["silver", "setFreeCamDither"],
          "sp:toolbox:vi-enable": ["silver", "viEnable"],
          "sp:toolbox:vi-disable": ["silver", "viDisable"],
          "sp:toolbox:save-freecam-config": ["silver", "saveFreeCamConfig"],
          "sp:toolbox:install-mfg6x": ["silver", "installMfg6x"],
          "sp:toolbox:uninstall-mfg6x": ["silver", "uninstallMfg6x"]
        };
        const e2 = MAP[channel];
        if (!e2) throw new Error('pre: no mapping ' + channel);
        return window[e2[0]][e2[1]](args);
      }, { channel: pre.channel, args: preArgs });
      await new Promise((r) => setTimeout(r, 1000));
    }
  };
  log('pre-invoking setup writes');
  await runPre(side1.page, c1);
  await runPre(side2.page, c2);
  await new Promise((r) => setTimeout(r, 1000));

  // cross-version copy: after pre-invocations, clone one side's fixture subtrees
  // over the other so the measured invocation runs on state produced by the
  // OTHER implementation (e.g. tauri-installed game tree restored by electron).
  if (SC.crossCopy) {
    const src = SC.crossCopy.from === 'tauri' ? c2 : c1;
    const dst = SC.crossCopy.from === 'tauri' ? c1 : c2;
    for (const rel of SC.crossCopy.rels || ['game']) {
      const sroot = path.join(src, rel);
      const droot = path.join(dst, rel);
      rimraf(droot);
      copyDir(sroot, droot);
    }
    // config carry-over: the install memo lives in profile/silver/config.json
    // keyed by the game root path — copy it with every source-side path string
    // rewritten to the destination copy so memo lookups hit.
    if (SC.crossCopy.withConfig) {
      const cfgRel = path.join('profile', 'silver', 'config.json');
      try {
        let text = fs.readFileSync(path.join(src, cfgRel), 'utf8');
        const variants = (x) => {
          const fwd = x.split(String.fromCharCode(92)).join("/");
          const out = new Set([x, fwd, x.toLowerCase(), fwd.toLowerCase()]);
          const bs2 = fwd.split("/").join(String.fromCharCode(92) + String.fromCharCode(92));
          out.add(bs2); out.add(bs2.toLowerCase());
          return [...out];
        };
        const pairs = [];
        const sv = variants(src), dv = variants(dst);
        for (let i = 0; i < sv.length && i < dv.length; i++) {
          if (sv[i] !== dv[i]) pairs.push([sv[i], dv[i]]);
        }
        for (const [a, b] of pairs) text = text.split(a).join(b);
        fs.writeFileSync(path.join(dst, cfgRel), text);
        // lastgood mirrors config on save
        try { fs.writeFileSync(path.join(dst, 'profile', 'silver', 'config.lastgood.json'), text); } catch {}
      } catch (e) { log('crossCopy config carry failed', String(e)); }
    }
    log('crossCopy applied', SC.crossCopy.from, (SC.crossCopy.rels || ['game']).join(','));
  }

  // snapshot the pre-invoke trees (after app startup settles)
  await new Promise((r) => setTimeout(r, 1500));
  const preIgnore = ignoreListFiltered();
  report.sides.electron = { treeBefore: treeMap(c1, preIgnore) };
  report.sides.tauri = { treeBefore: treeMap(c2, preIgnore) };
  // fixture immutability snapshots (cheap: file count + total size + newest mtime)
  const fixtureStamp = (root) => {
    let count = 0, size = 0, newest = 0;
    const walk = (d) => {
      for (const e of fs.readdirSync(d, { withFileTypes: true })) {
        const fp = path.join(d, e.name);
        if (e.isDirectory()) walk(fp);
        else {
          const st = fs.statSync(fp);
          count++; size += st.size; newest = Math.max(newest, st.mtimeMs);
        }
      }
    };
    walk(root);
    return count + ':' + size + ':' + newest;
  };
  const stampProfile0 = fixtureStamp(SC.fixtureProfile);
  const stampGame0 = fixtureStamp(SC.fixtureGame);

  // expectQuit: relaunch-admin & co really quit the electron app 150ms after the
  // invoke returns; the rust RecordingHost only records the quit. Capture whatever
  // the invoke managed to return and tolerate the target dying mid-capture.
  const invokeTolerant = async (page, port, copyRoot) => {
    try {
      return await invoke(page, port, copyRoot);
    } catch (e) {
      if (SC.expectQuit && /Target.*(closed|destroyed)|browser has been closed/i.test(String(e))) {
        return { result: [{ ok: true, value: '<QUIT-BEFORE-RESULT>' }], events: [], quit: true };
      }
      throw e;
    }
  };
  log('invoking in electron (copy1)');
  const r1 = await invokeTolerant(side1.page, port1, c1);
  report.sides.electron = { ...r1, treeBefore: report.sides.electron.treeBefore };
  log('invoking in tauri (copy2)');
  const r2 = await invokeTolerant(side2.page, port2, c2);
  report.sides.tauri = { ...r2, treeBefore: report.sides.tauri.treeBefore };

  // shut both down before tree diff (flush writes): kill the tracked children
  // scoped by their unique ports, then wait for process exit instead of a timer.
  try {
    await side1.browser.close();
  } catch {}
  try {
    await side2.browser.close();
  } catch {}
  killByPort('SilverniaLauncher', port1);
  killByPort('silvernia', port2);
  try { p1.kill(); } catch {}
  try { p2.kill(); } catch {}
  await Promise.all([waitExit(p1), waitExit(p2)]);
  if (fixtureChild) {
    try { fixtureChild.kill(); } catch {}
  }
  liftReadOnly();
  // second pass right before any rm: inherited denies can linger on children
  try {
    execSync(`icacls "${work}" /remove:d "${user}" /T /C`, { stdio: 'ignore' });
  } catch {}
  if (fake1) {
    try {
      execSync('powershell -NoProfile -Command "Get-Process SilverPalaceClient-Win64-Shipping -ErrorAction SilentlyContinue | Stop-Process -Force"', { stdio: 'ignore' });
    } catch {}
  }
  await new Promise((r) => setTimeout(r, 1500));

  // (a) compare normalized return values
  const normE = normalize(report.sides.electron.result, c1);
  const normT = normalize(report.sides.tauri.result, c2);
  // key order inside launcher-own JSON objects is accepted as a difference
  // (lead decision): canonicalize object keys recursively before comparing.
  const canon = (v) => {
    if (Array.isArray(v)) return v.map(canon);
    if (v && typeof v === 'object') {
      const o = {};
      for (const k of Object.keys(v).sort()) o[k] = canon(v[k]);
      return o;
    }
    return v;
  };
  const returnEqual = JSON.stringify(canon(normE)) === JSON.stringify(canon(normT));
  // (b) compare events
  const evE = normalize(report.sides.electron.events, c1);
  const evT = normalize(report.sides.tauri.events, c2);
  const eventsEqual = JSON.stringify(evE) === JSON.stringify(evT);
  // (c) tree diff of write-caused changes only:
  //   for each side, the change-set = files created/modified/deleted by the invoke.
  //   sets of changed paths must match; content of changed files is compared
  //   after normalization (paths + timestamps scrubbed), so volatile-but-identical
  //   rewrites pass while genuinely different bytes fail.
  const changedSet = (before, after) => {
    const out = new Map();
    for (const [k, v] of after) {
      const b = before.get(k);
      if (!b || b.sha !== v.sha) out.set(k, { kind: b ? 'modified' : 'created', sha: v.sha, rel: v.rel });
    }
    for (const [k, v] of before) {
      if (!after.has(k)) out.set(k, { kind: 'deleted', sha: '', rel: v.rel });
    }
    return out;
  };
  const postIgnore = ignoreListFiltered();
  const map1 = treeMap(c1, postIgnore);
  const map2 = treeMap(c2, postIgnore);
  const cs1 = changedSet(report.sides.electron.treeBefore, map1);
  const cs2 = changedSet(report.sides.tauri.treeBefore, map2);
  const diffs = [];
  for (const [k, v1] of cs1) {
    const v2 = cs2.get(k);
    if (!v2) diffs.push({ kind: 'change-only-in-electron', path: v1.rel, change: v1.kind });
    else if (v1.kind !== v2.kind) diffs.push({ kind: 'change-kind-diff', path: v1.rel, e: v1.kind, t: v2.kind });
    else if (v1.sha !== v2.sha && v1.kind !== 'deleted') {
      // content differs -- compare normalized text for json/text-like files
      const p1 = require('path').join(c1, v1.rel);
      const p2 = require('path').join(c2, v2.rel);
      let tdiff = null;
      try {
        const raw1 = fs.readFileSync(p1);
        const raw2 = fs.readFileSync(p2);
        const isText = (b) => !b.slice(0, 8000).includes(0);
        if (isText(raw1) && isText(raw2)) {
          const n1 = normalize(raw1.toString('utf8'), c1);
          const n2 = normalize(raw2.toString('utf8'), c2);
          if (n1 === n2) tdiff = 'normalized-equal';
        }
      } catch {}
      if (tdiff === 'normalized-equal') continue;
      const dbg = {};
      try {
        const raw1 = fs.readFileSync(p1);
        const raw2 = fs.readFileSync(p2);
        if (!raw1.slice(0, 8000).includes(0) && !raw2.slice(0, 8000).includes(0)) {
          const n1 = normalize(raw1.toString('utf8'), c1);
          const n2 = normalize(raw2.toString('utf8'), c2);
          let pos = -1;
          for (let i = 0; i < Math.min(n1.length, n2.length); i++) {
            if (n1[i] !== n2[i]) { pos = i; break; }
          }
          dbg.normFirstDiff = pos;
          dbg.normLen = [n1.length, n2.length];
          dbg.n1snip = n1.slice(Math.max(0, pos - 40), pos + 90);
          dbg.n2snip = n2.slice(Math.max(0, pos - 40), pos + 90);
        }
      } catch {}
      diffs.push({ kind: 'content-diff', path: v1.rel, sha1: v1.sha.slice(0, 12), sha2: v2.sha.slice(0, 12), ...dbg });
    }
  }
  for (const [k, v2] of cs2) {
    if (!cs1.has(k)) diffs.push({ kind: 'change-only-in-tauri', path: v2.rel, change: v2.kind });
  }

  report.compare = {
    returnEqual,
    eventsEqual,
    treeDiffCount: diffs.length,
    treeDiffs: diffs.slice(0, 80),
    normElectron: normE,
    normTauri: normT,
    eventsElectron: evE,
    eventsTauri: evT,
  };
  let verdict = returnEqual && eventsEqual && diffs.length === 0 ? 'MATCH' : 'DIFF';
  if (verdict === 'DIFF' && SC.allow) {
    verdict = 'ALLOWED';
    report.allowReason = SC.allow;
  }
  report.verdict = verdict;
  const outPath = path.join(work, 'write-report.json');
  fs.writeFileSync(outPath, JSON.stringify(report, null, 2));
  if (fixtureStamp(SC.fixtureProfile) !== stampProfile0 || fixtureStamp(SC.fixtureGame) !== stampGame0) {
    verdict = 'ERR';
    console.error('FIXTURE MUTATED during the run — a copy leaked writes into the real fixture');
    report.fixtureMutated = true;
  }
  console.log(`WRITE-HARNESS ${verdict} channel=${SC.channel} return=${returnEqual ? 'same' : 'DIFF'} events=${eventsEqual ? 'same' : 'DIFF'} treeDiffs=${diffs.length} report=${outPath}`);
  if (!KEEP) {
    // keep the report, drop the copies
    const rep = fs.readFileSync(outPath, 'utf8');
    const keepDir = path.join(process.env.TEMP || '.', 'sln-write-reports');
    fs.mkdirSync(keepDir, { recursive: true });
    fs.writeFileSync(path.join(keepDir, `${SC.name || 'scenario'}-report.json`), rep);
    rimraf(work);
    console.log(`WRITE-HARNESS cleanup done (report copied to ${keepDir})`);
  }
  process.exit(verdict === 'MATCH' ? 0 : 1);
}

main().catch((e) => {
  console.error('WRITE-HARNESS-ERROR', e);
  process.exit(2);
});
