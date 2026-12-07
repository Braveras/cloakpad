// i18n check without a browser: loads the <script src="i18n/*.js"> tags of index.html in the SAME order
// and runs I18N.selfTest() (same keys and placeholders in all 8 languages, Rust message patterns).
// Usage: node tools/check-i18n.js        (run by CI)
'use strict';
const fs = require('fs'), vm = require('vm'), path = require('path');

const ui = path.join(__dirname, '..', 'crates', 'cloakpad-app', 'ui');
const html = fs.readFileSync(path.join(ui, 'index.html'), 'utf8');
const scripts = [...html.matchAll(/<script src="i18n\/([\w-]+)\.js"><\/script>/g)].map((m) => m[1]);
if (scripts[0] !== 'core' || scripts.length < 10) { console.error('index.html does not load core.js + 8 languages + extras:', scripts); process.exit(1); }

// Chainable DOM stub (library.js builds its interface on load): any property or call returns another stub.
function stub() { const f = function () { return stub(); }; return new Proxy(f, { get: (_, k) => (k === Symbol.toPrimitive ? () => '' : k === 'length' ? 0 : k === 'then' ? undefined : stub()), set: () => true, apply: () => stub(), construct: () => stub() }); }
const ctx = {
  navigator: { languages: ['es'] },
  localStorage: { getItem() { return null; }, setItem() {} },
  document: stub(), h: stub(), window: {}, setTimeout() {}, setInterval() {},
  console, Intl,
};
vm.createContext(ctx);
const src = scripts.map((n) => fs.readFileSync(path.join(ui, 'i18n', n + '.js'), 'utf8')).join('\n') + '\n;globalThis.__r = I18N.selfTest();';
vm.runInContext(src, ctx);
console.log('scripts:', scripts.join(', '));
console.log(JSON.stringify(ctx.__r, null, 2));
process.exit(ctx.__r.ok ? 0 : 1);
