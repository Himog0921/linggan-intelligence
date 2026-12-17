const assert = require('node:assert/strict');
const { createHash, X509Certificate } = require('node:crypto');
const { execFileSync } = require('node:child_process');
const fs = require('node:fs/promises');
const http = require('node:http');
const https = require('node:https');
const path = require('node:path');
const { setTimeout: delay } = require('node:timers/promises');
const { chromium } = require('../apps/web/node_modules/playwright');

const hostname = 'intelligence.lingganboom.fun';
const proofDir = process.argv[2];
const bundle = path.resolve(__dirname, '../plugins/linggan-intelligence-browser/dist-public');

function atomicJson(filename, object) {
  const destination = path.join(proofDir, filename);
  return fs.writeFile(destination + '.tmp', JSON.stringify(object), { mode: 0o600 })
    .then(() => fs.rename(destination + '.tmp', destination));
}

async function until(check, label, timeout = 90000) {
  const deadline = Date.now() + timeout;
  do {
    const result = await check();
    if (result) return result;
    await delay(250);
  } while (Date.now() < deadline);
  throw new Error(label);
}

const platformPage = `<!doctype html>
<html><head><meta charset="utf-8"><title>小红书搜索 · 本地浏览器测试页</title></head>
<body><input placeholder="搜索小红书" value="浏览器回传验证1">
<div class="filter-panel">
  <div><span>排序依据</span><button class="active" aria-pressed="true">综合</button><button>最新</button></div>
  <div><span>笔记类型</span><button class="active">不限</button><button>图文</button></div>
  <div><span>发布时间</span><button class="active">不限</button><button>一天内</button></div>
</div>
<script>window.__INITIAL_STATE__ = { search: { filterParams: [{ type: 'sort_type', tags: ['综合'] }] } };</script>
<div class="feeds-container"><section class="note-item">
<a class="cover" href="/explore/6a9123456789012345678901?xsec_token=SYNTHETIC_TEST&xsec_source=pc_search">
<img alt="浏览器回传测试"></a>
<a class="title"><span>浏览器回传测试</span></a>
<div class="author-wrapper"><a class="author"><span>试点作者</span></a></div>
<span class="like-wrapper"><span class="count">8</span></span>
</section></div></body></html>`;

async function main() {
  const fixture = JSON.parse(await fs.readFile(path.join(proofDir, 'chromium-fixture.json'), 'utf8'));
  const keyFile = path.join(proofDir, 'tls-key.pem');
  const certFile = path.join(proofDir, 'tls-cert.pem');
  execFileSync('openssl', ['req', '-new', '-x509', '-newkey', 'rsa:2048', '-nodes',
    '-subj', '/CN=' + hostname, '-days', '1', '-keyout', keyFile, '-out', certFile], { stdio: 'ignore' });
  const cert = await fs.readFile(certFile);
  const pin = createHash('sha256').update(new X509Certificate(cert).publicKey.export({
    format: 'der', type: 'spki',
  })).digest('base64');
  const paired = new Map();
  const trace = [];
  let dropAcknowledgement = true;
  let submissionOffline = false;
  const server = https.createServer({ key: await fs.readFile(keyFile), cert }, (request, response) => {
    if (request.headers.host === 'www.xiaohongshu.com') {
      if (request.url.startsWith('/search_result?')) {
        trace.push({ syntheticSearch: true });
        response.writeHead(200, { 'Content-Type': 'text/html; charset=utf-8' });
        response.end(platformPage);
      } else {
        response.writeHead(404);
        response.end();
      }
      return;
    }
    if (submissionOffline && request.url === '/api/browser/v1/submissions') {
      trace.push({ route: request.url, status: 503, phase: 'offline' });
      response.writeHead(503, { 'Content-Type': 'application/json' });
      response.end(JSON.stringify({ code: 'proof_network_unavailable' }));
      return;
    }
    const upstream = http.request('http://' + fixture.upstream + request.url, {
      method: request.method,
      headers: { ...request.headers, host: hostname, 'x-forwarded-proto': 'https' },
    }, (incoming) => {
      const chunks = [];
      incoming.on('data', (chunk) => chunks.push(chunk));
      incoming.on('end', () => {
        const body = Buffer.concat(chunks);
        let decoded;
        try { decoded = JSON.parse(body); } catch {}
        trace.push({
          route: request.url, status: incoming.statusCode,
          claimed: decoded?.dispatch?.mayExecute,
          delivery: decoded?.delivery,
          decision: decoded?.dispatch?.decision,
          code: decoded?.code,
        });
        if (request.url === '/api/browser/v1/pair' && incoming.statusCode === 200) {
          paired.set(decoded.stationRef, {
            key: request.headers['x-linggan-install-key'],
            credential: request.headers.authorization.slice('Bearer '.length),
          });
          if (paired.size === 2) void atomicJson('chromium-pairs.json', [...paired.entries()]
            .sort(([first], [second]) => fixture.stationRefs.indexOf(first) - fixture.stationRefs.indexOf(second))
            .map(([, device]) => device));
        }
        if (request.url === '/api/browser/v1/submissions' && decoded?.delivery === 'acknowledged' && dropAcknowledgement) {
          dropAcknowledgement = false;
          submissionOffline = true;
          trace.push({ phase: 'lost_first_ack' });
          response.destroy();
        } else {
          response.writeHead(incoming.statusCode, incoming.headers);
          response.end(body);
        }
      });
    });
    upstream.on('error', () => { response.writeHead(502); response.end(); });
    request.pipe(upstream);
  });
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
  const profile = (index) => path.join(proofDir, 'chrome-' + index);
  const contexts = [];
  async function launch(index) {
    const context = await chromium.launchPersistentContext(profile(index), {
      channel: 'chromium', headless: true,
      executablePath: process.env.PUBLIC_BROWSER_CHROMIUM || undefined,
      args: [
        '--disable-extensions-except=' + bundle, '--load-extension=' + bundle, '--no-proxy-server',
        '--host-resolver-rules=MAP ' + hostname + ' 127.0.0.1:' + server.address().port
          + ', MAP *.xiaohongshu.com 127.0.0.1:' + server.address().port,
        '--ignore-certificate-errors-spki-list=' + pin,
      ],
    });
    contexts.push(context);
    context.on('page', (opened) => {
      opened.on('console', (message) => {
        if (message.type() === 'error') trace.push({ browserError: message.text().slice(0, 200) });
      });
      opened.on('pageerror', (error) => trace.push({ browserError: error.message.slice(0, 200) }));
    });
    const worker = context.serviceWorkers()[0] || await context.waitForEvent('serviceworker', { timeout: 15000 });
    const page = await context.newPage();
    await page.goto(new URL('popup.html', worker.url()).href);
    await page.locator('#tab-config').click();
    return { context, page };
  }
  try {
    const profiles = [];
    for (let index = 0; index < 2; index++) {
      const entry = await launch(index);
      profiles.push(entry);
      await entry.page.getByLabel('连接码').fill(fixture.codes[index]);
      await entry.page.getByRole('button', { name: '连接', exact: true }).click();
      await entry.page.getByRole('button', { name: '立即检查', exact: true }).waitFor({ timeout: 20000 });
    }
    await until(() => fs.access(path.join(proofDir, 'chromium-work-ready')).then(() => true, () => false), 'server did not queue work', 20000);
    const check = ({ page }) => page.getByRole('button', { name: '立即检查', exact: true }).click();
    const execution = await Promise.all(profiles.map(({ page }) => page.evaluate(() =>
      chrome.runtime.sendMessage({ action: 'lingganRunDispatchedTask' }))));
    await atomicJson('chromium-execution.json', execution);
    if (execution.some((entry) => entry?.state && !['nothing_waiting', 'executed', 'delivery_recovery'].includes(entry.state))) {
      throw new Error(execution.map((entry) => [entry?.state, entry?.message].join(' ')).join(' / '));
    }
    await until(() => trace.some((row) => row.claimed === true), 'no Chrome profile acquired the queued task');
    await until(() => trace.some((row) => row.delivery === 'acknowledged'), 'no persisted Chrome submission');
    trace.push({ phase: 'restarting_browsers' });
    for (const entry of profiles) await entry.context.close();
    const restarted = await Promise.all([launch(0), launch(1)]);
    for (const entry of restarted) {
      await entry.page.getByRole('button', { name: '立即检查', exact: true }).waitFor({ timeout: 20000 });
    }
    trace.push({ phase: 'restored_after_restart' });
    submissionOffline = false;
    await Promise.all(restarted.map(check));
    await until(() => trace.some((row) => row.delivery === 'replay'), 'no replay after browser restart', 75000);
    // The public endpoint opts in on the first poll. Both existing profiles
    // should be able to deliver a bounded diagnostic after a worker restart.
    for (const entry of restarted) {
      await entry.page.evaluate(async () => {
        await chrome.storage.local.set({ 'linggan.localTrusted.selectorHealth.v1': { xhs: {
          snapshot: { platform:'xhs',pageType:'search_results',capability:'discovery_search',
            checkedAt:'2026-09-21T10:00:00.000Z',verifiedAt:'2026-06-01T00:00:00+08:00',
            checkedCategories:['feed_container'],missingCategories:['feed_container'],staleCategories:[] },
          failureCounts:{feed_container:2},
        } } });
        await chrome.runtime.sendMessage({action:'lingganRunDispatchedTask'});
      });
    }
    assert.equal(trace.filter((row) => row.delivery === 'acknowledged').length, 1);
    assert.ok(trace.findIndex((row) => row.delivery === 'replay') > trace.findIndex((row) => row.phase === 'restored_after_restart'));
    assert.equal(trace.filter((row) => row.route === '/health').length, 0);
    assert.equal(trace.filter((row) => row.syntheticSearch).length, 1);
    console.log('Chrome proof: two profiles paired, one result accepted, original receipt replayed after browser restart');
  } finally {
    await atomicJson('chromium-http-trace.json', trace);
    await Promise.allSettled(contexts.map((context) => context.close()));
    server.closeAllConnections();
    await new Promise((resolve) => server.close(resolve));
  }
}

main().catch((error) => { console.error(error); process.exitCode = 1; });
