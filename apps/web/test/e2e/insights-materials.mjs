// P12 / P15 UI acceptance against isolated synthetic route responses.
import { strict as assert } from 'node:assert';
import { mkdir } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';

const dist = fileURLToPath(new URL('../../dist/', import.meta.url));
const out = process.env.INSIGHTS_VISUAL_DIR;
if (out) await mkdir(out, { recursive: true });
const uuid = n => '00000000-0000-4000-8000-' + String(n).padStart(12, '0');
const domain = uuid(1);
const otherDomain = uuid(2);
const primary = uuid(3);
const alternate = uuid(4);
const member = uuid(5);
const domains = [{ domain_ref: domain, name: '作业观察' }, { domain_ref: otherDomain, name: '表达练习' }];
const at = '2026-12-25T09:00:00Z';
const originalTitle = '合成原作｜怎么比较两段作业记录？';
const secondTitle = '合成原作｜同一个题目的另一种情况';
const firstQuote = '我家能说出想法，写到本子上却卡住了。';
const turnQuote = '我把问题缩成先写一句，孩子写了开头。';
const counterQuote = '我家反过来，先写下来比当面说更容易。';
const withdrawnQuote = '有一段已经撤掉的合成评论。';
const refreshedQuote = '提醒后先拿笔，过了一会才写字。';
const otherQuote = '我家先把练习册放在桌上。';
const context = '父评问的是当天同一道题的口述与书写。';
const svg = '<svg xmlns="http://www.w3.org/2000/svg" width="380" height="510" viewBox="0 0 380 510"><rect width="380" height="510" fill="#ede8db"/><text x="36" y="110" fill="#252822" font-size="27">合成作品封面</text><path d="M36 168h308M36 220h308M36 272h308" stroke="#7b7c72"/></svg>';

function note(ref) {
  return {
    profile_ref: ref, evaluation_ref: uuid(8), domain_ref: domain, domains, domain_name: domains[0].name,
    source_kind: 'external_material', title: ref === primary ? originalTitle : secondTitle,
    cover: '/mock/material-cover', images: ['/mock/material-cover'], body: '先复述一次，再用手边那道题看看孩子从哪里开始。',
    published_at: at, author_name: '合成作者', event_kind: 'first_seen', event_at: at, external_tier: 'high_discussion',
    bookmarked: false, like_count: '4', collect_count: '1', comment_count: '108', allowed_actions: ['bookmark'],
  };
}

function material(n, profile, raw, fields = {}) {
  return {
    material_ref: uuid(n), revision_ref: uuid(n + 30), profile_ref: profile, domain_ref: domain,
    material_kind: 'experience', work_title: note(profile).title, statement: '两段记录呈现不同的启动困难',
    original_url: null, participants: ['家长', '孩子'], relation_state: 'direct',
    scene: '当天的作业', trigger: '家长请孩子先说一遍', action: '口述后把答案写到本子上',
    condition: '用同一道题', outcome: null, turn: null, observed_at: at, occurred_at: null,
    counter: false, bookmarked: false,
    quotes: [{ evidence_ref: uuid(n + 60), quote: raw, context: null }],
    uses: [{ decision: '和老师沟通时带哪两段记录', editorial_use: '对照同一道题的口述和落笔', limits: '限于这一次自述' }],
    ...fields,
  };
}

const first = material(10, primary, firstQuote, {
  quotes: [
    { evidence_ref: uuid(70), quote: firstQuote, context, action: '先说题目思路', occurred_at: at },
    { evidence_ref: uuid(71), quote: turnQuote, context: null, turn: '把任务缩成一句', outcome: '写下了开头' },
  ],
});
const reverse = material(12, alternate, counterQuote, { counter: true, relation_state: 'separate' });
const withdraw = material(13, primary, withdrawnQuote);
const updated = material(13, primary, refreshedQuote, { revision_ref: uuid(95) });
const other = material(16, alternate, otherQuote, { domain_ref: otherDomain });
const coverage = {
  platform_total: '108', collected: 6, sampled: 2, input_targets: 4, reviewed: 3, usable: 2,
  recognizable_readers: null, same_topic_support: null, waiting_context: 1, failed: 0,
};

async function run(browser, width, height) {
  const page = await browser.newPage({ viewport: { width, height }, locale: 'zh-CN', isMobile: width < 500, hasTouch: width < 500 });
  page.setDefaultTimeout(12000);
  const failures = [];
  const requests = [];
  const saved = new Set();
  let versionChanged = false;
  let canRead = true;
  let oldServer = false;
  let reportDelayed;
  let releaseDelayed;
  const delayedStarted = new Promise(resolve => { reportDelayed = resolve; });
  const delayedResult = new Promise(resolve => { releaseDelayed = resolve; });
  page.on('pageerror', error => failures.push(error.message));

  const booked = item => ({ ...item, bookmarked: saved.has(item.material_ref) });
  const root = '/api/insights/materials';
  await page.route('**/*', async route => {
    const request = route.request();
    const { pathname, searchParams } = new URL(request.url());
    const json = (value, status = 200) => route.fulfill({ status, json: value });
    if (pathname === '/insights/discovery') return route.fulfill({ path: dist + 'index.html' });
    if (pathname.startsWith('/ui-assets/')) return route.fulfill({ path: dist + pathname.slice('/ui-assets/'.length) });
    if (pathname === '/mock/material-cover') return route.fulfill({ body: svg, contentType: 'image/svg+xml' });
    if (pathname === '/api/local/auth/session') return json({ member: { ref: member, role: 'operator' } });
    if (pathname === '/api/insights/domains') return json({ domains, selected_domain: domain, admin: false });
    const feed = '/api/insights/discovery/notes';
    if (pathname === feed) return json({ items: [note(primary), note(alternate)], has_more: false, building: false, as_of: at });
    if (pathname === feed + '/' + primary || pathname === feed + '/' + alternate) return json(note(pathname.split('/').at(-1)));

    if (!pathname.startsWith(root)) { failures.push(request.method() + ' ' + pathname); return route.abort(); }
    requests.push({ path: pathname, method: request.method(), params: Object.fromEntries(searchParams) });
    if (oldServer || !canRead) return json({ code: 'not_visible' }, 404);
    if (pathname === root) {
      if (searchParams.get('q') === '迟到的查询') {
        reportDelayed();
        await delayedResult;
        return json({ items: [first], next_cursor: null, coverage: null }).catch(() => {});
      }
      const profile = searchParams.get('profile_ref');
      const currentDomain = searchParams.get('domain_ref');
      const q = searchParams.get('q');
      const field = searchParams.get('field');
      const wanted = currentDomain === otherDomain ? [other] : [first, reverse, versionChanged ? updated : withdraw];
      const match = (item, key) => ({
        quote: item.quotes.map(evidence => evidence.quote).join(' '), action: item.action,
        scene: item.scene, topic: item.statement, work: item.work_title,
      })[key]?.includes(q);
      const results = wanted.filter(item => (!profile || item.profile_ref === profile) &&
        (searchParams.get('counter') !== 'true' || item.counter) &&
        (searchParams.get('bookmarked') !== 'true' || saved.has(item.material_ref)) &&
        (!q || (field ? match(item, field) : ['quote', 'action', 'scene', 'topic', 'work'].some(key => match(item, key)))));
      const start = searchParams.get('cursor') ? 2 : 0;
      return json({ items: results.slice(start, start + 2).map(booked), next_cursor: results.length > start + 2 ? 'synthetic-scope-2' : null,
        coverage: profile ? coverage : null });
    }
    const [, id, resource] = pathname.slice(root.length).split('/');
    const item = [first, reverse, versionChanged ? updated : withdraw, other].find(item => item.material_ref === id);
    if (!item) return json({ code: 'not_visible' }, 404);
    if (item.revision_ref !== searchParams.get('revision_ref')) return json({ code: 'version_changed' }, 409);
    if (resource === 'bookmark') {
      if (request.method() === 'PUT') saved.add(id);
      else if (request.method() === 'DELETE') saved.delete(id);
      else failures.push(request.method() + ' ' + pathname);
      return json({ material_ref: id, revision_ref: item.revision_ref, bookmarked: saved.has(id) });
    }
    return json(booked(item));
  });

  const button = (name, area = page) => area.getByRole('button', { name, exact: true });
  const waitText = (text, area = page) => area.getByText(text, { exact: typeof text === 'string' }).first().waitFor();
  const dialog = page.getByRole('dialog', { name: '原作' });
  const workCard = page.locator('[data-profile="' + primary + '"]');
  const workMaterials = dialog.getByRole('region', { name: '这篇作品的读者材料' });
  const library = page.getByRole('region', { name: '读者材料', exact: true });
  const article = (text, area = library) => area.getByRole('article').filter({ has: page.getByText(text, { exact: true }) });
  const scrollInto = (locator) => locator.evaluate(element => element.scrollIntoView({ block: 'start' }));
  const shot = async name => { if (out) await page.screenshot({ path: out + '/p12-' + width + '-' + name + '.png' }); };
  const fits = locator => locator.evaluate(element => [...element.querySelectorAll('article, dl, blockquote, section, [role=search], h2, h4')].every(
    child => !child.clientWidth || child.scrollWidth <= child.clientWidth + 1
  ));

  try {
    await page.goto('http://localhost/insights/discovery?domain_ref=' + domain);
    await workCard.click();
    await waitText(originalTitle, dialog);
    await page.evaluate(() => document.fonts.ready);
    assert.equal(requests.filter(entry => entry.params.profile_ref).length, 0, 'the discovery preview must not fetch work-scoped materials');
    assert.equal(await button('读者补充材料', dialog).getAttribute('aria-expanded'), 'false');
    await shot('original-first');
    await button('读者补充材料', dialog).click();
    await waitText(firstQuote, workMaterials);
    assert.equal(requests.find(entry => entry.params.profile_ref)?.params.profile_ref, primary);
    assert.equal(await workMaterials.getByText(counterQuote, { exact: true }).count(), 0);
    await workMaterials.getByText('读者材料处理进度', { exact: true }).click();
    for (const label of ['已抽检', '进入研究', '同题支持', '处理失败']) await waitText(label, workMaterials);
    assert.equal(await workMaterials.locator('dd').filter({ hasText: /^0$/ }).count(), 1);
    const firstExpand = button('看完整经历与原声', article(firstQuote, workMaterials));
    await firstExpand.click();
    await waitText(/父评问的是当天同一道题/, workMaterials);
    await waitText(turnQuote, workMaterials);
    await waitText('把任务缩成一句', workMaterials);
    await waitText('写下了开头', workMaterials);
    const sources = workMaterials.getByText('核对来源编号', { exact: true });
    assert.equal(await workMaterials.getByText(uuid(70), { exact: true }).isVisible(), false);
    await sources.click();
    await waitText(uuid(70), workMaterials);
    await waitText(first.revision_ref, workMaterials);
    await sources.click();
    await workMaterials.getByText('找其他用法', { exact: true }).click();
    await waitText(/对照同一道题的口述和落笔/, workMaterials);
    assert(await fits(workMaterials));
    await scrollInto(workMaterials.getByRole('heading', { name: '完整经历与原声' }));
    await shot('experience');
    await scrollInto(workMaterials.getByText('找其他用法', { exact: true }));
    await shot('usage');
    await page.keyboard.press('Escape');
    await waitText(firstQuote, workMaterials);
    assert(await firstExpand.evaluate(element => element === document.activeElement));
    await button('收藏原话', article(firstQuote, workMaterials)).click();
    await waitText('已收入本人材料收藏。', workMaterials);
    assert.equal(await dialog.getByRole('button', { name: '收藏《' + originalTitle + '》' }).count(), 1);
    await button('关闭', dialog).click();
    await dialog.waitFor({ state: 'hidden' });

    await button('读者材料').click();
    await waitText(firstQuote, library);
    await button('继续加载材料', library).click();
    await waitText(withdrawnQuote, library);
    assert(requests.some(entry => entry.params.cursor === 'synthetic-scope-2'));
    await button('本人材料收藏', library).click();
    await waitText(firstQuote, library);
    assert.equal(await library.getByText(counterQuote, { exact: true }).count(), 0);
    await scrollInto(library);
    await shot('bookmarks');
    await button('取消收藏原话', library).click();
    await waitText('当前范围没有可查看的本人材料收藏。', library);
    await button('本人材料收藏', library).click();
    await waitText(firstQuote, library);
    await button('找相反情况', library).click();
    await waitText(counterQuote, library);
    assert.equal(await library.getByText(firstQuote, { exact: true }).count(), 0);
    assert(await fits(library));
    await scrollInto(library);
    await shot('counter');
    await button('查看来源作品', library).click();
    await waitText(secondTitle, dialog);
    await button('关闭', dialog).click();
    await dialog.waitFor({ state: 'hidden' });
    await waitText(counterQuote, library);

    await button('找相反情况', library).click();
    await waitText(firstQuote, library);
    for (const [field, label, value] of [
      ['quote', '原话', '写到本子上'], ['action', '动作', '口述后'], ['scene', '场景', '当天的作业'],
      ['topic', '主题', '启动困难'], ['work', '作品', '两段作业'],
    ]) {
      await library.getByRole('combobox', { name: '查找范围' }).click();
      await library.getByRole('option', { name: label, exact: true }).click();
      await library.getByRole('searchbox').fill(value);
      await button('查找', library).click();
      await waitText(firstQuote, library);
      assert(requests.some(entry => entry.params.field === field && entry.params.q === value));
    }
    await button('看完整经历与原声', article(firstQuote)).click();
    await waitText(turnQuote, library);
    await library.getByText('找其他用法', { exact: true }).click();
    await button('用这句查找材料', library).click();
    await waitText(firstQuote, library);
    assert(requests.some(entry => entry.params.field === 'quote' && entry.params.q === firstQuote));
    await button('清除查找', library).click();
    await waitText(reverse.quotes[0].quote, library);

    await button('继续加载材料', library).click();
    await waitText(withdrawnQuote, library);
    versionChanged = true;
    await button('看完整经历与原声', article(withdrawnQuote)).click();
    await waitText(/材料版本已更新/, library);
    await waitText(refreshedQuote, library);
    assert.equal(await library.getByText(withdrawnQuote, { exact: true }).count(), 0);

    await library.getByRole('searchbox').fill('迟到的查询');
    await button('查找', library).click();
    await delayedStarted;
    await page.getByLabel('切换领域').click();
    await button(domains[1].name).click();
    await waitText(otherQuote, library);
    releaseDelayed();
    assert.equal(await library.getByText(firstQuote, { exact: true }).count(), 0);
    canRead = false;
    await page.evaluate(() => window.dispatchEvent(new Event('visibilitychange')));
    await waitText(/当前无法查看读者材料/, library);
    assert.equal(await library.getByText(otherQuote, { exact: true }).count(), 0);

    canRead = true;
    oldServer = true;
    await page.goto('http://localhost/insights/discovery?domain_ref=' + domain + '&note=' + primary);
    await waitText(originalTitle, dialog);
    await button('读者补充材料', dialog).click();
    await waitText(/当前无法查看读者材料/, workMaterials);
    assert.equal(await dialog.getByRole('button', { name: '作品研究' }).count(), 1);
    await shot('legacy');
    assert.deepEqual(requests.filter(entry => entry.method !== 'GET').map(entry => entry.method), ['PUT', 'DELETE']);
    assert.deepEqual(failures, []);
    console.log('PASS P12 material flows ' + width + '×' + height + ', ' + requests.length + ' intercepted requests');
  } catch (error) {
    console.error(page.url(), failures, requests.slice(-5), (await page.locator('body').innerText()).slice(-1000));
    await shot('failure');
    throw error;
  } finally { await page.close(); }
}

const browser = await chromium.launch({ headless: true });
try {
  for (const [width, height] of [[1440, 900], [390, 844]]) await run(browser, width, height);
} finally { await browser.close(); }
