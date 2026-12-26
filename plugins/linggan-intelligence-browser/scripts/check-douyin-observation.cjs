// Offline only. Exercise the installed build's page controls and exported records.
const assert = require('node:assert/strict');
const path = require('node:path');
const { readFileSync } = require('node:fs');
const { chromium } = require('../../../apps/web/node_modules/playwright');

const dir = path.resolve(process.argv[2] || 'dist-public');
const id = '7123456789012345678';
const parent = { cid: '7123456789012345611', text: '主评论', reply_comment_total: 0 };
const page = comments => ({ comments, has_more: 0, cursor: 0 });
const reply = { cid: '7123456789012345612', text: '一条回复', reply_comment_total: 0 };
const visibleRow = '<section data-e2e="comment-list"><div data-e2e="comment-item"><div></div><div><div><div>' +
  '<div><a href="/user/Test">测试作者</a></div><div data-e2e="video-comment-more">' +
  '<div id="tooltip_' + parent.cid + '">更多</div></div></div><div><span><span>主评论</span></span></div>' +
  '<div>1天前</div><div><p>6</p></div></div></div></div></section>';
const emptyPanel = count => '<div id="detailrelatedVideoCard"><div>相关推荐</div><div>评论(' + count +
  ')</div><div data-e2e="comment-list">暂无评论</div></div>';
const nestedRow = visibleRow.slice(visibleRow.indexOf('<div'), -'</section>'.length)
  .replace(parent.cid, reply.cid).replace('主评论', '一条回复');
// On the live detail page the expand handler belongs to the label wrapper, not the button.
const moreReplies = '<button><div></div><div onclick="this.parentElement.before(document.querySelector(&quot;template&quot;).content.cloneNode(true));this.parentElement.remove()"><span>展开更多</span><span role="img"></span></div></button><button>收起</button>';
const expandable = visibleRow.replace('</div></section>',
  '<button><div></div><div onclick="this.parentElement.outerHTML=document.getElementById(&quot;step&quot;).innerHTML"><span>展开2条回复</span><span role="img"></span></div></button></div></section>') +
  '<template>' + nestedRow.replace(reply.cid, '7123456789012345613') + '</template>' +
  '<template id="step">' + nestedRow + moreReplies + '</template>';
const videoDetail = '<meta charset="utf-8"><video></video><div data-e2e="detail-video-info">' +
  '<h1>植物园游记 22</h1><div><button data-e2e="video-player-digg">22</button>' +
  '<button data-e2e="feed-comment-icon">4</button><button>收藏</button><button>分享</button>举报</div></div>';
const fourVisibleComments = '<section data-e2e="comment-list">' + [1, 2, 3, 4].map(n =>
  visibleRow.slice(visibleRow.indexOf('<div'), -'</section>'.length)
    .replace(parent.cid, `712345678901234563${n}`).replace('主评论', `公开评论 ${n}`)
).join('') + '</section>';
function checkFourVisibleComments(data, message, requests) {
  assert.equal(requests.length, 0);
  assert.deepEqual(data.comments.map(row => row.text).sort(),
    ['公开评论 1', '公开评论 2', '公开评论 3', '公开评论 4']);
  assert.equal(data.notes[0].commentObservation.stopReason, 'visible_comments_only');
  assert.equal(data.notes[0].commentObservation.partial, true);
  assert.match(message, /页面已加载的评论 4 条/);
}
const cases = [
  {
    name: '视频标题保留正文数字，排除同容器的互动按钮',
    video: true, workOnly: true,
    check(data) {
      assert.equal(data.notes.length, 1);
      assert.equal(data.notes[0].title, '植物园游记 22');
      assert.equal(data.notes[0].comments, 4);
    },
  },
  {
    name: '视频已显示页面计数所对应的四条公开评论，上限五条时仅读取当前页面',
    video: true, limit: 5, detailCount: 4, html: fourVisibleComments,
    respond: () => 403,
    check: checkFourVisibleComments,
  },
  {
    name: '视频公开评论列表显示末尾且未提供计数，保留已显示的四条',
    video: true, withoutVideoCount: true, limit: 5,
    html: fourVisibleComments.replace('</section>', '<div>暂时没有更多评论</div></section>'),
    respond: () => 403,
    check: checkFourVisibleComments,
  },
  {
    name: '搜索弹层只读当前图文，按楼补采并保留初次缺口',
    modal: true, limit: 1, repair: true,
    respond: () => { throw new Error('定向补采不能请求整篇评论'); },
    check(data, message, requests) {
      assert.equal(requests.length, 0);
      assert.equal(data.notes.length, 1);
      const note = data.notes[0];
      assert.equal(note.type, 'normal');
      assert.equal(note.platformContentId, id);
      assert.equal(note.authorName, '测试作者');
      assert.equal(note.likes, 0);
      assert.equal(note.collects, 0);
      assert.equal(note.shares, null);
      assert.equal(note.comments, 110);
      assert.equal(note.images.length, 2);
      assert.ok(!note.video);
      assert.equal(note.commentObservation.replyGaps.length, 1);
      assert.equal(data.comments.length, 3);
      const root = data.comments.find(row => row.commentId === parent.cid);
      assert.equal(root.author, '测试作者');
      assert.equal(root.text, '主评论');
      assert.equal(root.publishedAtText, '1天前');
      assert.equal(root.ipLocation, '重庆');
      const photo = data.comments.find(row => row.commentId === reply.cid);
      assert.equal(photo.likes, 0);
      assert.equal(photo.text, '');
      assert.deepEqual(photo.images, ['https://p.douyinpic.com/reply.svg']);
      assert.equal(root.repairHistory[0].before.observed, 0);
      assert.equal(root.repairHistory[0].after.observed, 1);
      assert.equal(root.repairHistory[1].before.observed, 1);
      assert.equal(root.repairHistory[1].after.observed, 2);
      assert.equal(data.comments.find(row => row.commentId === '7123456789012345613').rootCommentId, parent.cid);
      assert.equal(data.comments.find(row => row.commentId === reply.cid).rootCommentId, parent.cid);
    },
  },
  {
    name: '同一作品合并列表与页面的不同主评',
    limit: 3, html: visibleRow,
    respond: () => page([{ ...parent, cid: '7123456789012345622' }]),
    check(data) {
      assert.equal(data.comments.length, 2);
      assert.equal(data.notes[0].commentObservation.partial, true);
    },
  },
  {
    name: '二次展开后继续滚动评论列表，去重并保留回复数量',
    limit: 0, allReplies: true, detailCount: 4,
    html: expandable.replace('</section>', '<div style="height:1500px"></div><div id="more">加载中</div></section>') +
      '<template id="next">' + nestedRow.replace(reply.cid, '7123456789012345614') + '</template>' +
      '<script>addEventListener("scroll", () => {const el=document.getElementById("more");' +
      'if(el && el.getBoundingClientRect().top < innerHeight) el.outerHTML = document.getElementById("next").innerHTML;});</script>',
    respond: () => page([]),
    check(data) {
      const obs = data.notes[0].commentObservation;
      assert.equal(obs.parentCount, 2);
      assert.equal(obs.replyCount, 2);
      assert.equal(obs.partial, true);
      assert.equal(data.comments.find(row => row.commentId === parent.cid).reportedReplyCount, 2);
    },
  },
  {
    name: '详情页上限两条，避免继续展开下一批回复',
    limit: 2, allReplies: true, detailCount: 3, html: expandable,
    respond: () => page([]),
    check(data) {
      assert.equal(data.comments.length, 2);
      assert.equal(data.notes[0].commentObservation.replyGaps.length, 1);
    },
  },
  {
    name: '纯表情不丢弃，不当作配图',
    html: visibleRow.replace('主评论', '<img width="16" alt="[玫瑰]">'),
    limit: 1,
    respond: () => page([]),
    check(data) {
      assert.equal(data.comments[0].text, '[玫瑰]');
      assert.deepEqual(data.comments[0].images, []);
    },
  },
  {
    name: '详情只返回已加载主评时，勾选展开更多回复应继续读取本楼',
    limit: 0, allReplies: true, detailCount: 2,
    html: visibleRow.replace('</div></section>', '<button onclick="this.outerHTML=document.getElementsByTagName(&quot;template&quot;)[0].innerHTML">展开1条回复</button></div></section>') +
      '<template>' + nestedRow + '</template>',
    respond: () => page([]),
    check(data) {
      assert.equal(data.comments.length, 2);
      const nested = data.comments.find((row) => row.commentId === reply.cid);
      assert.equal(nested.rootCommentId, parent.cid);
      assert.equal(nested.replyTargetSource, 'unconfirmed');
      assert.equal(nested.parentCommentId, '');
    },
  },
  {
    name: '第一轮已读到末页且数量吻合，避免补充排序重复页推翻完成结果',
    limit: 0, detailCount: 3,
    respond: url => {
      const cursor = Number(url.searchParams.get('cursor'));
      const alternate = url.searchParams.get('sort_type') === '1';
      const row = { ...parent, cid: String(7123456789012345600n + BigInt(cursor)) };
      return { comments: [row], cursor: cursor + 1, has_more: alternate || cursor < 2 };
    },
    check(data, message, requests) {
      const observation = data.notes[0].commentObservation;
      assert.equal(data.comments.length, 3);
      assert.equal(observation.collectionReceipt.state, 'complete');
      assert.equal(observation.stopReason, 'comment_area_end');
      assert.equal(requests.length, 3);
      assert.doesNotMatch(message, /部分采集/);
    },
  },
  {
    name: '明确无评论时扫描配图，显示 0 张且不提示失败',
    scan: true, html: emptyPanel(0),
    respond: () => 403,
    check(data, message, requests) {
      assert.equal(requests.length, 0);
      assert.match(message, /评论图片 · 0 张/);
      assert.doesNotMatch(message, /0\/3|失败/);
    },
  },
  {
    name: '主页列表拒绝访问时停止，不重试，不误报零评论',
    profile: true, denyProfile: true, limit: 3,
    respond: () => { throw new Error('名单受限后不应请求评论'); },
    check(message, requests) {
      assert.equal(requests.length, 1);
      assert.match(message, /主页作品列表访问受限.*未执行评论采集/);
      assert.match(message, /已停止/);
      assert.doesNotMatch(message, /评论 0 条|暂无评论|失败|任务未完成|已完成/);
    },
  },
  {
    name: '首篇评论受限时停止，不计作零评论，不请求下一篇',
    profile: true, limit: 2,
    respond: () => 403,
    check(data, message, requests) {
      assert.equal(requests.length, 1);
      assert.equal(data.comments.length, 0);
      assert.match(message, /已停止.*未取得可确认的评论结果.*未执行 1 篇/s);
      assert.doesNotMatch(message, /失败|已完成|0 条评论|评论 0 条|任务未完成/);
    },
  },
  {
    name: '主页批量采评两篇均明确为零，正常结束且不发评论请求',
    profile: true, limit: 2, pageCount: 0,
    respond: () => 403,
    check(data, message, requests) {
      assert.equal(requests.length, 0);
      assert.equal(data.comments.length, 0);
      assert.equal(data.notes.length, 2);
      assert.ok(data.notes.every(row => row.comments === 0 && row.commentObservation.stopReason === 'confirmed_empty'));
      assert.match(message, /成功 2 篇/);
      assert.match(message, /采集评论 0 条/);
    },
  },
  {
    name: '当前详情页同时明示评论(0)和暂无评论，不额外请求',
    html: '<div data-e2e="comment-list" hidden>暂无评论</div>' + emptyPanel(0),
    respond: () => 403,
    check(data, message, requests) {
      const observation = data.notes[0].commentObservation;
      assert.equal(requests.length, 0);
      assert.equal(data.comments.length, 0);
      assert.equal(observation.pageCommentCount, 0);
      assert.equal(observation.stopReason, 'confirmed_empty');
      assert.equal(observation.collectionReceipt.state, 'complete');
      assert.match(message, /暂无评论/);
      assert.match(message, /当前评论 · 0 条/);
      assert.doesNotMatch(message, /0\/3|失败/);
    },
  },
  {
    name: '仅有空提示且页签有评论时不误报零条',
    html: emptyPanel(3),
    respond: () => page([parent]),
    check(data, message, requests) {
      assert.ok(requests.length > 0);
      assert.equal(data.comments.length, 1);
      assert.notEqual(data.notes[0].commentObservation.stopReason, 'confirmed_empty');
    },
  },
  {
    name: '主页批量读取遇到回复限制，保留第一篇并停止，不再请求第二篇',
    profile: true, limit: 2,
    respond: url => url.pathname.includes('/reply/') ? 429 : page([{ ...parent, reply_comment_total: 1 }]),
    check(data, message, requests) {
      assert.equal(requests.length, 2);
      assert.equal(data.comments.length, 1);
      assert.match(message, /已停止.*1\/2.*已保留 1 条评论.*部分采集 1 篇/s);
      assert.doesNotMatch(message, /失败|已完成|任务未完成/);
      assert.match(message, /未执行 1 篇/);
    },
  },
  {
    name: '再次只读可见评论，不覆盖同一评论已取得的发布时间和回复数',
    html: visibleRow, repeatVisible: true,
    respond: () => page([{ ...parent, create_time: 1700000000 }]),
    check(data, message) {
      assert.match(message, /页面已加载/);
      assert.equal(data.notes[0].commentObservation.stopReason, 'visible_comments_only');
      assert.equal(data.comments.length, 1);
      assert.equal(data.comments[0].publishedAt, 1700000000000);
      assert.equal(data.comments[0].reportedReplyCount, 0);
    },
  },
  {
    name: '两轮返回空列表，同一作品页面已加载一条，保留并注明范围',
    html: visibleRow,
    respond: () => page([]),
    check(data, message) {
      assert.deepEqual(data.comments.map(row => row.commentId), [parent.cid]);
      assert.equal(data.notes[0].commentObservation.stopReason, 'visible_comments_only');
      assert.match(message, /页面已加载的评论 1 条/);
    },
  },
  {
    name: '回复读取受限，不请求下一楼的回复，保存本页两条主评论',
    respond: url => url.pathname.includes('/reply/') ? 429 :
      page([parent, { ...parent, cid: '7123456789012345613' }].map(row => ({ ...row, reply_comment_total: 1 }))),
    check(data, message, requests) {
      assert.equal(data.comments.length, 2);
      assert.equal(data.notes[0].commentObservation.replyGaps.length, 2);
      assert.equal(requests.length, 2);
      assert.match(message, /访问受限/);
    },
  },
  {
    name: '页码停滞不能宣布已到底',
    respond: () => ({ comments: [parent], cursor: 0, has_more: 1 }),
    check(data, message, requests) {
      assert.equal(data.notes[0].commentObservation.stopReason, 'cursor_stalled');
      assert.equal(data.comments.length, 1);
      assert.match(message, /部分采集/);
      assert.equal(requests.length, 1);
    },
  },
  {
    name: '两轮排序去重，标出缺失的回复，不把未知点赞数写成零',
    checkDashboard: true,
    respond: url => url.pathname.includes('/reply/')
      ? page([reply, reply]) : page([{ ...parent, reply_comment_total: 2 }]),
    check(data, message, requests) {
      const observation = data.notes[0].commentObservation;
      assert.equal(data.comments.length, 2);
      assert.equal(observation.parentCount, 1);
      assert.equal(observation.replyCount, 1);
      assert.equal(observation.uniqueCollectedCount, 2);
      assert.deepEqual(observation.replyGaps, [{ rootCommentId: parent.cid, expected: 2, observed: 1 }]);
      assert.equal(observation.stopReason, 'reply_gap');
      assert.equal(data.comments.find(c => c.commentId === reply.cid).likes, null);
      assert.equal(requests.filter(url => url.pathname.includes('/reply/')).length, 1);
      assert.match(message, /回复缺口/);
    },
  },
  {
    name: '翻页受限，保留已取得的评论',
    respond: url => url.searchParams.get('cursor') === '0'
      ? { comments: [parent], cursor: 20, has_more: 1 } : 403,
    check(data, message) {
      assert.deepEqual(data.comments.map(row => row.commentId), [parent.cid]);
      assert.match(message, /已停止.*部分采集/s);
      assert.equal(data.notes[0].commentObservation.stopReason, 'access_denied');
    },
  },
];

async function check(scenario) {
  const context = await chromium.launchPersistentContext('', {
    channel: 'chromium', headless: true, args: [
      '--disable-extensions-except=' + dir, '--load-extension=' + dir,
      '--host-resolver-rules=MAP * ~NOTFOUND', '--proxy-server=http://127.0.0.1:1',
      '--proxy-bypass-list=<-loopback>',
    ],
  });
  try {
    const worker = context.serviceWorkers()[0] || await context.waitForEvent('serviceworker');
    const requests = [];
    await context.route(/^https?:/, route => {
      const url = new URL(route.request().url());
      if (scenario.modal && route.request().isNavigationRequest()) {
        const withBadges = html => html
          .replace('data-e2e="comment-item">', 'data-e2e="comment-item"><a href="/user/Test"><img alt="头像"></a>')
          .replace('测试作者</a>', '<span>测试作者</span><div class="semi-tag">作者</div></a>')
          .replace('</span></span></div>', '</span></span><div class="semi-tag">作者回复过</div></div>')
          .replace('1天前', '1天前·重庆');
        const pictureReply = withBadges(nestedRow).replace('一条回复', '<img width="120" src="https://p.douyinpic.com/reply.svg">')
          .replace('<div class="semi-tag">作者回复过</div>', '')
          .replace('<p>6</p>', '<p>0</p>');
        const list = withBadges(visibleRow).replace('</div></section>', '<button onclick="this.outerHTML=document.querySelector(&quot;template&quot;).innerHTML">展开2条回复</button></div></section>');
        const svg = n => '<div class="dySwiperSlide"><img src="https://p.douyinpic.com/' + n + '.svg"></div>';
        return route.fulfill({ contentType: 'text/html', body: '<meta charset="utf-8">' +
          '<div data-e2e-vid="123">' + visibleRow.replace(parent.cid, '999') + '</div>' +
          '<div data-e2e="feed-active-video" data-e2e-vid="' + id + '">' +
          '<a href="/user/Example"></a><div data-e2e="feed-video-nickname">@测试作者</div>' +
          '<div data-e2e="video-desc">图文正文</div><div data-e2e="video-info">图文</div>' +
          '<video></video>' + svg(1) + svg(2) + '<span data-e2e="video-player-digg">赞</span>' +
          '<span data-e2e="video-player-collect">收藏</span><span data-e2e="video-player-share">分享</span>' +
          '<button data-e2e="feed-comment-icon" onclick="this.nextElementSibling.hidden=false">110</button>' +
          '<div hidden>' + list + '</div><template>' + pictureReply + nestedRow.replace(reply.cid, '7123456789012345613') + '</template></div>' });
      }
      if (scenario.modal && url.pathname === '/reply.svg') {
        return new Promise(resolve => setTimeout(resolve, 700)).then(() => route.fulfill({
          contentType: 'image/svg+xml', body: '<svg xmlns="http://www.w3.org/2000/svg" width="320" height="320"/>',
        }));
      }
      if (scenario.modal && url.hostname === 'p.douyinpic.com') {
        return route.fulfill({ contentType: 'image/svg+xml', body: '<svg xmlns="http://www.w3.org/2000/svg" width="240" height="320"/>' });
      }
      if (scenario.profile && route.request().isNavigationRequest()) return route.fulfill({
        contentType: 'text/html', body: '<meta charset="utf-8"><div data-e2e="user-detail"><h1>测试作者</h1></div>' +
          '<div data-e2e="scroll-list"><a href="/video/' + id + '"><img alt="作品一">0<br>作品一</a>' +
          '<a href="/video/7123456789012345679"><img alt="作品二">13<br>作品二</a></div>',
      });
      if (scenario.denyProfile && url.pathname.includes('/aweme/post/')) {
        requests.push(url);
        return route.fulfill({ status: 403 });
      }
      if (url.pathname.includes('/aweme/post/')) return route.fulfill({
        json: { has_more: 0, aweme_list: [id, '7123456789012345679'].map(aweme_id => ({
          aweme_id, desc: '测试作品', statistics: { comment_count: scenario.pageCount ?? 10 },
        })) },
      });
      if (url.pathname.includes('/aweme/detail/')) return route.fulfill({
        json: { aweme_detail: {
          aweme_id: url.searchParams.get('aweme_id'), desc: '测试作品',
          ...(scenario.video && scenario.detailCount != null ? { statistics: { comment_count: scenario.detailCount } } : {}),
        } },
      });
      if (scenario.video && route.request().isNavigationRequest()) return route.fulfill({
        contentType: 'text/html',
        body: (scenario.withoutVideoCount ? videoDetail.replace(/<button data-e2e="feed-comment-icon">4<\/button>/, '') : videoDetail)
          + (scenario.html || ''),
      });
      if (route.request().isNavigationRequest()) return route.fulfill({
        contentType: 'text/html', body: '<meta charset="utf-8"><div data-e2e="note-detail">' +
          '<div data-e2e="player-container"><img alt="测试"></div>' +
          (scenario.detailCount == null ? '' : '<span data-e2e="feed-comment-icon">' + scenario.detailCount + '</span>') +
          '<a href="/user/Example">测试作者</a><h3>测试作品</h3></div>' + (scenario.html || ''),
      });
      if (!url.pathname.includes('/comment/')) return route.fulfill({ status: 404 });
      requests.push(url);
      const response = scenario.respond(url, requests);
      return route.fulfill(typeof response === 'number' ? { status: response } : { json: response });
    });
    const tab = context.pages()[0];
    const detailPath = (scenario.video ? '/video/' : '/note/') + id;
    await tab.goto('https://www.douyin.com' + (scenario.modal ? '/jingxuan/search/test?modal_id=' + id : scenario.profile ? '/user/MS4wLjABAAAAExample' : detailPath));
    const click = name => tab.getByRole('button', { name, exact: true }).click();
    if (scenario.workOnly) {
      await click('采集作品');
      await tab.getByRole('status').filter({ hasText: /已读取视频.*已保存到本机/ }).waitFor();
      const popup = await context.newPage();
      await popup.goto('chrome-extension://' + new URL(worker.url()).host + '/popup.html');
      const [download] = await Promise.all([popup.waitForEvent('download'), popup.locator('#btnExport').click()]);
      scenario.check(JSON.parse(readFileSync(await download.path(), 'utf8')));
      return;
    }
    await click(scenario.profile ? '批量评论' : scenario.scan ? '评论图片' : '采集评论');
    const limit = scenario.profile || scenario.scan ? tab.locator('[role=dialog] input').first() : tab.getByRole('textbox', { name: '评论上限' });
    await limit.fill(String(scenario.limit ?? 3));
    if (scenario.allReplies) await tab.getByText('展开更多回复', { exact: true }).click();
    await click(scenario.scan ? '开始扫描' : '开始采集');
    const status = tab.locator('.lgboom-dy-taskbar:is([data-task-state=done],[data-task-state=error],[data-task-state=idle]) > div');
    await status.waitFor({ timeout: 60000 });
    if (scenario.repair) {
      // Both replies are visible on the second pass. Only the unsaved one consumes quota.
      await click('采集评论');
      await tab.waitForFunction(() => document.activeElement?.getAttribute('aria-label') === '评论上限');
      const scope = tab.getByRole('combobox', { name: '采集范围' });
      await scope.click();
      const options = tab.getByRole('listbox', { name: '采集范围' }).getByRole('option');
      const target = options.filter({ hasText: '尾号 ' + parent.cid.slice(-6) });
      assert.equal(await target.count(), 1);
      await scope.focus();
      const optionCount = await options.count();
      for (let index = 0; index < optionCount; index += 1) {
        await tab.keyboard.press('Tab');
        if (await target.evaluate(el => el === el.getRootNode().activeElement)) break;
      }
      assert.equal(await target.evaluate(el => el === el.getRootNode().activeElement), true);
      await tab.keyboard.press('Enter');
      await tab.getByRole('textbox', { name: '本楼回复上限' }).waitFor({ timeout: 2000 });

      await scope.press('ArrowDown');
      await options.first().waitFor({ timeout: 2000 });
      await tab.keyboard.press('Escape');
      assert.equal(await scope.evaluate(el => el === el.getRootNode().activeElement), true);
      assert.equal(await scope.getAttribute('aria-expanded'), 'false');
      await scope.click();
      await tab.getByRole('textbox', { name: '本楼回复上限' }).focus();
      assert.equal(await scope.getAttribute('aria-expanded'), 'false');
      assert.equal(await scope.evaluate(el => getComputedStyle(el).borderTopWidth), '1px');
      assert.ok(await scope.evaluate(el => getComputedStyle(el).getPropertyValue('--lgi-ink').trim()));
      await tab.getByRole('textbox', { name: '本楼回复上限' }).fill('1');
      await click('开始采集');
      const image = tab.locator('img[src$="reply.svg"]');
      await image.waitFor({ state: 'attached' });
      await click('暂停');
      await tab.waitForFunction(() => document.querySelector('img[src$="reply.svg"]')?.complete);
      await tab.getByRole('button', { name: '继续', exact: true }).waitFor({ timeout: 2000 });
      await click('继续');
      await status.filter({ hasText: '0 → 1 / 2' }).waitFor({ timeout: 12000 });

      const source = await context.newPage();
      await source.goto('chrome-extension://' + new URL(worker.url()).host + '/dashboard.html');
      const [workId, { statuses }] = await source.evaluate(async (workId) => [workId, await chrome.runtime.sendMessage({
        action: 'lingganLookupLocalStatus', platform: 'douyin', noteIds: [workId],
      })], id);
      assert.equal(statuses[workId].collected, true);
      const opened = await source.evaluate((target) => chrome.runtime.sendMessage({
        action: 'lingganOpenRepairTarget', target,
      }), { platform: 'douyin', noteId: `dy_${id}`, noteUrl: tab.url(), rootCommentId: parent.cid });
      assert.equal(opened.success, true);
      await click('补采本楼');
      await status.filter({ hasText: '1 → 2 / 2 · 已补齐' }).waitFor({ timeout: 12000 });
      await source.close();
    }
    if (scenario.repeatVisible) {
      await click('采集评论');
      await tab.getByRole('textbox', { name: '评论上限' }).fill('1');
      await click('开始采集');
      await status.filter({ hasText: '页面已加载的评论 1 条' }).waitFor();
    }
    const message = await status.innerText();
    console.log(scenario.name, message.replaceAll('\n', ' '));
    if (scenario.checkDashboard) {
      await click('采集作品');
      await tab.getByRole('status').filter({ hasText: /已读取图文.*已保存到本机/ }).waitFor();
    }
    if (!scenario.denyProfile) assert.doesNotMatch(message, /任务未完成/);
    const popup = await context.newPage();
    await tab.bringToFront();
    await popup.goto('chrome-extension://' + new URL(worker.url()).host + '/popup.html');
    if (scenario.denyProfile) {
      scenario.check(message, requests);
      await popup.locator('#btnExport').click();
      await popup.getByText(/本机还没有数据/).waitFor({ timeout: 5000 });
      return;
    }
    const [download] = await Promise.all([popup.waitForEvent('download'), popup.locator('#btnExport').click()]);
    scenario.check(JSON.parse(readFileSync(await download.path(), 'utf8')), message, requests);
    if (scenario.checkDashboard) {
      const [panel] = await Promise.all([context.waitForEvent('page'), popup.locator('#btnDashboard').click()]);
      const row = panel.locator('.data-table-notes tbody tr').first();
      assert.match(await row.innerText(), /部分 2/);
      const [csv] = await Promise.all([panel.waitForEvent('download'),
        panel.getByRole('button', { name: '导出 CSV' }).click()]);
      const result = readFileSync(await csv.path(), 'utf8');
      assert.match(result, /最近评论采集/);
      assert.match(result, /回复缺口 · 主评 1，回复 1/);
      if (process.env.OBS_SCREENSHOT) await panel.screenshot({ path: process.env.OBS_SCREENSHOT });
    }
  } finally {
    await context.close();
  }
}
(async () => {
  for (const scenario of cases) await check(scenario);
  console.log('PASS', cases.length);
})().catch(error => { console.error(error); process.exitCode = 1; });
