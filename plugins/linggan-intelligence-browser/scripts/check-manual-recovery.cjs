// Offline integration check. Only the isolated test profile has seeded records.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { chromium } = require('../../../apps/web/node_modules/playwright');
const JSZip = require('jszip');
const dir = path.resolve(process.argv[2] || 'dist-public');
const button = (page, name) => page.getByRole('button', { name, exact: true });
const a = '7123456789012345678';
const b = '7123456789012345679';

async function download(page, action) {
  const [file] = await Promise.all([page.waitForEvent('download'), action()]);
  return fs.readFileSync(await file.path());
}

async function check() {
  const ctx = await chromium.launchPersistentContext('', {
    channel: 'chromium', headless: true, args: [
      '--disable-extensions-except=' + dir, '--load-extension=' + dir,
      '--host-resolver-rules=MAP * ~NOTFOUND', '--proxy-server=http://127.0.0.1:1',
      '--proxy-bypass-list=<-loopback>',
    ],
  });
  try {
    ctx.setDefaultTimeout(20000);
    const worker = ctx.serviceWorkers()[0] || await ctx.waitForEvent('serviceworker');
    const calls = [];
    const card = (id, type) => '<div id="waterfall_item_' + id + '">' + type +
      '<br>0<br>样本' + id + '<br>@作者<br>· 今天</div>';
    const html = '<meta charset="utf-8"><title>抖音搜索</title><div>综合</div><div id="waterFallScrollContainer">'
      + card(a, '图文') + card(b, '03:40') + card('7123456789012345619', '相关搜索') + '</div>';
    const image = fs.readFileSync(path.join(dir, 'icon-128.png'));
    let block = true, fail = true, release, reached;
    const secondRequest = new Promise(resolve => { reached = resolve; });
    const blocked = new Promise(resolve => { release = resolve; });
    await ctx.route(/^https?:/, async route => {
      const url = new URL(route.request().url());
      if (route.request().isNavigationRequest()) return route.fulfill({ contentType: 'text/html', body: html });
      if (url.host === 'p.douyinpic.com') {
        if (url.pathname === '/b' && fail) return route.fulfill({ status: 403 });
        return route.fulfill({ contentType: 'image/png', body: image });
      }
      if (url.pathname.includes('/comment/list/')) {
        const id = url.searchParams.get('aweme_id');
        calls.push(id);
        if (id === b && block) {
          reached();
          await blocked;
          return route.abort().catch(() => {});
        }
        return route.fulfill({ json: { comments: [{ cid: id + '1', reply_comment_total: 0, text: '评论' }], has_more: 0, cursor: 0 } });
      }
      return route.fulfill({ status: 404 });
    });
    const tab = ctx.pages()[0];
    await tab.goto('https://www.douyin.com/jingxuan/search/abc?type=general');
    await button(tab, '批量作品').click();
    await tab.getByText('核对名单或按链接筛选').click();
    await button(tab, '开始采集').click();
    await tab.locator('textarea').fill(['https://www.douyin.com/video/' + b, 'https://www.douyin.com/video/' + b].join('\n'));
    await button(tab, '采集所选').click();
    await tab.getByText(/已保存 1 条作品摘要/).first().waitFor();
    await button(tab, '批量评论').click();
    await tab.locator('[role=dialog] input[inputmode="numeric"]').last().fill('1');
    await Promise.all([
      tab.waitForRequest(request => request.url().includes('/comment/list/') && request.url().includes(b)),
      button(tab, '开始采集').click(),
    ]);
    await secondRequest;
    assert.deepEqual(calls, [a,b]);
    block = false;
    await tab.reload({ waitUntil: 'domcontentloaded' });
    release();
    await button(tab, '批量评论').click();
    await tab.locator('[role=dialog] select').selectOption('resume');
    await button(tab, '继续').click();
    await tab.locator('[data-task-state=done] > div').first().waitFor();
    assert.deepEqual(calls, [a,b,b]);
    console.log('PASS 重复链接只入选一次，刷新后只重读第二篇');
    const popup = await ctx.newPage();
    await tab.bringToFront();
    await popup.goto('chrome-extension://' + new URL(worker.url()).host + '/popup.html');
    await popup.locator('#btnDashboard').waitFor();
    const seed = await popup.evaluate(() => chrome.runtime.sendMessage({
      action: 'localLibrary', store: 'notes', method: 'bulkUpsert', args: [[{
        platform: 'xhs', noteId: 'fault1', title: '测试失败文件', createdAt: Date.now(),
        images: ['https://p.douyinpic.com/a', 'https://p.douyinpic.com/b'],
      }]],
    }));
    assert.ok(seed.success);
    const [panel] = await Promise.all([ctx.waitForEvent('page'), popup.locator('#btnDashboard').click()]);
    await panel.locator('.search-input').fill('测试失败文件');
    const checkRow = () => panel.locator('tbody input').first().check();
    await checkRow();
    const select = panel.getByLabel('选中作品媒体');
    async function pack(mode, name, suffix) {
      await select.selectOption(mode);
      const bytes = await download(panel, () => button(panel, name).click());
      const zip = await JSZip.loadAsync(bytes, { checkCRC32: true });
      const files = Object.values(zip.files).filter(file => !file.dir);
      assert.equal(files.length, 1);
      assert.ok(files[0].name.endsWith('/' + suffix));
      assert.deepEqual(await files[0].async('nodebuffer'), image);
      await select.waitFor({ state: 'hidden' });
      await checkRow();
      const manifest = await download(panel, () => select.selectOption('manifest'));
      return JSON.parse(manifest);
    }
    const before = await pack('download', '开始下载', '图_01.png');
    assert.deepEqual(before.map(row => row.downloadStatus), ['已提交', '失败']);
    fail = false;
    const after = await pack('retry', '重试失败项', '图_02.png');
    assert.deepEqual(after.map(row => row.downloadStatus), ['已提交', '已提交']);
    assert.equal(before[0].lastResolvedAt, after[0].lastResolvedAt);
    console.log('PASS 首包与重试包仅含各自的文件，原序号、内容与清单一致');
  } finally {
    await ctx.close();
  }
}
check().catch(error => { console.error(error); process.exitCode = 1; });
