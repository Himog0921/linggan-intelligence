// Opt-in, isolated restored database only. Temporary test sessions are supplied outside the repository.
// Exercises real GETs, one bookmark and one nomination, then undoes both. Does not dispatch collection.
import assert from 'node:assert/strict';
import { mkdir, readFile } from 'node:fs/promises';
import { join } from 'node:path';
import { chromium } from 'playwright';

const { INSIGHTS_TEST_URL: url, INSIGHTS_SESSIONS: sessions, INSIGHTS_VISUAL_DIR: out } = process.env;
if (!/^http:\/\/127\.0\.0\.1:\d+$/.test(url || '') || !sessions || !out) {
  throw new Error('需要隔离服务地址、临时会话目录与截图输出目录');
}
const browser = await chromium.launch({ headless: true });
const timings = new Map();
function measure(request) {
  const path = new URL(request.url()).pathname;
  const group = path === '/api/insights/comment-plans' ? 'comment-plans'
    : path.startsWith('/ops/covers/') ? 'team covers'
      : path.startsWith('/api/insights/discovery/notes/') && path.includes('/images/') ? 'external images'
        : path === '/api/insights/discovery/notes' ? 'feed' : null;
  const elapsed = request.timing().responseEnd;
  if (group && elapsed >= 0) {
    if (!timings.has(group)) timings.set(group, []);
    timings.get(group).push(Math.round(elapsed));
  }
}
async function open(role, width) {
  const context = await browser.newContext({
    baseURL: url, locale: 'zh-CN', viewport: { width, height: width === 390 ? 844 : 980 },
  });
  const token = (await readFile(join(sessions, role + '.token'), 'utf8')).trim();
  await context.addCookies([{ name: 'linggan_ops_session', value: token, url, httpOnly: true }]);
  const page = await context.newPage();
  page.on('requestfinished', measure);
  page.setDefaultTimeout(15000);
  const response = await page.goto('/insights');
  assert.equal(response.status(), 200);
  assert.equal(new URL(page.url()).pathname, '/insights/discovery');
  await page.getByRole('heading', { name: '每日发现' }).waitFor();
  return page;
}
const click = (scope, name) => scope.getByRole('button', { name, exact: true }).click();
const shot = async (page, name) => {
  await page.evaluate(async () => {
    await document.fonts.ready;
    const images = [...document.images].filter(img => img.getBoundingClientRect().top < innerHeight);
    await Promise.allSettled(images.map(img => img.decode()));
  });
  await page.screenshot({ path: join(out, name + '.png') });
};
const request = (page, path, method = 'GET', body) => page.evaluate(async ({ path, method, body }) => {
  const reply = await fetch('/api/insights' + path, {
    method, body: JSON.stringify(body), headers: { Accept: 'application/json', 'Content-Type': 'application/json' },
  });
  return { status: reply.status, json: await reply.json().catch(() => null) };
}, { path, method, body });
const list = async (page, query) => {
  const result = await request(page, '/discovery/notes?' + new URLSearchParams(query));
  assert.equal(result.status, 200);
  return result.json.items;
};
const card = (page, ref) => page.locator('[data-profile="' + ref + '"]');
const closed = page => page.getByRole('dialog').waitFor({ state: 'hidden' });
async function proof() {
  await mkdir(out, { recursive: true });
  const page = await open('operator', 1440);
  const dialog = page.getByRole('dialog');
  const identity = await request(page, '/domains');
  assert.equal(identity.json.admin, false);
  const d = identity.json.selected_domain;
  const peers = { domain_ref: d, source_kind: 'external_material', scope: 'current', featured: 'true' };
  const adminOnly = await request(page, '/comment-plans');
  assert.equal(adminOnly.status, 403);
  const sample = (await list(page, peers)).find(n => !n.bookmarked && !n.request_ref && n.title && n.cover && n.allowed_actions.includes('request_research'));
  assert(sample, '当前运营范围没有可登记且带封面的同行精选样本');
  const own = await list(page, { domain_ref: d, source_kind: 'own_publication', scope: 'current', featured: 'false' });
  const team = own.find(n => n.cover && n.cover_ctr_bps != null) || own[0];
  assert(team, '当前运营范围没有团队发布');
  assert(!team.allowed_actions.includes('request_research'));
  const teamDetail = await request(page, '/discovery/notes/' + team.profile_ref);
  assert.equal(teamDetail.status, 200);
  assert(Object.hasOwn(teamDetail.json, 'previous_cover_ctr_tier'));
  assert.equal(teamDetail.json.cover_ctr_tier, team.cover_ctr_tier);
  const id = sample.profile_ref;
  const path = '/discovery/notes/' + id;
  const other = await open('other', 768);
  const admin = await open('admin', 1440);
  assert.equal((await request(admin, '/domains')).json.admin, true);
  const invalid = await request(admin, '/discovery/notes/not-a-profile');
  assert.equal(invalid.status, 422);
  assert.equal(invalid.json.code, 'invalid_filter');
  assert.equal(invalid.json.retryable, false);
  assert(invalid.json.request_ref && invalid.json.message);
  assert(!JSON.stringify(invalid.json).includes('not-a-profile'));
  const malformed = await admin.request.post('/api/insights/semantic/recompute', {
    headers: { 'Content-Type': 'application/json', Origin: url }, data: '{',
  });
  assert.equal(malformed.status(), 422);
  assert.equal((await malformed.json()).code, 'invalid_filter');
  assert.equal((await request(admin, '/comment-plans?status=failed')).status, 200);
  assert.equal((await request(admin, '/discovery/notes/' + team.profile_ref + '/request-research',
    'POST', { evaluation_ref: team.evaluation_ref })).status, 403);
  console.log('PASS member/admin scope, team research blocked');
  await page.locator('article').first().waitFor();
  await shot(page, '运营-1440-每日发现');
  await click(page, '同行作品');
  await page.getByRole('button', { name: '同行作品', pressed: true }).waitFor();
  await page.getByRole('searchbox').fill(sample.title);
  await page.waitForResponse(r => new URL(r.url()).searchParams.get('q') === sample.title.trim());
  await card(page, id).waitFor();
  await click(page, '清空搜索');
  await page.locator('article').nth(23).scrollIntoViewIfNeeded();
  await page.locator('article').nth(47).scrollIntoViewIfNeeded();
  const third = page.locator('article').nth(50).locator('[data-profile]');
  await third.scrollIntoViewIfNeeded();
  const before = (await third.boundingBox()).y;
  await third.click();
  await dialog.getByText('为什么这样判').waitFor();
  await page.goBack();
  await closed(page);
  assert(Math.abs((await third.boundingBox()).y - before) < 2);
  assert(await third.evaluate(el => el === document.activeElement));
  console.log('PASS title search and third page keyboard focus / scroll anchor');
  await card(page, id).scrollIntoViewIfNeeded();
  await card(page, id).focus();
  await page.keyboard.press('Enter');
  await dialog.getByText('为什么这样判').waitFor();
  await shot(page, '运营-1440-原作');
  assert(await dialog.locator('img').first().evaluate(img => img.naturalWidth > 0), '原作封面读取失败');
  await dialog.getByText('为什么这样判').click();
  await dialog.getByText('评论抽检', { exact: true }).scrollIntoViewIfNeeded();
  await shot(page, '运营-1440-抽检与依据');
  let marked = false;
  let nomination;
  try {
    const markedReply = page.waitForResponse(r => r.request().method() === 'PUT' && r.url().endsWith('/bookmark'));
    await dialog.getByRole('button', { name: /^收藏《/ }).click();
    const receipt = await markedReply;
    marked = receipt.status() === 200;
    assert.equal(marked, true);
    const check = await request(other, path);
    assert(check.status === 404 || (check.status === 200 && !check.json.bookmarked));
    const nominationReply = page.waitForResponse(r => r.request().method() === 'POST' && r.url().endsWith('/request-research'));
    await click(dialog, '登记研究');
    const registered = await nominationReply;
    assert.equal(registered.status(), 202);
    nomination = (await registered.json()).request_ref;
    await dialog.getByText('已登记研究').waitFor();
    await click(dialog, '撤回登记');
    await dialog.getByText('已撤回本人的研究登记').waitFor();
    assert.equal((await request(page, path)).json.request_ref, null);
    nomination = null;
    await page.goBack();
    await closed(page);
    assert(await card(page, id).evaluate(el => el === document.activeElement));
    await click(page, '我的收藏');
    await page.getByRole('button', { name: '我的收藏', pressed: true }).waitFor();
    await page.reload();
    await card(page, id).waitFor();
    const removedReply = page.waitForResponse(r => r.request().method() === 'DELETE' && r.url().endsWith('/bookmark'));
    await card(page, id).locator('..').getByRole('button', { name: /^取消收藏/ }).click();
    assert.equal((await removedReply).status(), 200);
    assert.equal((await request(page, path)).json.bookmarked, false);
    marked = false;
    console.log('PASS bookmark, member isolation, reload, cancel, research request, withdraw, return focus');
  } finally {
    if (nomination) await request(page, '/research-requests/' + nomination, 'DELETE');
    if (marked) await request(page, path + '/bookmark', 'DELETE');
  }
  await click(page, '我的收藏');
  await click(page, '团队表现');
  await click(page, '看全部样本');
  await card(page, team.profile_ref).click();
  await dialog.getByRole('heading', { name: '周会复盘', exact: true }).waitFor();
  assert.equal(await dialog.getByText('登记研究').count(), 0);
  await dialog.getByText('前往运营台账核对').scrollIntoViewIfNeeded();
  await shot(page, '运营-1440-周会复盘');
  await dialog.getByText('前往运营台账核对').click();
  await page.waitForURL('**/ops/publications?**');
  await page.getByRole('button', { name: '查看全部发布记录' }).waitFor();
  console.log('PASS team review and ledger');
  const summaryResponse = admin.waitForResponse(r => new URL(r.url()).pathname === '/api/insights/semantic/summary');
  await click(admin, '数据概览');
  const summary = await (await summaryResponse).json();
  assert.match(summary.high_sampled, /^\d+$/);
  assert(BigInt(summary.high_sampled) <= BigInt(summary.high_comments));
  await admin.getByText('其中样本 ≥ 10', { exact: true }).waitFor();
  await admin.getByText('管理 · 回放与补采').waitFor();
  await shot(admin, '管理员-1440-数据概览');
  await admin.getByText('管理 · 回放与补采').scrollIntoViewIfNeeded();
  await shot(admin, '管理员-1440-回放与补采');
  const dueResponse = admin.waitForResponse(r => new URL(r.url()).pathname === '/api/insights/comment-plans'
    && new URL(r.url()).searchParams.get('due') === 'true');
  await click(admin, '仅看到期');
  const due = await (await dueResponse).json();
  assert(Array.isArray(due.items));
  if (due.items.length) {
    assert(Object.hasOwn(due.items[0], 'title'));
    const plan = admin.getByRole('dialog').locator('details').filter({ hasText: due.items[0].content_public_ref }).first();
    await plan.locator('summary').click();
    await plan.getByText(/作品编号/).waitFor();
    await plan.scrollIntoViewIfNeeded();
    await shot(admin, '管理员-1440-到期计划');
  }
  console.log('PASS admin fixed sample denominator and due-plan lookup', due.items.length);
  await click(admin, '关闭');
  await closed(admin);
  await click(admin, '跨行业灵感');
  await admin.getByRole('button', { name: '跨行业灵感', pressed: true }).waitFor();
  await admin.locator('article').first().getByText(/^.+ · 只借表达$/).waitFor();
  await shot(admin, '管理员-1440-跨行业灵感');
  await click(admin, '团队表现');
  await admin.getByRole('button', { name: '团队表现', pressed: true }).waitFor();
  const complete = admin.locator('article').filter({ hasText: /阅读 [0-9]/ }).filter({ hasText: /(?:封面)?点击 [0-9]/ }).first();
  await complete.locator('[data-profile]').click();
  await admin.getByRole('dialog').getByRole('heading', { name: '周会复盘', exact: true }).scrollIntoViewIfNeeded();
  await shot(admin, '管理员-1440-团队表现');
  await click(admin, '关闭');
  await closed(admin);
  console.log('PASS admin summary, cross-industry references, reported team performance');
  await admin.context().close();
  await other.context().close();
  await page.context().close();
  for (const width of [768, 390]) {
    const narrow = await open('operator', width);
    await narrow.getByRole('link', { name: '洞察', exact: true }).click();
    await narrow.getByRole('heading', { name: '每日发现' }).waitFor();
    await narrow.locator('article').first().waitFor();
    assert(await narrow.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    await shot(narrow, '运营-' + width + '-每日发现');
    await click(narrow, '同行作品');
    await narrow.getByRole('button', { name: '同行作品', pressed: true }).waitFor();
    await card(narrow, id).click();
    await narrow.getByText('为什么这样判').waitFor();
    await shot(narrow, '运营-' + width + '-原作');
    await narrow.keyboard.press('Escape');
    await closed(narrow);
    await click(narrow, '筛选');
    await click(narrow, '平台高评');
    await narrow.getByRole('button', { name: '平台高评', pressed: true }).waitFor();
    await narrow.waitForURL('**external_tier=high_discussion*');
    await narrow.locator('article').first().waitFor();
    await click(narrow, '收起筛选');
    await shot(narrow, '运营-' + width + '-平台高评');
    console.log('PASS width ' + width + ' browsing and filtering');
    await narrow.context().close();
  }
}
try { await proof(); } catch (error) {
  const pages = browser.contexts().flatMap(context => context.pages());
  for (const [index, active] of pages.entries()) {
    if (!active.isClosed()) await active.screenshot({ path: join(out, '失败现场-' + index + '.png') });
  }
  throw error;
} finally {
  for (const [group, samples] of timings) {
    samples.sort((a, b) => a - b);
    const at = percentile => samples[Math.ceil(percentile * samples.length) - 1];
    console.log('Browser timings (ms)', group, { count: samples.length, p50: at(.5), p95: at(.95), max: at(1) });
  }
  await browser.close();
}
