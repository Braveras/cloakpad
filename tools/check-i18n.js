// i18n check without a browser. Usage: node tools/check-i18n.js        (run by CI)
//
// 1. Loads the <script src="i18n/*.js"> tags of index.html in the SAME order and runs I18N.selfTest()
//    (same keys and placeholders in all 8 languages, Rust message patterns resolve to their translations).
// 2. Rust -> UI contract: English is the source language of every message the Rust code emits. The 'm.*' / 'd.*'
//    templates in ui/i18n/en.js must be the exact sentences found in the Rust sources, and every user-visible
//    sentence found in the Rust sources must match a template and be translated in EVERY language
//    (so a new or reworded Rust message cannot silently stay untranslated).
'use strict';
const fs = require('fs'), vm = require('vm'), path = require('path');

const root = path.join(__dirname, '..');
const ui = path.join(root, 'crates', 'cloakpad-app', 'ui');
const html = fs.readFileSync(path.join(ui, 'index.html'), 'utf8');
const scripts = [...html.matchAll(/<script src="i18n\/([\w-]+)\.js"><\/script>/g)].map((m) => m[1]);
if (scripts[0] !== 'core' || scripts.length < 10) { console.error('index.html does not load core.js + 8 languages + extras:', scripts); process.exit(1); }

// Chainable DOM stub (library.js builds its interface on load): any property or call returns another stub.
function stub() { const f = function () { return stub(); }; return new Proxy(f, { get: (_, k) => (k === Symbol.toPrimitive ? () => '' : k === 'length' ? 0 : k === 'then' ? undefined : stub()), set: () => true, apply: () => stub(), construct: () => stub() }); }
const ctx = {
  navigator: { languages: ['en'] },
  localStorage: { getItem() { return null; }, setItem() {} },
  document: stub(), h: stub(), window: {}, setTimeout() {}, setInterval() {},
  console, Intl,
};
vm.createContext(ctx);
const src = scripts.map((n) => fs.readFileSync(path.join(ui, 'i18n', n + '.js'), 'utf8')).join('\n')
  + '\n;globalThis.__r = I18N.selfTest(); globalThis.__tmIn = I18N.tmIn; globalThis.__langs = I18N.LANGS.map((l) => l[0]);'
  + '\n;globalThis.__en = (function () { const d = {}; return d; })();';
vm.runInContext(src, ctx);
console.log('scripts:', scripts.join(', '));
console.log(JSON.stringify(ctx.__r, null, 2));
let failed = !ctx.__r.ok;

// ── Rust messages ─────────────────────────────────────────────────────────────────────────────────────────────
// English dictionary (m.* / d.* templates), read textually from en.js.
const enSrc = fs.readFileSync(path.join(ui, 'i18n', 'en.js'), 'utf8');
const templates = {};
for (const m of enSrc.matchAll(/'([md]\.\w+)':\s*'((?:[^'\\]|\\.)*)'/g)) templates[m[1]] = m[2].replace(/\\'/g, "'");
const MSG_SKIP = new Set(['m.calibOk', 'm.calibBad', 'm.calibL', 'm.calibR']); // composed in JS from pieces, not sentences

function rustFiles(dir, out) {
  for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, e.name);
    if (e.isDirectory()) rustFiles(p, out); else if (p.endsWith('.rs')) out.push(p);
  }
  return out;
}
// Files whose strings are not UI messages or are deliberately not translated:
//  - platform/linux, platform/unsupported.rs: Linux/macOS diagnostics (not part of the Windows UI translation yet)
//  - the CLI / MCP crates: console output for developers
//  - control/: the local control channel (CLI/MCP), developer-facing English
//  - install.rs: the UI shows the translated inst.err.* / inst.ok.* text; the technical `detail` is appended verbatim
//  - core/src/update.rs, selfupdate.rs: the UI shows the translated upd.res.* text (by error code); the technical `detail` is only for the CLI/log
//  - library.rs: validation errors for profile-library contributors (English, like profiles/*.json)
const IGNORE_DIRS = ['platform/linux/', 'platform/unsupported.rs', 'control/', 'install.rs', 'cloakpad-core/src/update.rs', 'cloakpad-core/src/selfupdate.rs', 'library.rs'];
const files = [...rustFiles(path.join(root, 'crates', 'cloakpad-core', 'src'), []), ...rustFiles(path.join(root, 'crates', 'cloakpad-app', 'src'), [])]
  .filter((f) => !IGNORE_DIRS.some((d) => f.split(path.sep).join('/').includes(d)));

// Lines that emit user-visible text: errors, snapshot messages, diagnostics checks, calibration text.
const EMIT = /\b(Err\(|map_err|say\(|set\(|\.message =|text:|c\(Level|detail:|title:|return ")/;
const NOT_UI = /applog::|println|assert|panic!|expect\(|^\s*\/\//;
// Sentences found by the scan that are intentionally not in the translation table (each with the reason).
const ALLOWED_UNTRANSLATED = [
  /^(cannot read settings|settings file is not valid)/,   // CLI-only (Settings::read_only): terminal output
  /^Could not open HidHide/,                               // CLI-only (`hh-status`)
  /^this controller does not support output reports/,      // internal/CLI error of the raw output-report command
  /^there is an unrestored backup/,                        // internal io::Error, logged; the UI shows its own sentence
  /^\[Controller\]/,                                       // issue-report text, not UI
  /^(Unknown report type\.|unknown component)/,            // unreachable from the UI: the UI only sends fixed ids
];

const found = []; // { file, line, text }
for (const f of files) {
  let lines = fs.readFileSync(f, 'utf8').split(/\r?\n/);
  const ti = lines.findIndex((l) => /#\[cfg\(test\)\]/.test(l));
  if (ti >= 0) lines = lines.slice(0, ti);
  lines.forEach((l, i) => {
    if (!EMIT.test(l) || NOT_UI.test(l)) return;
    for (const m of l.matchAll(/"((?:[^"\\]|\\.)*)"/g)) {
      const text = m[1].replace(/\{[^{}]*\}/g, '{1}');
      if (/ /.test(text) && /[A-Za-z]{3}/.test(text)) found.push({ file: path.relative(root, f).split(path.sep).join('/'), line: i + 1, text });
    }
  });
}

const esc = (s) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
const fill = (tpl) => tpl.replace(/\{\d\}/g, 'X');
const re = (tpl) => new RegExp('^' + esc(tpl).replace(/\\\{\d\\\}/g, '[\\s\\S]*?').replace(/HidHide/g, '[A-Za-z][\\w .+-]*?') + '$');
const patterns = Object.entries(templates).filter(([k]) => !MSG_SKIP.has(k)).map(([k, t]) => ({ k, re: re(t) }));
const errs = [];

// (a) every template must come from the Rust sources (no stale templates). Compare fragment by fragment.
const rustText = files.map((f) => fs.readFileSync(f, 'utf8')).join('\n').replace(/\\\r?\n\s*/g, ''); // join `\` line continuations
for (const [k, tpl] of Object.entries(templates)) {
  if (MSG_SKIP.has(k)) continue;
  const frags = tpl.replace(/HidHide/g, '{HIDER_NAME}').split(/\{\d\}/).filter((x) => x.trim().length > 2);
  const alt = tpl.split(/\{\d\}/).filter((x) => x.trim().length > 2);
  const inRust = (fr) => rustText.includes(fr);
  if (!(frags.every(inRust) || alt.every(inRust))) errs.push(`stale template ${k}: not found in the Rust sources (“${tpl.slice(0, 70)}”)`);
}

// (b) every sentence emitted by Rust has a template, and the template is translated in every language.
const langs = ctx.__langs.filter((l) => l !== 'en');
for (const s of found) {
  if (ALLOWED_UNTRANSLATED.some((r) => r.test(s.text))) continue;
  const text = s.text.replace(/\{1\}/g, 'X');
  const hit = patterns.find((p) => p.re.test(text));
  if (!hit) { errs.push(`${s.file}:${s.line}: no i18n template for Rust message “${s.text}”`); continue; }
  for (const lang of langs) {
    const tr = ctx.__tmIn(text, lang);
    if (tr === text) errs.push(`${s.file}:${s.line}: “${s.text}” is not translated in ${lang} (template ${hit.k})`);
  }
}
console.log(`rust messages scanned: ${found.length} in ${files.length} files, ${patterns.length} templates`);
if (errs.length) { console.error(errs.join('\n')); failed = true; } else console.log('rust messages: ok');
process.exit(failed ? 1 : 0);
