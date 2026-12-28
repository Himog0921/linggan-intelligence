// Run against an installed build with synthetic pages. All network requests are intercepted.
const assert = require('node:assert/strict');
const { readFile } = require('node:fs/promises');
const path = require('node:path');
const { chromium } = require('../../../apps/web/node_modules/playwright');

const dir = path.resolve(process.argv[2] || 'dist');
const xhsUrl = 'https://www.xiaohongshu.com/search_result?keyword=fixture';
const xhsProfileUrl = 'https://www.xiaohongshu.com/user/profile/' + 'd'.repeat(24);
const xhsCommentUrl = 'https://www.xiaohongshu.com/explore/' + 'e'.repeat(24);
const xhsPagedCommentUrl = 'https://www.xiaohongshu.com/explore/' + 'f'.repeat(24);
const douyinUrl = 'https://www.douyin.com/search/fixture?type=general';
const xhsIds = ['a', 'b', 'c'].map((value) => value.repeat(24));
const douyinIds = ['1', '2', '3'].map((value) => '71234567890123456' + value);

// XHS search cards put the icon's span before the dedicated like count.
const xhsCards = xhsIds.map((id, i) => `
  <section class="note-item" style="height: 110px">
    <a class="cover" href="/explore/${id}" onclick="event.preventDefault(); document.body.dataset.openedWork = '${id}'">查看</a>
    <div class="title">作品 ${i + 1}</div>
    <span class="like-wrapper like-active"><span class="like-lottie"></span><span class="count">${['12', '赞', '2789'][i]}</span></span>
  </section>`).join('');
const douyinCards = douyinIds.map((id, i) => `
  <div id="waterfall_item_${id}" style="height: 110px">图文<br>0<br>作品 ${i + 1}<br>@测试作者</div>`).join('');
const xhsComments = Array.from({ length: 12 }, (_, index) => `
  <div class="comment-item" data-comment-id="fixture-${index + 1}">
    <div class="comment-inner-container"><span class="note-text">合成评论 ${index + 1}</span></div>
  </div>`).join('');

const xhsPagedComment = (id, reply = false) => `
  <div class="comment-item${reply ? ' comment-item-sub' : ''}" data-comment-id="${id}" style="min-height: 32px">
    <div class="comment-inner-container"><span class="note-text">合成评论 ${id}</span></div>
  </div>`;
const xhsPagedThread = (index) => `<div class="parent-comment">
  ${xhsPagedComment(`root-${index}`)}
  ${index < 9 ? [1, 2].map(reply => xhsPagedComment(`reply-${index}-${reply}`, true)).join('') : ''}
</div>`;
const xhsPagedComments = `<div class="note-container" style="overflow-y: auto">
  <div class="comments-container" style="height: 320px; overflow-y: auto">
    共 166 条评论${Array.from({length: 10}, (_, i) => xhsPagedThread(i)).join('')}
  </div>
  <script>
    const panel = document.querySelector('.comments-container');
    panel.addEventListener('scroll', function nextPage() {
      if (panel.scrollTop + panel.clientHeight < panel.scrollHeight - 2) return;
      panel.removeEventListener('scroll', nextPage);
      panel.insertAdjacentHTML('beforeend', ${JSON.stringify(xhsPagedThread(10) + xhsPagedThread(11))});
    });
  </script>
</div>`;

async function check() {
  const ctx = await chromium.launchPersistentContext('', {
    channel: 'chromium', headless: true, args: [
      '--disable-extensions-except=' + dir, '--load-extension=' + dir,
      '--host-resolver-rules=MAP * ~NOTFOUND', '--proxy-server=http://127.0.0.1:1', '--proxy-bypass-list=<-loopback>',
    ],
  });
  try {
    ctx.setDefaultTimeout(12000);
    const pages = new Map([
      [xhsUrl, `<div class="feeds-container">${xhsCards}</div>`],
      [xhsProfileUrl, `<div id="userPostedFeeds">${xhsCards}</div>`],
      [xhsCommentUrl, `<div class="note-container"><div class="comments-container">共 12 条评论${xhsComments}
        <div class="comment-item" data-comment-id="hidden" hidden><span class="note-text">隐藏样本</span></div>
        <div class="end-container">- THE END -</div>
      </div></div>`],
      [xhsPagedCommentUrl, xhsPagedComments],
      [douyinUrl, `<span>综合</span><div id="waterFallScrollContainer">${douyinCards}</div>`],
    ]);
    await ctx.route(/^https?:/, (route) => {
      const body = pages.get(route.request().url());
      return body && route.request().isNavigationRequest()
        ? route.fulfill({ contentType: 'text/html', body: '<meta charset="utf-8">' + body })
        : route.abort();
    });
    const worker = ctx.serviceWorkers()[0] || await ctx.waitForEvent('serviceworker');
    const extension = 'chrome-extension://' + new URL(worker.url()).host;
    const sidePanelPopup = await ctx.newPage();
    await sidePanelPopup.addInitScript(() => {
      const realQuery = chrome.tabs.query.bind(chrome.tabs);
      chrome.tabs.query = async (query) => (await realQuery(query)).map(tab => ({ ...tab, windowId: 123 }));
      chrome.sidePanel.open = (options) => {
        // The browser API boundary must be called by the popup's trusted click.
        document.body.dataset.sidePanelOpen = JSON.stringify({
          options,
          active: navigator.userActivation.isActive,
        });
        return Promise.resolve();
      };
      window.close = () => {};
    });
    await sidePanelPopup.goto(extension + '/popup.html');
    const openSidePanel = sidePanelPopup.getByRole('button', { name: '打开常驻侧边栏工作台' });
    await openSidePanel.click();
    await sidePanelPopup.waitForFunction(() => document.body.dataset.sidePanelOpen);
    assert.deepEqual(await sidePanelPopup.locator('body').evaluate(el => JSON.parse(el.dataset.sidePanelOpen)),
      { options: { windowId: 123 }, active: true });
    await sidePanelPopup.close();
    console.log('PASS 弹窗点击直接使用当前窗口打开侧边栏');

    let site = ctx.pages()[0];
    await site.goto(xhsUrl);
    const sidePanel = await ctx.newPage();
    await sidePanel.goto(extension + '/sidepanel.html');
    await site.bringToFront();
    const sideButton = (name) => sidePanel.getByRole('button', { name, exact: true });
    const clickSide = (name) => sideButton(name).evaluate((button) => button.click());
    await clickSide('刷新');
    await sidePanel.getByRole('heading', { name: '小红书搜索/列表页' }).waitFor();
    await sideButton('批量作品').waitFor();
    await sideButton('批量评论').waitFor();

    const pick = site.getByRole('button', { name: '卡片挑选', exact: true });
    const button = await pick.elementHandle();
    await button.focus();
    // A normal platform rerender must not replace the focused control when its state is unchanged.
    await site.evaluate(() => document.body.appendChild(document.createElement('p')));
    await site.waitForTimeout(1500);
    assert.equal(await button.evaluate((el) => document.activeElement === el && el.isConnected), true);

    await pick.click();
    await site.getByRole('textbox', { name: '按点赞门槛勾选' }).fill('500');
    await site.getByRole('button', { name: '按赞选', exact: true }).click();
    await site.getByText('已挑 1 篇', { exact: true }).waitFor();
    await site.getByRole('button', { name: '采评论', exact: true }).click();
    await site.waitForFunction((id) => document.body.dataset.openedWork === id, xhsIds[2]);
    // The site only records the attempted navigation. Pause/stop before leaving the fixture.
    await clickSide('暂停');
    await sideButton('继续').waitFor();
    await clickSide('继续');
    await clickSide('停止');
    await sideButton('停止').waitFor({ state: 'hidden' });
    console.log('PASS 小红书只采第三张勾选卡片');

    // A fresh tab separates the prior stop receipt from the next task's progress.
    await site.close();
    site = await ctx.newPage();
    let profileRuntimeStarts = 0;
    site.on('console', (message) => {
      if (message.text().includes('XHS collector runtime active.')) profileRuntimeStarts += 1;
    });
    await site.goto(xhsProfileUrl);
    await site.bringToFront();
    await clickSide('刷新');
    await sidePanel.getByRole('heading', { name: '小红书博主页' }).waitFor();
    await sideButton('采集博主').waitFor();
    await sideButton('批量作品').waitFor();

    // Start in the side panel itself, then issue task controls before the start receipt finishes.
    await clickSide('批量作品');
    await site.getByRole('textbox', { name: /作品数/ }).fill('1');
    await site.getByRole('button', { name: '开始采集', exact: true }).click();
    await site.waitForFunction((id) => document.body.dataset.openedWork === id, xhsIds[0]);
    assert.ok(await sideButton('批量作品').isDisabled());
    await clickSide('暂停');
    await site.locator('.lgboom-taskbar[data-task-state=paused]').waitFor({ state: 'attached' });
    await clickSide('继续');
    await site.locator('.lgboom-taskbar[data-task-state=running]').waitFor({ state: 'attached' });
    await clickSide('停止');
    await sideButton('停止').waitFor({ state: 'hidden' });
    assert.equal(profileRuntimeStarts, 1, 'switching tabs must not reinject a second collector');
    console.log('PASS 小红书侧栏发起的批次支持暂停、继续和停止');

    await site.goto(xhsCommentUrl);
    await site.bringToFront();
    await clickSide('刷新');
    await sideButton('采集评论').waitFor();
    const commentResult = await sidePanel.evaluate(async (url) => {
      const [tab] = await chrome.tabs.query({ url });
      return chrome.tabs.sendMessage(tab.id, {
        action: 'lingganCollectCurrentComments', maxTotal: 30, triggerSource: 'popup_manual',
      });
    }, xhsCommentUrl);
    assert.equal(commentResult.success, true, JSON.stringify(commentResult));
    assert.equal(commentResult.collectionState, 'complete');
    const libraryPopup = await ctx.newPage();
    await libraryPopup.goto(extension + '/popup.html');
    const [exportedLibrary] = await Promise.all([
      libraryPopup.waitForEvent('download'), libraryPopup.locator('#btnExport').click(),
    ]);
    const library = JSON.parse(await readFile(await exportedLibrary.path(), 'utf8'));
    assert.deepEqual(library.comments.map(({ text }) => text).sort(),
      Array.from({ length: 12 }, (_, index) => `合成评论 ${index + 1}`).sort());
    await libraryPopup.close();
    console.log('PASS 小红书实际页面采集识别无楼层包装的 12 条评论');

    await site.goto(xhsPagedCommentUrl);
    const pagedCommentResult = await sidePanel.evaluate(async (url) => {
      const [tab] = await chrome.tabs.query({ url });
      return chrome.tabs.sendMessage(tab.id, {
        action: 'lingganCollectCurrentComments', maxTotal: 30, maxSubComments: 2, triggerSource: 'popup_manual',
      });
    }, xhsPagedCommentUrl);
    assert.equal(pagedCommentResult.success, true, JSON.stringify(pagedCommentResult));
    assert.equal(pagedCommentResult.collectionState, 'complete');
    await site.locator('[data-comment-id="root-11"]').waitFor({ state: 'attached' });
    const pagedLibraryPopup = await ctx.newPage();
    await pagedLibraryPopup.goto(extension + '/popup.html');
    const [exportedPagedLibrary] = await Promise.all([
      pagedLibraryPopup.waitForEvent('download'), pagedLibraryPopup.locator('#btnExport').click(),
    ]);
    const pagedLibrary = JSON.parse(await readFile(await exportedPagedLibrary.path(), 'utf8'));
    const sample = pagedLibrary.comments.filter(({ noteId }) => noteId === 'f'.repeat(24));
    assert.equal(sample.filter(({ level }) => level === 1).length, 12);
    assert.equal(sample.filter(({ level }) => level === 2).length, 18);
    await pagedLibraryPopup.close();
    console.log('PASS 小红书评论区独立滚动，主评与回复合计完成 30 条采样');

    await site.close();
    site = await ctx.newPage();
    await site.goto(douyinUrl);
    await site.bringToFront();
    await clickSide('刷新');
    await sidePanel.getByRole('heading', { name: '抖音搜索结果页' }).waitFor();
    await site.getByRole('button', { name: '卡片挑选', exact: true }).click();
    await site.locator(`[data-lgboom-card-id="${douyinIds[2]}"] .lgboom-picker-check`).click();
    await site.getByRole('button', { name: '采作品', exact: true }).click();
    await site.getByText(/已保存 1 条作品摘要/).first().waitFor();
    const statuses = await sidePanel.evaluate(async (noteIds) => {
      const res = await chrome.runtime.sendMessage({ action: 'lingganLookupLocalStatus', noteIds, platform: 'douyin' });
      return res.statuses;
    }, douyinIds);
    assert.deepEqual(Object.keys(statuses), [douyinIds[2]]);
    assert.equal(statuses[douyinIds[2]].seedOnly, true);
    console.log('PASS 卡片挑选、侧边栏任务控制、焦点保留');

    const detailUrl = 'https://www.douyin.com/video/' + douyinIds[2];
    pages.set(detailUrl, '<main>已采作品</main>');
    await site.goto(detailUrl);
    await sidePanel.evaluate(async () => {
      const send = chrome.runtime.sendMessage.bind(chrome.runtime);
      const created = await send({ action: 'lingganProjectsAction', op: 'createProject', payload: { name: '回归项目' } });
      if (!created.success) throw new Error(created.message);
      const failures = [{ success: false, message: '写入失败' }, { success: true, data: 0 }, { error: '连接失败' }];
      chrome.runtime.sendMessage = (msg, ...args) => {
        if (msg.op === 'bulkAssignProject' && failures.length) return args[0](failures.shift());
        return send(msg, ...args);
      };
    });
    await clickSide('刷新');
    await sidePanel.getByText('仅摘要', { exact: true }).waitFor();
    const project = sidePanel.getByRole('combobox', { name: '项目' });
    const choose = async name => {
      await project.evaluate(button => button.click());
      await sidePanel.getByRole('option', { name }).evaluate(button => button.click());
    };
    for (const message of ['写入失败', '未更新', '连接失败']) {
      await choose('回归项目');
      await sidePanel.locator('.sp-notice--warning').filter({ hasText: message }).waitFor();
      assert.match(await project.innerText(), /未分组/);
      assert.equal(await sidePanel.locator('.sp-notice--success').count(), 0);
    }
    await choose('回归项目');
    await sidePanel.getByText('已归入项目', { exact: true }).waitFor();
    assert.match(await project.innerText(), /回归项目/);
    await choose('未分组');
    await sidePanel.getByText('已移出项目', { exact: true }).waitFor();
    assert.match(await project.innerText(), /未分组/);
    console.log('PASS 项目归组仅在写入成功后确认，失败保留原选择');

    const popup = await ctx.newPage();
    await popup.addInitScript(url => {
      chrome.tabs.query = async () => [{ id: 1, url }];
      const results = [
        { success: false, state: 'page_read_failed', message: '采集失败：2 篇作品均未保存。' },
        { success: true, state: 'page_read_partial', message: '部分采集：成功 1 篇，作品失败 1 篇' },
        { success: true, state: 'page_read_completed' },
      ];
      chrome.tabs.sendMessage = (_, msg, reply) => reply(msg.action === 'lingganStartBatchContent' ? results.shift() : {});
    }, xhsProfileUrl);
    await popup.goto(extension + '/popup.html');
    for (const [tone, copy] of [['warning', '均未保存'], ['warning', '成功 1 篇，作品失败 1 篇'], ['success', '已保存到本机数据面板']]) {
      await popup.locator('#btnBatchNotes').click();
      await popup.locator('#btnBatchConfirm').click();
      await popup.locator('#popupNotice.' + tone).filter({ hasText: copy }).waitFor();
    }
    console.log('PASS 批量作品弹窗区分全部失败、部分成功和全部成功');
  } finally {
    await ctx.close();
  }
}

check().catch((error) => { console.error(error); process.exitCode = 1; });
