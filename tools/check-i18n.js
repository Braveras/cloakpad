// Comprobación de i18n sin navegador: carga los <script src="i18n/*.js"> de index.html en el MISMO orden
// y ejecuta I18N.selfTest() (mismas claves y marcadores en los 8 idiomas, patrones de mensajes de Rust).
// Uso: node tools/check-i18n.js        (lo ejecuta el CI)
'use strict';
const fs = require('fs'), vm = require('vm'), path = require('path');

const ui = path.join(__dirname, '..', 'crates', 'cloakpad-app', 'ui');
const html = fs.readFileSync(path.join(ui, 'index.html'), 'utf8');
const scripts = [...html.matchAll(/<script src="i18n\/([\w-]+)\.js"><\/script>/g)].map((m) => m[1]);
if (scripts[0] !== 'core' || scripts.length < 10) { console.error('index.html no carga core.js + 8 idiomas + extras:', scripts); process.exit(1); }

// Stub de DOM encadenable (library.js construye su interfaz al cargarse): cualquier propiedad o llamada devuelve otro stub.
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
