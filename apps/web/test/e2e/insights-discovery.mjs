// F25 browser interactions against deterministic synthetic responses. No application server or real account.
import { strict as assert } from 'node:assert';
import { mkdir } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';

const dist = fileURLToPath(new URL('../../dist/', import.meta.url));
const out = process.env.INSIGHTS_VISUAL_DIR;
if (out) await mkdir(out, { recursive: true });
const domains = [{ domain_ref: 'one', name: '亲子教育' }, { domain_ref: 'two', name: '健康生活' }];
const at = '2026-12-08T05:32:10Z';
const titles = ['低赞高评，家长最担心的开学难题是什么？', '明明提前复习了，为什么还是记不住', '孩子上课容易走神，我试了这三个办法',
  '七天阅读记录，终于找到适合自己的节奏', '阅读清单与每日计划的复盘方法', '把提问交给孩子，试试这次不抢答'];
const covers = ['#F6E4C5', '#DBE8EB', '#EEE4F5', '#F9DEC4', '#E0EBD8', '#F4DDDF'];
function cover(index) {
  const rows = titles[index % titles.length].match(/.{1,8}/gu);
  return '<svg xmlns="http://www.w3.org/2000/svg" width="420" height="560" viewBox="0 0 420 560">' +
    '<rect width="420" height="560" fill="' + covers[index % covers.length] + '"/>' +
    '<g fill="#283442" font-family="sans-serif"><text x="36" y="64" font-size="21">构造样本  /  ' + String(index + 1).padStart(2, '0') + '</text>' +
    rows.map((row, i) => '<text x="36" y="' + (185 + i * 61) + '" font-weight="bold" font-size="41">' + row + '</text>').join('') +
    '<path d="M36 430h340M36 451h230" stroke="#283442" stroke-width="3"/></g></svg>';
}
const toggle = (scope, title) => scope.getByRole('button', { name: title, exact: true }).click();
async function run(browser, width) {
  const page = await browser.newPage({ viewport: { width, height: width === 390 ? 844 : 980 }, locale: 'zh-CN' });
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  page.setDefaultTimeout(6500);
  let expiredVersion = false, secondDomain = true, dueRead = false;
  let admin = false, offline = false, revised = false, permission = true, expired = false, requested = false;
  const saved = { member: new Set(), other: new Set() };
  let member = 'member';
  const shot = async name => { if (out) await page.screenshot({ path: out + '/mock-' + width + '-' + name + '.png' }); };
  function note(index) {
    const ref = 'p' + index;
    const marked = saved[member].has(ref);
    const common = { profile_ref: ref, domain_ref: index === 5 ? 'two' : 'one', domain_name: index === 5 ? '健康生活' : '亲子教育',
      domains: [domains[index === 5 ? 1 : 0]], title: (index === 9 ? '超长标题'.repeat(15) : titles[index % titles.length]) + ' ' + (index + 1),
      cover: index === 7 ? null : '/mock/image/' + index, event_at: at, event_kind: 'first_seen', published_at: index === 8 ? null : at,
      bookmarked: marked, evaluation_ref: revised ? 'b' : 'a', rule_version: '1', body: '原文阅读测试。'.repeat(80),
      images: ['/mock/image/' + index, '/mock/image/' + (index + 1)] };
    if (index === 3) return { ...common, source_kind: 'own_publication', view_count: '9138', cover_ctr_bps: 1740,
      own_perf_tier: 'read_qualified', cover_ctr_tier: 'cover_weak', maturity_state: 'mature', published_business_date: '2026-12-01',
      due_date: '2026-12-08', views_as_of: at, ctr_as_of: at, diagnosis: 'read_hit_weak_cover', allowed_actions: ['bookmark', 'publication'],
      publication_url: '/ops/publications?domain=one&publication_ref=pub' };
    const changed = revised && !index;
    const regular = index === 6;
    return { ...common, source_kind: 'external_material', author_name: '示例作者', like_count: regular ? '0' : '50',
      collect_count: '0', comment_count: regular ? '0' : '100', external_tier: regular ? 'regular_sample' : changed ? 'hook_induced' : 'high_discussion',
      previous_tier: changed ? 'high_discussion' : null, sampled_comment_count: regular ? '0' : changed ? '100' : '30',
      hook_matched_count: regular ? '0' : changed ? '52' : '4', hook_ratio_bps: regular ? null : changed ? 5200 : 1333,
      sample_as_of: at, hook_check_state: regular ? 'NOT_APPLICABLE' : changed ? 'CHECKED_HOOK_INDUCED' : 'CHECKED_CLEAN',
      plan: { status: changed ? 'satisfied' : 'scheduled', target_new_count: '70', first_collected_count: changed ? '70' : null },
      allowed_actions: ['bookmark', requested ? 'cancel_research' : 'request_research'], request_ref: requested ? 'r1' : null,
      channel_a_eligible: !changed && !regular, channel_b_eligible: !regular };
  }
  await page.route('**/*', async route => {
    const req = route.request();
    const url = new URL(req.url());
    const path = url.pathname;
    const args = url.searchParams;
    const json = (body, status = 200) => route.fulfill({ status, json: body });
    if (path === '/insights/discovery') return route.fulfill({ path: dist + 'index.html' });
    if (path.startsWith('/ui-assets/')) return route.fulfill({ path: dist + path.slice('/ui-assets/'.length) });
    if (path.startsWith('/mock/image/')) return route.fulfill({ body: cover(Number(path.split('/').pop())), contentType: 'image/svg+xml' });
    if (path === '/api/local/auth/session') return json({ member: { ref: member, role: admin ? 'admin' : 'operator' } });
    if (path === '/api/insights/materials') return json({ items: [], next_cursor: null, coverage: null });
    if (path === '/api/insights/domains') return json({ domains: secondDomain ? domains : [domains[0]], selected_domain: 'one', admin });
    if (path === '/api/insights/comment-plans') {
      assert(admin);
      dueRead = args.get('due') === 'true';
      return json({ items: [{ plan_ref: 'a', content_public_ref: 'work', status: 'blocked', title: '等待补采的作品',
        trigger_kind: 'low_sample', blocked_reason: 'station_busy', due_at: at, target_new_count: '70', first_collected_count: '2',
        collection_run_ref: 'run', attempts: [{ receipt_refs: ['receipt'], accepted_count: '7', submitted_count: '9',
          first_collected_count: '2', duplicate_count: '5', newly_published_count: '0', unknown_time_count: '2', started_at: at }] }] });
    }
    if (path === '/api/insights/discovery/notes' || path === '/api/insights/semantic/summary') {
      let items = Array.from({ length: 74 }, (_, i) => note(i));
      if (!secondDomain) items = items.filter(n => n.domain_ref === 'one');
      if (args.get('featured') === 'true') items = items.filter(n => !['hook_induced','regular_sample'].includes(n.external_tier));
      if (args.get('cross_industry') === 'true') items = items.filter(n => n.domain_ref !== args.get('domain_ref'));
      if (args.get('scope') === 'current') items = items.filter(n => n.domain_ref === args.get('domain_ref'));
      if (args.get('source_kind') !== 'all') items = items.filter(n => n.source_kind === args.get('source_kind'));
      if (args.get('bookmarked') === 'true') items = items.filter(n => n.bookmarked);
      if (args.get('q')) items = items.filter(n => n.title.includes(args.get('q')));
      if (args.get('external_tier')) items = items.filter(n => args.get('external_tier').split(',').includes(n.external_tier));
      if (path.endsWith('summary')) {
        const own = items.filter(n => n.source_kind === 'own_publication').length;
        return json({ as_of: at, total: String(items.length), own_count: String(own), external_count: String(items.length - own),
          external_tier: { high_discussion: String(items.filter(n => n.external_tier === 'high_discussion').length) },
          cover_ctr_tier: { cover_weak: String(own) }, own_perf_tier: { read_qualified: String(own) },
          high_comments: '10', high_sampled: '6', checked: '4', mature: String(own), both_filled: String(own),
          admin: admin ? { pending: '1', failed: '0', overdue_by_reason: { station_busy: '1' } } : null });
      }
      if (args.has('cursor') && expired) return json({ code: 'expired' }, 409);
      const start = Number(args.get('cursor') ?? 0);
      const end = start + 24;
      return json({ items: items.slice(start, end), as_of: at, next_cursor: end < items.length ? String(end) : null,
        has_more: end < items.length, building: false });
    }
    if (path.endsWith('/bookmark')) {
      if (offline) return route.abort('failed');
      const ref = path.split('/').at(-2);
      const desired = req.method() === 'PUT';
      if (desired) saved[member].add(ref);
      else saved[member].delete(ref);
      return json({ bookmarked: desired });
    }
    if (path.endsWith('/request-research')) {
      assert.equal(req.method(), 'POST');
      if (expiredVersion) return json({ code: 'stale' }, 409);
      assert.equal(req.postDataJSON().evaluation_ref, revised ? 'b' : 'a');
      requested = true;
      return json({ request_ref: 'r1' }, 202);
    }
    if (path.endsWith('/research-requests/r1')) {
      assert.equal(req.method(), 'DELETE');
      requested = false;
      return json({ status: 'cancelled' });
    }
    if (path.startsWith('/api/insights/discovery/notes/p')) return permission ?
      json(note(Number(path.split('/').pop().slice(1)))) : json({ code: 'hidden' }, 404);
    errors.push(path);
    return route.abort();
  });
  try {
    await page.goto('http://localhost/insights/discovery');
    const dialog = page.getByRole('dialog');
    const card = i => page.locator('[data-profile="p' + i + '"]');
    const save = i => card(i).locator('..').getByRole('button', { name: /^(取消)?收藏《/ });
    await card(0).waitFor();
    await page.evaluate(() => document.fonts.ready);
    assert.equal(await page.getByRole('link', { name: '洞察' }).getAttribute('aria-current'), 'page');
    assert.equal(await page.getByRole('link', { name: '采集' }).count(), 0);
    assert.equal(await page.locator('article').first().evaluate(el => getComputedStyle(el.parentElement).gridTemplateColumns.split(' ').length), width === 390 ? 2 : width === 768 ? 3 : 5);
    assert(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    await shot('feed');
    await toggle(page, '发现时段');
    await page.getByLabel('开始日期').fill('2026-12-01');
    await page.waitForURL('**from=2026-12-01*');
    await page.getByLabel('结束日期').fill('2026-12-07');
    await page.waitForURL('**to=2026-12-08*');
    await toggle(page, '收起时段');
    await toggle(page, '清空条件');
    await toggle(page, '同行作品');
    await card(3).waitFor({ state: 'hidden' });
    await card(0).focus();
    await page.keyboard.press('Enter');
    await dialog.getByText('展开原文').waitFor();
    await shot('reading');
    await toggle(dialog, '下一张');
    await dialog.getByText('2 / 2').waitFor();
    await toggle(dialog, '展开原文');
    await dialog.getByText('为什么这样判').click();
    await dialog.getByText(/已检查 30 条/).waitFor();
    await toggle(dialog, '登记研究');
    await dialog.getByText('已登记研究').waitFor();
    await toggle(dialog, '撤回登记');
    await dialog.getByText(/已撤回本人的研究登记/).waitFor();
    revised = true;
    await page.evaluate(() => window.dispatchEvent(new Event('visibilitychange')));
    await dialog.getByText(/判定已从/).waitFor();
    assert.equal(await dialog.getByText('2 / 2').count(), 1);
    assert(await dialog.getByRole('button', { name: '收起原文' }).isVisible());
    assert(await dialog.getByText(/已检查 100 条/).isVisible());
    expiredVersion = true;
    await toggle(dialog, '登记研究');
    await dialog.getByText('刷新核对').waitFor();
    assert(await dialog.getByRole('button', { name: '登记研究', exact: true }).isDisabled());
    expiredVersion = false;
    await toggle(dialog, '刷新核对');
    await dialog.getByText('刷新核对').waitFor({ state: 'hidden' });
    assert(await dialog.getByRole('button', { name: '登记研究', exact: true }).isEnabled());
    await page.keyboard.press('Escape');
    await dialog.waitFor({ state: 'hidden' });
    assert(await card(0).evaluate(el => el === document.activeElement));
    await page.evaluate(() => window.dispatchEvent(new Event('focus')));
    await page.getByText(/有新作品或判定更新/).waitFor();
    assert(await card(0).isVisible());
    await page.getByText(/有新作品或判定更新/).click();
    await card(0).waitFor({ state: 'hidden' });
    await card(1).waitFor();
    assert.equal(await page.getByText(/有新作品或判定更新/).count(), 0);
    await toggle(page, '团队表现');
    await card(3).click();
    await dialog.getByText('阅读达标·建议换封').waitFor();
    assert.equal(await dialog.getByText('登记研究').count(), 0);
    assert.match(await dialog.getByRole('link').getAttribute('href'), /publication_ref=pub/);
    await page.goBack();
    await toggle(page, '跨行业灵感');
    await card(5).waitFor();
    assert.equal(await page.locator('article').count(), 1);
    await toggle(page, '全部发现');
    await toggle(page, '看全部样本');
    await card(6).waitFor();
    await page.getByRole('searchbox').fill('无匹配');
    await page.getByText('没有符合条件的作品').waitFor();
    await toggle(page, '清空条件，看全部样本');
    await card(6).waitFor();
    await toggle(page, '筛选');
    await toggle(page, '普通样本');
    await card(1).waitFor({ state: 'hidden' });
    await card(6).waitFor();
    assert.equal(await page.locator('article').count(), 1);
    const legacyBasis = card(6).locator('..').getByRole('button', { name: '普通样本，查看判定依据', exact: true });
    await legacyBasis.focus();
    await page.keyboard.press('Enter');
    const basis = dialog.getByRole('region', { name: '为什么入选' });
    await basis.getByText('三项指标已知，前序类别均未命中。 规则版本 1', { exact: true }).waitFor();
    assert(await basis.evaluate(el => el === document.activeElement));
    await shot('legacy-basis');
    await page.keyboard.press('Escape');
    await dialog.waitFor({ state: 'hidden' });
    assert(await legacyBasis.evaluate(el => el === document.activeElement));
    await toggle(page, '清空条件');
    await toggle(page, '收起筛选');
    await card(0).waitFor();
    offline = true;
    await save(0).click();
    await page.getByText('重试收藏操作').waitFor();
    assert.equal(await save(0).getAttribute('aria-pressed'), 'false');
    offline = false;
    await toggle(page, '重试收藏操作');
    await page.locator('article button[aria-pressed=true][aria-busy=false]').waitFor();
    assert(saved.member.has('p0'));
    expired = true;
    await card(23).scrollIntoViewIfNeeded();
    await page.getByText('保留条件刷新首屏').waitFor();
    expired = false;
    await toggle(page, '保留条件刷新首屏');
    await card(23).scrollIntoViewIfNeeded();
    await card(47).scrollIntoViewIfNeeded();
    await card(51).scrollIntoViewIfNeeded();
    const before = (await card(51).boundingBox()).y;
    await card(51).click();
    await dialog.getByRole('button', { name: /^收藏《/ }).click();
    await dialog.locator('[aria-pressed=true][aria-busy=false]').waitFor();
    await page.goBack();
    await dialog.waitFor({ state: 'hidden' });
    assert(Math.abs((await card(51).boundingBox()).y - before) < 2);
    await toggle(page, '我的收藏');
    await card(1).waitFor({ state: 'hidden' });
    await card(51).waitFor();
    await page.reload();
    await card(51).waitFor();
    assert.equal(await page.locator('article').count(), 2);
    await save(51).click();
    await card(51).waitFor({ state: 'hidden' });
    await page.waitForFunction(() => document.activeElement?.getAttribute('data-profile') === 'p0');
    member = 'other';
    await page.reload();
    await page.getByText('当前范围没有收藏').waitFor();
    await toggle(page, '我的收藏');
    await toggle(page, '数据概览');
    await dialog.getByText('外部评论与研究').waitFor();
    assert.equal(await dialog.getByText(/管理 · 回放/).count(), 0);
    await dialog.getByText(/达到抽检条件的作品占比 60.00%/).waitFor();
    await toggle(dialog, '切换到全部样本');
    await dialog.getByText(/当前范围 · 全部样本/).waitFor();
    await toggle(dialog, '返回原筛选');
    await dialog.getByText(/当前范围与筛选 · 只看精选/).waitFor();
    await toggle(page, '关闭');
    await dialog.waitFor({ state: 'hidden' });
    admin = true;
    await page.reload();
    await toggle(page, '数据概览');
    await dialog.getByText(/管理 · 回放/).waitFor();
    await shot('summary');
    await dialog.getByText('全部领域 · 逾期一天以上的原因').click();
    await dialog.getByText('工位忙碌 · 1 个计划').waitFor();
    await toggle(dialog, '仅看到期');
    await dialog.getByText(/等待补采的作品/).click();
    assert(dueRead);
    await dialog.getByText(/回执编号 receipt/).waitFor();
    assert.match(await dialog.getByRole('link', { name: '前往采集任务' }).getAttribute('href'), /run=run&domain=one/);
    await toggle(dialog, '关闭');
    await dialog.waitFor({ state: 'hidden' });
    await card(5).waitFor();
    secondDomain = false;
    await page.evaluate(() => window.dispatchEvent(new Event('visibilitychange')));
    await card(5).waitFor({ state: 'hidden' });
    await card(1).waitFor();
    assert.equal(await card(5).count(), 0);
    permission = false;
    await card(1).click();
    await page.getByText(/当前访问权限已经变化/).waitFor();
    assert.equal(await page.locator('article').count(), 0);
    permission = true;
    await toggle(page, '刷新当前范围');
    await card(1).waitFor();
    assert.equal(await card(5).count(), 0);
    assert.deepEqual(errors, []);
    console.log('PASS mock ' + width);
  } catch (error) {
    console.error(page.url(), errors, (await page.locator('body').innerText()).slice(0, 500));
    await shot('failure');
    throw error;
  } finally { await page.close(); }
}

const browser = await chromium.launch({ headless: true });
try {
  for (const width of [1440, 768, 390]) await run(browser, width);
} finally { await browser.close(); }
