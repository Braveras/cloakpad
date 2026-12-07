/* ───────────────────────── i18n de Cloakpad (sin dependencias) ─────────────────────────
   Idiomas: es (base), en, pt (pt-BR), fr, de, it, ja, zh-Hans. Ver también ui/I18N.md.

   ARQUITECTURA
   - Un diccionario por idioma en ui/i18n/<código>.js: I18N.add('en', { 'clave.estable': 'texto', ... }).
     es.js es la fuente de verdad; el resto debe tener las mismas claves y los mismos {marcadores}
     (I18N.selfTest() en la consola lo verifica). Si falta una clave en un idioma se usa la española y,
     si tampoco existe, la propia clave.
   - t(clave, {n: 3, name: 'x'}) interpola {n} y {name}. Plurales: si params.n es un número se busca
     'clave.one' / 'clave.other' / 'clave.few'... (Intl.PluralRules del idioma) antes que 'clave'.
   - HTML estático: data-i18n="clave" (texto), data-i18n-title, data-i18n-aria (aria-label),
     data-i18n-ph (placeholder). El texto español escrito en el HTML es solo el valor inicial.
   - Texto generado por JS: siempre con t(...). Al cambiar de idioma se llama a I18N.onChange(fn) para
     reconstruir lo dinámico.
   - Mensajes que vienen de Rust (Snapshot.message, calib.text, diagnóstico, errores de comandos): tm(texto).
     Las claves 'm.*' y 'd.*' de es.js contienen la frase española EXACTA de Rust con {1},{2}… en lugar de
     las partes variables; de ellas se construyen las expresiones regulares automáticamente. tm() traduce
     con la plantilla del idioma activo y devuelve el original si nada coincide.
   - Idioma elegido: localStorage 'cloakpad.lang' = 'auto' | código. 'auto' usa navigator.languages (zh-* →
     zh-Hans) con fallback en. El menú de la bandeja (Rust) se actualiza con el comando set_language.

   AÑADIR UN IDIOMA: crear i18n/<código>.js copiando es.js; añadir <script> en index.html; añadir
   [código, 'Nombre propio'] a LANGS aquí; añadir una fila a tray_labels() en src/main.rs.
   AÑADIR UNA CADENA: clave en es.js (+ todos los idiomas); en HTML data-i18n, en JS t('clave').
   Si es un mensaje nuevo de Rust: clave 'm.…'/'d.…' con la frase exacta y {1}.. para lo variable.
   ──────────────────────────────────────────────────────────────────────────────────────── */
const I18N = (() => {
  const LANGS = [['es', 'Español'], ['en', 'English'], ['pt', 'Português'], ['fr', 'Français'], ['de', 'Deutsch'], ['it', 'Italiano'], ['ja', '日本語'], ['zh-Hans', '简体中文']];
  const CODES = LANGS.map((l) => l[0]);
  const dicts = {};
  const LS = 'cloakpad.lang';
  let cur = 'es', pref = 'auto';
  const listeners = [];
  const MSG_SKIP = new Set(['m.calibOk', 'm.calibBad', 'm.calibL', 'm.calibR']);

  function add(lang, d) { dicts[lang] = Object.assign(dicts[lang] || {}, d); }

  function resolve(p) {
    if (CODES.includes(p)) return p;
    for (const raw of (navigator.languages && navigator.languages.length ? navigator.languages : [navigator.language || 'en'])) {
      const l = String(raw).toLowerCase();
      if (l.startsWith('zh')) return 'zh-Hans';
      const base = l.split('-')[0];
      if (CODES.includes(base)) return base;
    }
    return 'en';
  }

  const rules = {};
  function plural(lang, n) {
    const loc = lang === 'zh-Hans' ? 'zh' : lang;
    return (rules[loc] || (rules[loc] = new Intl.PluralRules(loc))).select(n);
  }
  function interp(s, params) {
    if (!params) return s;
    return s.replace(/\{(\w+)\}/g, (m, k) => (params[k] !== undefined && params[k] !== null ? String(params[k]) : m));
  }
  function lookup(lang, key, params) {
    const d = dicts[lang];
    if (!d) return undefined;
    if (params && typeof params.n === 'number') {
      const v = d[key + '.' + plural(lang, params.n)] ?? d[key + '.other'];
      if (v !== undefined) return v;
    }
    return d[key];
  }
  function tIn(lang, key, params) {
    let v = lookup(lang, key, params);
    if (v === undefined && lang !== 'es') v = lookup('es', key, params);
    return interp(v === undefined ? key : v, params);
  }
  const t = (key, params) => tIn(cur, key, params);

  // ── mensajes de Rust ──
  const esc = (s) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  let table = null;
  function buildTable() {
    const es = dicts.es || {};
    table = Object.keys(es)
      .filter((k) => /^[md]\./.test(k) && !MSG_SKIP.has(k))
      .map((k) => {
        const tpl = es[k];
        const n = (tpl.match(/\{\d\}/g) || []).length;
        let i = 0, h = 0;
        // {1},{2}… = partes variables. «HidHide» = nombre del ocultador de dispositivos (en otras plataformas el motor
        // dice otro nombre, p. ej. HIDER_NAME en Rust): se captura y se sustituye en la traducción.
        const src = esc(tpl)
          .replace(/\\\{(\d)\\\}/g, () => (++i === n ? '(?<p' + i + '>[\\s\\S]+)' : '(?<p' + i + '>[\\s\\S]+?)'))
          .replace(/HidHide/g, () => (h++ ? '\\k<hn>' : '(?<hn>[A-Za-z][\\w .+-]*?)'));
        return { key: k, len: tpl.length, re: new RegExp('^' + src + '$') };
      })
      .sort((a, b) => b.len - a.len); // las plantillas más largas (más específicas) primero
  }
  function group(g, lang) {
    const c = /^(izq|der) \((-?\d+), (-?\d+)\)( fuera de rango → centro teórico)?$/.exec(g); // descripción de calibración
    if (c) return tIn(lang, c[4] ? 'm.calibBad' : 'm.calibOk', { side: tIn(lang, c[1] === 'izq' ? 'm.calibL' : 'm.calibR'), x: c[2], y: c[3] });
    return tmIn(g, lang);
  }
  function exact(s, lang) {
    if (!table) buildTable();
    for (const e of table) {
      const m = e.re.exec(s);
      if (!m) continue;
      const p = {}, G = m.groups || {};
      for (const k of Object.keys(G)) if (k[0] === 'p') p[k.slice(1)] = group(G[k], lang);
      const out = tIn(lang, e.key, p), hn = G.hn;
      return hn && hn !== 'HidHide' ? out.split('HidHide').join(hn) : out;
    }
    return null;
  }
  function tmIn(s, lang) {
    if (typeof s !== 'string' || !s || lang === 'es') return s;
    const r = exact(s, lang);
    if (r !== null) return r;
    // varias frases unidas con un espacio (el motor concatena «aviso» + «resultado»)
    for (let i = 1; i < s.length - 1; i++) {
      if (s[i] !== ' ' || !/[A-ZÁÉÍÓÚ]/.test(s[i + 1])) continue;
      const a = exact(s.slice(0, i), lang);
      if (a === null) continue;
      const b = exact(s.slice(i + 1), lang);
      if (b !== null) return a + ' ' + b;
    }
    return s;
  }
  const cache = new Map();
  const tm = (s) => { if (typeof s !== 'string' || cur === 'es') return s; const k = cur + '|' + s; let v = cache.get(k); if (v === undefined) { v = tmIn(s, cur); if (cache.size > 400) cache.clear(); cache.set(k, v); } return v; };

  // ── DOM estático ──
  function apply(root) {
    root = root || document;
    const each = (attr, fn) => root.querySelectorAll('[' + attr + ']').forEach((e) => fn(e, t(e.getAttribute(attr))));
    each('data-i18n', (e, v) => { e.textContent = v; });
    each('data-i18n-title', (e, v) => { e.title = v; });
    each('data-i18n-aria', (e, v) => { e.setAttribute('aria-label', v); });
    each('data-i18n-ph', (e, v) => { e.placeholder = v; });
    document.documentElement.lang = cur;
  }

  function setLang(p) {
    pref = p === 'auto' || CODES.includes(p) ? p : 'auto';
    try { localStorage.setItem(LS, pref); } catch (e) { /* sin almacenamiento: solo esta sesión */ }
    cur = resolve(pref);
    cache.clear();
    apply();
    listeners.forEach((f) => { try { f(cur, pref); } catch (e) { console.error(e); } });
  }
  function init() {
    let p = 'auto';
    try { p = localStorage.getItem(LS) || 'auto'; } catch (e) { /* idem */ }
    pref = p === 'auto' || CODES.includes(p) ? p : 'auto';
    cur = resolve(pref);
    apply();
  }

  const num = (x, d) => Number(x).toLocaleString(cur === 'zh-Hans' ? 'zh' : cur, { minimumFractionDigits: d, maximumFractionDigits: d });

  // ── autocomprobación (consola: I18N.selfTest()) ──
  const SAMPLES = [ // mensajes reales de Rust, con valores concretos
    'Perfil «Elden Ring»: emulando Xbox 360 desde Switch Pro Controller.',
    'Emulando DualShock 4 desde DualSense.',
    'Centros medidos: izq (2048, 2051) · der (2040, 2310) fuera de rango → centro teórico. Suelta los sticks al recalibrar.',
    'No se pudieron leer los ajustes: acceso denegado (os error 5) Se restauró la configuración de HidHide de una sesión anterior.',
    'DS4Windows, reWASD puede crear entradas duplicadas. Ciérralo mientras usas Cloakpad.',
    'No se pudo comprobar: la prueba tardó demasiado',
    'Mando genérico (054C:09CC)',
    'Giroscopio calibrado: sesgo (-0.10, 0.03, -0.47) °/s, ruido 0.05 °/s.',
  ];
  function selfTest() {
    const errs = [];
    const es = dicts.es;
    const ph = (s) => (String(s).match(/\{\w+\}/g) || []).sort().join('');
    const fill = (tpl) => tpl.replace(/\{(\d)\}/g, 'X$1');
    for (const lang of CODES) {
      const d = dicts[lang];
      if (!d) { errs.push(lang + ': diccionario ausente'); continue; }
      const cats = new Intl.PluralRules(lang === 'zh-Hans' ? 'zh' : lang).resolvedOptions().pluralCategories;
      for (const k of Object.keys(es)) {
        const pl = /\.(zero|one|two|few|many)$/.exec(k);
        if (pl && !cats.includes(pl[1])) continue; // ese idioma no usa esa forma plural (ja, zh: solo 'other')
        if (!(k in d)) { errs.push(lang + ': falta ' + k); continue; }
        if (ph(es[k]) !== ph(d[k])) errs.push(lang + ': marcadores distintos en ' + k + ' (' + ph(es[k]) + ' vs ' + ph(d[k]) + ')');
        if (lang !== 'es' && d[k] === '') errs.push(lang + ': vacío ' + k);
      }
      for (const k of Object.keys(d)) if (!(k in es)) errs.push(lang + ': sobra ' + k);
      if (lang === 'es') continue;
      for (const k of Object.keys(es)) {
        if (!/^[md]\./.test(k) || MSG_SKIP.has(k)) continue;
        const got = tmIn(fill(es[k]), lang), want = fill(d[k]);
        if (got !== want) errs.push(lang + ': patrón ' + k + ' → «' + got + '» (esperado «' + want + '»)');
      }
      for (const s of SAMPLES) {
        const got = tmIn(s, lang);
        if (got === s || /\{\w+\}/.test(got)) errs.push(lang + ': muestra sin traducir «' + s.slice(0, 50) + '…» → «' + got + '»');
      }
    }
    // si dos plantillas pueden solaparse, la más larga debe ganar: comprobamos que cada plantilla exacta se resuelve a sí misma
    if (!table) buildTable();
    for (const e of table) {
      const sample = fill(es[e.key]);
      const hit = table.find((x) => x.re.test(sample));
      if (hit && hit.key !== e.key) errs.push('solape: «' + e.key + '» lo captura antes ' + hit.key);
    }
    return { ok: errs.length === 0, errors: errs, languages: CODES.length, keys: Object.keys(es).length };
  }

  return {
    LANGS, add, t, tm, tmIn, num, apply, init, setLang, selfTest,
    get lang() { return cur; }, get pref() { return pref; },
    onChange: (f) => listeners.push(f),
  };
})();
const t = I18N.t, tm = I18N.tm;
