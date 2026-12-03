const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { routesFor, slug } = require('./pics.cjs');
assert.equal(slug('/'), 'index');
assert.equal(slug('/about/team/'), 'about_team');
const root = fs.mkdtempSync(path.join(os.tmpdir(), 'xrml-pics-'));
try {
  for (const file of ['index.xrml', 'about.xrml', 'docs/index.xrml', '[id].xrml']) {
    const target = path.join(root, 'templates/pages', file);
    fs.mkdirSync(path.dirname(target), { recursive: true }); fs.writeFileSync(target, '');
  }
  assert.deepEqual(routesFor(root), ['/', '/about', '/docs']);
  console.log('pics logic: 3 assertions passed');
} finally { fs.rmSync(root, { recursive: true, force: true }); }
