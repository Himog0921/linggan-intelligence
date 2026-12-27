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
    const note = await popup.evaluate(() => chrome.runtime.sendMessage({
      action: 'localLibrary', store: 'notes', method: 'upsert',
      args: [{ platform: 'xhs', noteId: '65ee6fe6000000000000000a', title: '已保存作品', createdAt: 1700000000000 }],
    }));
    assert.equal(note.success, true);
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
    await button('作品').waitFor();
    const work = panel.locator('.data-table-notes tbody tr').filter({ hasText: '已保存作品' });
    await work.waitFor();
    assert.equal(await work.getByText('未知', { exact: true }).count(), 1, '缺少作品类型时保留未知');
    await work.getByRole('button', { name: '已保存作品', exact: true }).click();
    const detail = panel.getByRole('dialog', { name: '作品详情' });
    await detail.getByRole('button', { name: '正文与媒体' }).click();
    assert.equal(await detail.locator('.ux-body-text').innerText(), '未取得平台正文');
    await detail.getByRole('button', { name: '关闭', exact: true }).click();
    const pageSize = panel.getByRole('combobox', { name: '每页条数' });
    await pageSize.waitFor();
    await panel.getByRole('button', { name: /浏览暂存箱/ }).click();
    await panel.getByText('浏览暂存箱为空').waitFor();
    assert.equal(await pageSize.count(), 0, '空暂存箱不能显示作品库分页');

    await button('开启雷达').click();
    await panel.getByText('浏览雷达：已开启').waitFor();
    const record = await popup.evaluate(() => chrome.runtime.sendMessage({
      action: 'lingganBrowseRadarAction', op: 'record',
      item: { platform: 'xhs', noteId: '65ee6fe6000000000000000b', title: '暂存作品', viewedAt: 1700000000000 },
    }));
    assert.equal(record.recorded, true);
    await panel.getByText('暂存作品', { exact: true }).waitFor();
    assert.equal(await pageSize.count(), 0, '暂存箱有记录时也不能显示作品库分页');
    await panel.getByRole('button', { name: /全部作品/ }).click();
    await pageSize.waitFor();
    console.log('PASS 空或非空暂存箱不显示作品库分页，返回作品库后恢复分页');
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
