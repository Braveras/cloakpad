// Checks that every relative link in the Markdown files (AGENTS.md included) and in llms.txt points to an existing file (anchors are not checked).
// Usage: node tools/check-links.js        (run by CI)
'use strict';
const fs = require('fs'), path = require('path');
const root = path.join(__dirname, '..');
const skip = new Set(['node_modules', 'target', '.git', '.claude']);
function walk(d, out = []) {
  for (const e of fs.readdirSync(d, { withFileTypes: true })) {
    if (skip.has(e.name)) continue;
    const p = path.join(d, e.name);
    if (e.isDirectory()) walk(p, out); else if (e.name.endsWith('.md') || (d === root && e.name === 'llms.txt')) out.push(p);
  }
  return out;
}
let bad = 0;
for (const f of walk(root)) {
  const text = fs.readFileSync(f, 'utf8');
  const re = /\]\(([^)\s]+)(?:\s+"[^"]*")?\)|(?:src|href)="([^"]+)"/g;
  let m;
  while ((m = re.exec(text))) {
    const link = (m[1] || m[2] || '').split('#')[0];
    if (!link || link.includes('<') || /^(https?:|mailto:|#|data:)/.test(link)) continue;
    const target = path.resolve(path.dirname(f), decodeURIComponent(link));
    if (!fs.existsSync(target)) { console.error(`${path.relative(root, f)}: broken link -> ${m[1] || m[2]}`); bad++; }
  }
}
console.log(bad ? `${bad} broken link(s)` : 'all relative links ok');
process.exit(bad ? 1 : 0);
