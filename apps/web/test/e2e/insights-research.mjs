// B06 合成浏览器验收。全部请求由 Playwright 本地截获。
import { strict as assert } from 'node:assert';
import { mkdir } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';

const dist = fileURLToPath(new URL('../../dist/', import.meta.url));
const out = process.env.INSIGHTS_VISUAL_DIR;
if (out) await mkdir(out, { recursive: true });
const key = n => '00000000-0000-4000-8000-' + String(n).padStart(12, '0');
const domain = key(1);
const evaluation = key(2);
const primary = key(3);
const alternate = key(4);
const author = key(5);
const own = key(7);
const evidenceOne = key(8);
const evidenceTwo = key(9);
const evidenceImage = key(10);
const image = key(11);
const alternateDomain = key(12);
const firstBrief = 'a'.repeat(64);
const secondBrief = 'b'.repeat(64);
const thirdBrief = 'c'.repeat(64);
const at = '2026-12-25T09:00:00Z';
const title = '合成原作｜家长如何把两份作业带去沟通？';
const otherTitle = '合成原作｜另一篇作品';
const ownTitle = '合成发布｜阅读复盘';
const longTitle = '超长标题作业与沟通'.repeat(18);
const rawOne = '理科能跟上，语文补课后还是落后。';
const rawTwo = '我家能说出来，写答案却卡住了。';
const domains = [{ domain_ref: domain, name: '亲子教育' }];
const svg = '<svg xmlns="http://www.w3.org/2000/svg" width="420" height="560" viewBox="0 0 420 560"><rect width="420" height="560" fill="#ECE7D8"/><text x="32" y="100" fill="#242624" font-size="29">合成作品封面</text><path d="M32 190h356m-356 90h356m-356 90h356" stroke="#747769"/></svg>';

const slots = ['conclusion', 'construction', 'readers', 'expression'];
const task = (seq, decision, refs, origin = 'independent', changed = false) => ({
  task_ref: key(seq), revision_ref: key(seq + (changed ? 2 : 1)), origin, decision,
  answer_scope: origin === 'original' ? '两次可比的明确作业记录' : '对照家长提供的作业实例',
  disposition: origin === 'original' ? 'hold' : 'propose',
  reason: origin === 'original' ? '缺同一任务的前后材料' : '已有一条直接发言可核对',
  next_check: origin === 'original' ? '补到同一项任务的前后记录后再看' : null,
  evidence_refs: refs, proposal: null,
});

const block = (slot, state, fragments = [], gaps = []) => ({
  slot, state, fragments, gap_codes: gaps, updated_at: state === 'ready' || state === 'partial' ? at : null,
});
const fragment = (fragment_key, text, refs) => ({
  fragment_key, text, claim_kind: 'editorial_suggestion', use_label: '可用范围以作品原件为准', evidence_refs: refs,
});

async function run(browser, width, height) {
  const page = await browser.newPage({ viewport: { width, height }, locale: 'zh-CN' });
  page.setDefaultTimeout(20000);
  const errors = [];
  const requests = { detail: [], brief: [], evidence: [], writes: [] };
  page.on('pageerror', error => errors.push(error.message));
  const member = author;
  let canReadResearch = true;
  let revision = firstBrief;
  let off = false;
  let captureSummary;
  let releaseSummary;
  const delayedSummary = new Promise(resolve => { releaseSummary = resolve; });
  const summaryStarted = new Promise(resolve => { captureSummary = resolve; });
  let delayed = false;

  function note(ref) {
    return {
      profile_ref: ref, domain_ref: domain, evaluation_ref: evaluation, domains, domain_name: '亲子教育',
      source_kind: ref === own ? 'own_publication' : 'external_material',
      title: ref === own ? ownTitle : ref === alternate ? otherTitle + ' · ' + longTitle : title,
      published_at: ref === alternate ? null : at, author_name: ref === alternate ? null : '合成作者',
      cover: ref === alternate ? null : '/mock/research-cover', images: ref === alternate ? [] : ['/mock/research-cover', '/mock/research-cover?image=2'],
      body: '作业沟通原作。'.repeat(66), event_kind: 'first_seen', event_at: at, bookmarked: false,
      external_tier: 'high_discussion', own_perf_tier: 'read_qualified', diagnosis: 'read_hit_weak_cover',
      like_count: '20', collect_count: '0', comment_count: '303', allowed_actions: ['bookmark', 'request_research'],
    };
  }

  function brief(ref) {
    const base = {
      schema_version: 'insights.research.v1', profile_ref: ref, domain_ref: domain, evaluation_ref: evaluation,
      purpose: ref === alternate ? null : 'operating', nomination: null, updated_at: null, brief_revision: null,
      original_task: null, independent_tasks: null, task_coverage: 'unknown', coverage: null, changes: null,
      allowed_actions: ['refresh'], availability: 'enabled', blocks: slots.map(slot => block(slot, 'not_run')),
    };
    if (off) return { ...base, availability: 'disabled', purpose: null, blocks: null };
    if (ref === alternate) return base;
    const tasks = [
      task(21, revision === firstBrief ? '跨科差异时挑哪份作业' : '跨科差异时先看未动笔的位置', [evidenceOne], 'independent', revision !== firstBrief),
      task(31, '同一道题，口述与落笔差在哪', [evidenceTwo]),
      task(41, '第三条合成线索', []),
    ];
    return {
      ...base, brief_revision: revision, updated_at: at, allowed_actions: ['view_evidence', 'refresh'],
      original_task: task(51, '后来是否一定逆袭', [], 'original'),
      independent_tasks: revision === thirdBrief ? tasks.slice(1) : tasks, task_coverage: 'partial',
      blocks: [
        block('conclusion', 'partial', [fragment('one', '现有作业可帮助定位沟通时要核对的困难。', [])]),
        block('construction', 'no_signal'),
        block('readers', 'ready', [fragment('two', '两条发言各自提供了可对照的作业情境。', [])]),
        block('expression', 'ready', [fragment('image', '原图可核对题目与作业在画面中的位置。', [evidenceImage])]),
      ],
      coverage: revision === thirdBrief ? null : { platform_total: '303', collected: '9007199254740993', admitted: '0',
        reviewed: null, effective: null, distinct_readers: null, as_of: at, scope: 'sample', gap_codes: [] },
      changes: revision === secondBrief ? [{ change_ref: key(72), task_ref: key(21), affected_fragment_keys: ['two'],
        kind: 'updated', before: null, after: null, why: '新增一条合成证据，明确第一处未动笔的位置。',
        kept: ['口述与落笔仍可核对'], gaps: [], allowed_actions: ['refresh'] }] : null,
    };
  }

  function evidence(ref) {
    const isImage = ref === evidenceImage;
    return {
      profile_ref: primary, brief_revision: revision, evidence_ref: ref, source_profile_ref: primary,
      source_version: isImage ? 'image-v1' : ref === evidenceOne ? 'comment-v1' : 'comment-v2',
      observed_at: at, occurred_at: null, kind: isImage ? 'image' : 'comment',
      text_location: isImage ? null : {
        field: 'comment', start: 6, end: 22, before: '🙋 家长说\n', quote: ref === evidenceOne ? rawOne : rawTwo,
        after: '。\n' + '这是用于检查自动换行的可见语境。'.repeat(18),
      },
      image_location: isImage ? { materialization_ref: image, position: 2, region: { x: 0, y: 0, width: 1, height: 1 } } : null,
      context: isImage ? null : { state: 'thread_only', speaker_relation: 'unknown', event_relation: 'unknown' },
      contribution: [{ fragment_key: 'two', role: isImage ? 'expression' : 'support', use_label: '用于确认具体材料和范围' }],
    };
  }

  const shot = async name => { if (out) await page.screenshot({ path: out + '/research-mock-' + width + '-' + name + '.png' }); };
  await page.route('**/*', async route => {
    const request = route.request();
    const { pathname, searchParams } = new URL(request.url());
    const json = (value, status = 200) => route.fulfill({ status, json: value });
    if (pathname === '/insights/discovery') return route.fulfill({ path: dist + 'index.html' });
    if (pathname.startsWith('/ui-assets/')) return route.fulfill({ path: dist + pathname.slice('/ui-assets/'.length) });
    if (pathname === '/mock/research-cover') return route.fulfill({ body: svg, contentType: 'image/svg+xml' });
    if (pathname === '/api/local/auth/session') return json({ member: { ref: member, role: 'operator' } });
    if (request.method() !== 'GET') requests.writes.push(pathname);
    if (pathname === '/api/insights/materials') return json({ items: [], next_cursor: null, coverage: null });
    if (pathname === '/api/insights/domains') return json({
      domains: [...domains, { domain_ref: alternateDomain, name: '表达练习' }], selected_domain: domain, admin: false,
    });
    const api = '/api/insights/discovery/notes';
    if (pathname === api) return json({
      items: searchParams.get('domain_ref') === alternateDomain ? [] : [primary, alternate, own].map(note),
      has_more: false, building: false, as_of: at,
    });
    if (!pathname.startsWith(api + '/')) { errors.push(pathname); return route.abort(); }
    const [profile, resource, action, ref] = pathname.slice(api.length + 1).split('/');
    if (resource === 'images') return json({ code: 'not_visible' }, 404);
    if (resource !== 'research') { requests.detail.push(profile); return json(note(profile)); }
    if (action === 'evidence') {
      const requested = searchParams.get('brief_revision');
      requests.evidence.push({ ref, requested, member });
      if (revision === thirdBrief && ref === evidenceOne) return json({ code: 'not_visible' }, 404);
      if (requested !== revision) return json({ code: 'version_changed' }, 409);
      return json(evidence(ref));
    }
    assert.equal(searchParams.get('evaluation_ref'), evaluation);
    requests.brief.push({ profile, member });
    const payload = brief(profile);
    if (delayed && profile === primary) {
      captureSummary();
      await delayedSummary;
      payload.progress = { my_request: { request_ref: key(90), status: 'fulfilled', created_at: at, ended_at: at },
        components: null, remaining: null, progress_revision: 'd'.repeat(64) };
    }
    if (!canReadResearch) return json({ code: 'forbidden' }, 403);
    return json(payload);
  });

  const entry = 'http://localhost/insights/discovery?domain_ref=' + domain;
  const dialog = page.getByRole('dialog');
  const card = ref => page.locator('[data-profile="' + ref + '"]');
  const button = (name, area = dialog) => area.getByRole('button', { name, exact: true });
  const scopes = dialog.getByRole('region', { name: '证据回查' });
  const waitText = (text, area = dialog) => area.getByText(text, { exact: typeof text === 'string' }).first().waitFor();
  const taskEvidence = title => dialog.locator('details').filter({ has: page.getByText(title, { exact: true }) })
    .getByRole('button', { name: '核对原话' });
  const focusAt = target => target.evaluate(element => element === document.activeElement);
  const tally = () => [requests.brief.length, requests.evidence.length, requests.writes.length];
  const enlargeText = (active) => dialog.evaluate((element, active) => {
    const style = getComputedStyle(element);
    const tokens = ['object', 'section', 'reading', 'body', 'control', 'label'].map(name => '--lgi-type-' + name + '-size');
    for (const token of tokens) {
      if (active) element.style.setProperty(token, (Number.parseFloat(style.getPropertyValue(token)) * 2) + 'px');
      else element.style.removeProperty(token);
    }
  }, active);
  const assertFits = async () => assert(await dialog.evaluate(element => [...element.querySelectorAll('h2, section, blockquote, summary, button')]
    .filter(item => item.clientWidth > 0).every(item => item.scrollWidth <= item.clientWidth + 1)));


  try {
    await page.goto(entry);
    await card(primary).waitFor();
    assert.deepEqual(tally(), [0, 0, 0]);
    await card(primary).focus();
    await page.keyboard.press('Enter');
    await waitText(title);
    await page.evaluate(() => document.fonts.ready);
    assert.equal(await button('作品研究').getAttribute('aria-expanded'), 'false');
    assert.deepEqual(tally(), [0, 0, 0]);
    await shot('original');
    await button('下一张').click();
    await button('展开原文').click();
    await button('作品研究').focus();
    await page.keyboard.press('Space');
    await waitText('原题暂缓');
    assert.deepEqual(tally(), [1, 0, 0]);
    await waitText('9,007,199,254,740,993');
    await dialog.getByRole('heading', { name: '原题暂缓' }).evaluate(element => element.scrollIntoView({ block: 'start' }));
    await shot('brief');

    const first = taskEvidence('跨科差异时挑哪份作业');
    await first.focus();
    await page.keyboard.press('Enter');
    await waitText(rawOne, scopes);
    assert.deepEqual(tally(), [1, 1, 0]);
    assert.equal(await scopes.locator('mark').innerText(), rawOne);
    assert.equal(await scopes.getByText(rawTwo, { exact: true }).count(), 0);
    await scopes.evaluate(element => element.scrollIntoView({ block: 'start' }));
    await shot('evidence');
    await enlargeText(true);
    await scopes.evaluate(element => element.scrollIntoView({ block: 'start' }));
    await assertFits();
    assert.equal(await scopes.locator('mark').innerText(), rawOne);
    await shot('evidence-zoom-200');
    await enlargeText(false);
    await page.keyboard.press('Escape');
    await scopes.waitFor({ state: 'hidden' });
    assert(await focusAt(first));
    const second = taskEvidence('同一道题，口述与落笔差在哪');
    await second.click();
    await waitText(rawTwo, scopes);
    await button('收起证据').click();
    assert(await focusAt(second));
    assert.deepEqual(tally(), [1, 2, 0]);

    await button('核对依据').click();
    await waitText('来源原图暂不可用', scopes);
    assert.equal(await dialog.getByRole('heading', { name: '原题暂缓' }).count(), 1);
    await button('收起证据').click();

    revision = secondBrief;
    await button('刷新研究').click();
    await waitText('这次变化');
    await waitText(/新增一条合成证据/);
    assert.equal(await dialog.getByText('2 / 2', { exact: true }).count(), 1);
    assert.equal(await button('收起原文').count(), 1);
    const changed = taskEvidence('跨科差异时先看未动笔的位置');
    revision = thirdBrief;
    await changed.click();
    await waitText(/当前证据无法查看/);
    await dialog.getByText('跨科差异时先看未动笔的位置', { exact: true }).waitFor({ state: 'hidden' });
    assert.equal(await dialog.getByText('9,007,199,254,740,993', { exact: true }).count(), 0);
    assert.equal(await scopes.count(), 0);
    assert(await focusAt(button('作品研究')));
    await second.click();
    await waitText(rawTwo, scopes);

    canReadResearch = false;
    await page.evaluate(() => window.dispatchEvent(new Event('visibilitychange')));
    await waitText(/当前无法查看这篇作品的研究/);
    assert.equal(await scopes.count(), 0);
    assert.equal(await dialog.getByText(rawTwo, { exact: true }).count(), 0);
    await waitText(title);
    assert(await focusAt(button('作品研究')));
    await page.keyboard.press('Escape');
    await dialog.waitFor({ state: 'hidden' });
    assert(await focusAt(card(primary)));

    canReadResearch = true;
    delayed = true;
    await card(primary).click();
    await button('作品研究').click();
    await summaryStarted;
    await button('关闭').click();
    await dialog.waitFor({ state: 'hidden' });
    await card(alternate).click();
    await waitText('作者未知');
    assert.equal(await dialog.getByText('时间待补').first().evaluate(element => element.tagName), 'SPAN');
    await button('作品研究').click();
    await waitText('还没有研究结果');
    releaseSummary();
    assert.equal(await dialog.getByText(rawTwo, { exact: true }).count(), 0);
    assert.equal(await dialog.getByRole('heading', { name: '原题暂缓' }).count(), 0);
    assert.equal(await dialog.getByRole('region', { name: '研究进度' }).count(), 0);
    assert.equal(await dialog.getByRole('img').count(), 0);
    await enlargeText(true);
    await dialog.getByRole('heading', { level: 2 }).evaluate(element => element.scrollIntoView({ block: 'start' }));
    await assertFits();
    await shot('zoom-200');
    await button('关闭').click();
    await dialog.waitFor({ state: 'hidden' });

    await page.goto(entry + '&note=' + own);
    await dialog.getByRole('heading', { name: '周会复盘', exact: true }).waitFor();
    assert.equal(await button('作品研究').count(), 0);
    await button('关闭').click();
    await page.waitForURL(entry);

    delayed = false;
    off = true;
    await card(primary).click();
    await button('作品研究').click();
    await waitText('研究尚未开放');
    assert.equal(await button('登记研究').count(), 1);
    await button('关闭').click();
    await page.getByLabel('切换领域').click();
    await page.getByRole('button', { name: '表达练习' }).click();
    await page.waitForURL(url => url.searchParams.get('domain_ref') === alternateDomain);
    await page.getByText('没有符合条件的作品').waitFor();
    assert.equal(await dialog.count(), 0);
    assert.equal(await card(primary).count(), 0);
    assert.deepEqual(requests.writes, []);
    assert.deepEqual(errors, []);
    console.log('PASS research mock ' + width + '×' + height, JSON.stringify({
      original: requests.detail.length, summary: requests.brief.length, evidence: requests.evidence.length, writes: 0,
    }));
  } catch (error) {
    console.error(page.url(), errors, requests, (await page.locator('body').innerText()).slice(-750));
    await shot('failure');
    throw error;
  } finally { await page.close(); }
}

const browser = await chromium.launch({ headless: true });
try {
  for (const [width, height] of [[1440, 900], [390, 844]]) await run(browser, width, height);
} finally { await browser.close(); }
