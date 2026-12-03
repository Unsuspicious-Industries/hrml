const fs = require('node:fs');
const path = require('node:path');
const http = require('node:http');
const { execFileSync } = require('node:child_process');

function slug(route) { return route === '/' ? 'index' : route.replace(/^\/+|\/+$/g, '').replace(/\//g, '_').replace(/[^a-zA-Z0-9_-]/g, '_'); }
function routesFor(root) {
  const pages = path.join(root, 'templates/pages');
  const walk = dir => fs.readdirSync(dir, { withFileTypes: true }).flatMap(entry => {
    const file = path.join(dir, entry.name);
    return entry.isDirectory() ? walk(file) : entry.name.endsWith('.xrml') ? [file] : [];
  });
  return walk(pages).map(file => {
    const parts = path.relative(pages, file).replace(/\.xrml$/, '').split(path.sep);
    if (parts.some(part => part.startsWith('['))) return null;
    if (parts[parts.length - 1] === 'index') parts.pop();
    return '/' + parts.filter(Boolean).join('/');
  }).filter((route, i, all) => route !== null && all.indexOf(route) === i).sort();
}
function parse(argv) {
  const o = { project: '.', out: 'dist-pics', widths: [1440, 390], strict: false, routes: null };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === '--project') o.project = argv[++i];
    else if (a === '--out') o.out = argv[++i];
    else if (a === '--widths') o.widths = argv[++i].split(',').map(Number);
    else if (a === '--routes') o.routes = argv[++i].split(',');
    else if (a === '--strict') o.strict = true;
    else throw Error(`Unknown option: ${a}`);
  }
  return o;
}
if (require.main === module) main().catch(e => { console.error(e.stack || e); process.exitCode = 1; });
async function main() {
  const o = parse(process.argv.slice(2)), root = path.resolve(o.project), out = path.resolve(o.out);
  const routes = o.routes || routesFor(root);
  if (!routes.length) throw Error('No static page routes found');
  execFileSync(process.env.XRML_BIN || 'xrml', ['build', root], { stdio: 'inherit' });
  fs.mkdirSync(out, { recursive: true });
  const server = http.createServer((req, res) => {
    const route = decodeURIComponent(new URL(req.url, 'http://localhost').pathname);
    const file = path.join(root, 'dist', route === '/' ? 'index.html' : route.replace(/^\//, ''), route !== '/' ? 'index.html' : '');
    const candidate = route === '/' ? path.join(root, 'dist/index.html') : path.join(root, 'dist', route.replace(/^\//, ''));
    const htmlFile = `${candidate}.html`;
    const target = fs.existsSync(candidate) && fs.statSync(candidate).isDirectory() ? path.join(candidate, 'index.html') : fs.existsSync(htmlFile) ? htmlFile : candidate;
    if (!target.startsWith(path.join(root, 'dist')) || !fs.existsSync(target)) { res.writeHead(404).end('Not found'); return; }
    const ext = path.extname(target); res.setHeader('content-type', ext === '.css' ? 'text/css' : ext === '.js' ? 'text/javascript' : 'text/html'); fs.createReadStream(target).pipe(res);
  });
  await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
  const base = `http://127.0.0.1:${server.address().port}`;
  let browser;
  try {
    const { chromium } = require(process.env.PLAYWRIGHT_CORE);
    browser = await chromium.launch({ channel: 'chromium', headless: true, args: ['--no-sandbox'] });
    const records = [];
    for (const width of o.widths) for (const route of routes) {
      const page = await browser.newPage({ viewport: { width, height: 900 } });
      const response = await page.goto(new URL(route, base).href, { waitUntil: 'networkidle' });
      await page.evaluate(() => document.fonts.ready);
      const metrics = await page.evaluate(() => ({ height: document.documentElement.scrollHeight, overflow: document.documentElement.scrollWidth - innerWidth }));
      const file = `${slug(route)}_${width}.png`;
      await page.screenshot({ path: path.join(out, file), fullPage: true });
      records.push({ route, width, status: response.status(), ...metrics, file });
      await page.close();
    }
    const manifest = { xrml: process.env.XRML_VERSION || 'unknown', chromium: browser.version(), host: `${process.platform}/${process.arch}`, records };
    fs.writeFileSync(path.join(out, 'manifest.json'), JSON.stringify(manifest, null, 2) + '\n');
    fs.writeFileSync(path.join(out, 'index.html'), `<!doctype html><meta charset="utf-8"><title>XRML pictures</title><style>body{font:14px sans-serif;margin:2rem}.grid{display:grid;grid-template-columns:repeat(auto-fill,minmax(280px,1fr));gap:1rem}figure{margin:0;border:1px solid #aaa;padding:.5rem}img{width:100%;height:auto}figcaption{padding:.5rem}.bad{color:#b00}</style><div class="grid">${records.map(r => `<figure class="${r.status !== 200 || r.overflow > 0 ? 'bad' : ''}"><a href="${r.file}"><img loading="lazy" src="${r.file}"></a><figcaption>${r.route} · ${r.width}px · ${r.height}px high · overflow ${r.overflow}px · HTTP ${r.status}</figcaption></figure>`).join('')}</div>\n`);
    console.log(JSON.stringify({ out, captures: records.length, chromium: manifest.chromium }));
    if (o.strict && records.some(r => r.status !== 200 || r.overflow > 0)) process.exitCode = 1;
  } finally { if (browser) await browser.close(); server.close(); }
}
module.exports = { routesFor, slug };
