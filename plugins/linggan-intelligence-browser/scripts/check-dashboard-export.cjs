// Offline extension test: only a disposable profile receives these synthetic records.
const assert = require('node:assert/strict');
const { readFileSync } = require('node:fs');
const path = require('node:path');
const { chromium } = require('../../../apps/web/node_modules/playwright');

async function check(build) {
  const dir = path.resolve(build);
  const context = await chromium.launchPersistentContext('', {
    channel: 'chromium', headless: true, args: [
      '--disable-extensions-except=' + dir, '--load-extension=' + dir,
      '--host-resolver-rules=MAP * ~NOTFOUND', '--proxy-server=http://127.0.0.1:1',
      '--proxy-bypass-list=<-loopback>',
    ],
  });
  try {
    await context.route(/^https?:/, route => route.abort());
    const worker = context.serviceWorkers()[0] || await context.waitForEvent('serviceworker');
    const popup = context.pages()[0];
    await popup.goto('chrome-extension://' + new URL(worker.url()).host + '/popup.html');
    const total = Number(process.env.DASHBOARD_PROOF_ROWS || 1413);
    const result = await popup.evaluate(count => chrome.runtime.sendMessage({
      action: 'localLibrary', store: 'comments', method: 'bulkUpsert',
      args: [Array.from({ length: count }, (_, n) => ({
        platform: 'douyin', noteId: 'dy_1', commentId: String(100000 + n),
        text: '样本' + n, createdAt: 1700000000000 + n, likes: 0,
      }))],
    }), total);
    assert.equal(result.success, true);
    const [panel] = await Promise.all([context.waitForEvent('page'), popup.locator('#btnDashboard').click()]);
    const button = name => panel.getByRole('button', { name, exact: true });
    // Observe the first partial render in the same frame, even on fast machines.
    const firstChunk = panel.evaluate(() => new Promise(resolve => {
      const observer = new MutationObserver(() => {
        if (!document.querySelector('.loading-more-bar')) return;
        const exports = [...document.querySelectorAll('.toolbar-actions button')]
          .filter(el => /^导出 (CSV|JSON)$/.test(el.textContent.trim()));
        observer.disconnect();
        resolve(exports.map(el => el.disabled));
      });
      observer.observe(document.body, { childList: true, subtree: true });
    }));
    const start = Date.now();
    await button('评论').click();
    await panel.locator('.data-table-comments tbody tr').first().waitFor();
    const states = await Promise.race([firstChunk, panel.locator('.loading-more-bar')
      .waitFor({ state: 'hidden' }).then(() => [])]);
    assert.deepEqual(states, [true, true], '分批加载时不能提前导出不完整的 CSV 或 JSON');
    await button('导出 JSON').evaluate(el => el.disabled ? new Promise(resolve=>{
      const observer = new MutationObserver(()=>{if(!el.disabled){observer.disconnect();resolve();}});
      observer.observe(el,{attributes:true,attributeFilter:['disabled']});
    }) : undefined);
    const loaded = Date.now();
    for (const format of ['JSON', 'CSV']) {
      const before = Date.now();
      const [file] = await Promise.all([panel.waitForEvent('download'), button('导出 ' + format).click()]);
      const body = readFileSync(await file.path(), 'utf8');
      const count = format === 'JSON' ? JSON.parse(body).length : body.trim().split(/\r?\n/).length - 1;
      assert.equal(count, total);
      console.log(format, '导出耗时毫秒',Date.now()-before,'导出后页面 JS 堆字节',
        await panel.evaluate(()=>performance.memory?.usedJSHeapSize ?? null));
    }
    console.log(path.basename(build), '加载毫秒', loaded-start, 'PASS', total, '分批读取后 JSON 与 CSV 均完整');
  } finally {
    await context.close();
  }
}
check(process.argv[2] || 'dist-public').catch(error => { console.error(error); process.exitCode = 1; });
