// Rust owns this database and the loopback server. No HTTP interception or test routes.
import assert from 'node:assert/strict';
import { mkdir } from 'node:fs/promises';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { chromium } from 'playwright';

const { INSIGHTS_TEST_URL: url, INSIGHTS_PROFILE: profile, INSIGHTS_DOMAIN: domain,
  INSIGHTS_READER: reader, INSIGHTS_LIMITED: limited, INSIGHTS_OWNER: owner,
  INSIGHTS_EVIDENCE_FIRST: firstRef, INSIGHTS_EVIDENCE_SECOND: secondRef, WEB_APP_PROOF_DIR: out } = process.env;
assert.match(url, /^http:\/\/127\.0\.0\.1:\d+$/);
assert.ok(profile && domain && reader && limited && owner && firstRef && secondRef && out);
await mkdir(out, { recursive: true });
const browser = await chromium.launch({ headless: true });
const commands = createInterface({ input: process.stdin });
const replies = commands[Symbol.asyncIterator]();
async function advance(name) {
  console.log(name);
  assert.equal((await replies.next()).value, 'ready');
}
const button = (scope, name) => scope.getByRole('button', { name, exact: true });
const shot = (page, key) => page.screenshot({ path: join(out, key + '.png') });
const errors = [];
async function open(cookie, width) {
  const context = await browser.newContext({ locale: 'zh-CN', baseURL: url,
    viewport: { width, height: width === 390 ? 844 : 900 } });
  await context.addCookies([{ name: 'linggan_ops_session', value: cookie.split('=')[1], url, httpOnly: true }]);
  const page = await context.newPage();
  page.on('pageerror', error => errors.push(error.message));
  page.setDefaultTimeout(24000);
  page.on('response', response => {
    const path = new URL(response.url()).pathname;
    if (path.startsWith('/api/insights/')) {
      console.error(response.request().method(), path.replace(/[a-f0-9-]{36}/g, '<id>'), response.status());
    }
  });
  const reads = [];
  page.on('request', request => {
    const path = new URL(request.url()).pathname;
    if (path.includes('/research')) reads.push(request.method() + ' ' + path);
  });
  const response = await page.goto('/insights/discovery?domain_ref=' + domain);
  assert.equal(response.status(), 200);
  const card = page.locator('[data-profile="' + profile + '"]');
  await card.click();
  const dialog = page.getByRole('dialog');
  const research = button(dialog, '作品研究');
  await research.waitFor();
  assert.equal(reads.length, 0);
  assert.ok(await research.evaluate(element => element.closest('dialog').querySelector('h2')
    .compareDocumentPosition(element) & Node.DOCUMENT_POSITION_FOLLOWING));
  await button(dialog, '作品研究').click();
  return { page, dialog, reads, card };
}
const math = '沟通前，语文和理科各带哪份作业？';
const oral = '同一道题，口述和落笔差在哪里？';
const first = '理科能跟上，语文补课后还是落后。';
const second = '我家能说出来，写答案却卡住了。';
const check = async (dialog, title, quote) => {
  const detail = dialog.locator('details').filter({ has: dialog.page().getByText(title, { exact: true }) });
  await button(detail, '核对原话').click();
  await dialog.getByText(quote, { exact: true }).waitFor();
  await button(detail, '收起证据').scrollIntoViewIfNeeded();
};
const briefPath = '/api/insights/discovery/notes/' + profile + '/research';
const evidencePath = (ref, revision) => briefPath + '/evidence/' + ref + '?brief_revision=' + revision;
async function brief(page) {
  const response = await page.request.get(briefPath);
  assert.equal(response.status(), 200);
  assert.ok(response.headers()['cache-control']?.split(',').some(value => value.trim() === 'no-store'));
  return response.json();
}
const refresh = dialog => button(dialog, '刷新研究').click();
const progress = dialog => dialog.getByRole('region', { name: '研究进度' });
const progressLabel = (dialog, text) => progress(dialog).getByText(text, { exact: true }).waitFor();

async function proofProgress(page, dialog) {
  const other = await open(owner, 390);
  await other.dialog.getByText('原题暂缓').waitFor();
  const original = await brief(page);
  assert.equal(original.progress, undefined);
  await button(dialog, '登记研究').click();
  await progressLabel(dialog, '已登记，尚未开放新研究。');
  const alpha = await brief(page);
  assert.equal(alpha.progress.my_request.status, 'pending');
  assert.deepEqual(alpha.nomination, { request_ref: alpha.progress.my_request.request_ref, status: 'pending' });
  assert.equal(alpha.brief_revision, original.brief_revision);
  assert.equal((await brief(other.page)).progress, undefined);
  await button(other.dialog, '登记研究').click();
  await progressLabel(other.dialog, '已登记，尚未开放新研究。');
  const beta = await brief(other.page);
  assert.equal(beta.progress.my_request.status, 'pending');
  assert.notEqual(alpha.nomination.request_ref, beta.nomination.request_ref);
  assert.ok(!JSON.stringify(beta).includes(alpha.nomination.request_ref));
  assert.ok(!JSON.stringify(await brief(page)).includes(beta.nomination.request_ref));

  await advance('progress_needs');
  await refresh(dialog);
  await progressLabel(dialog, '原作如何展开 · 等待研究条件 · 封面或原图待补');
  await progressLabel(dialog, '登记还待补齐 · 原作如何展开');
  await dialog.getByText('现有材料不足以预测孩子长大后的变化。').waitFor();
  await progress(dialog).scrollIntoViewIfNeeded();
  await shot(page, '07-progress-waiting-desktop');
  await advance('progress_joined');
  await refresh(dialog);
  await progressLabel(dialog, '原作如何展开 · 暂时无法核对执行进度，可刷新查看');
  await advance('progress_queued');
  await refresh(dialog);
  await progressLabel(dialog, '原作如何展开 · 已排队');
  const queued = await brief(page);
  assert.notEqual(queued.progress.progress_revision, alpha.progress.progress_revision);
  assert.equal(queued.brief_revision, original.brief_revision);
  assert.equal((await page.request.get(evidencePath(firstRef, original.brief_revision))).status(), 200);

  await advance('progress_running');
  await refresh(other.dialog);
  await progressLabel(other.dialog, '原作如何展开 · 正在研究');
  await progress(other.dialog).scrollIntoViewIfNeeded();
  assert.ok(await other.dialog.evaluate(el => el.scrollWidth <= el.clientWidth));
  await shot(other.page, '08-progress-running-mobile');
  await advance('progress_failed');
  await refresh(dialog);
  await progressLabel(dialog, '原作如何展开 · 这次研究未完成');
  assert.ok(!JSON.stringify(await brief(page)).includes('synthetic_failure_private_detail'));
  await dialog.getByText('现有材料不足以预测孩子长大后的变化。').waitFor();
  await progress(dialog).scrollIntoViewIfNeeded();
  await shot(page, '09-progress-failed-desktop');

  // Change the real browser session on the same mounted drawer and trigger the normal focus recheck.
  const switched = await open(reader, 1440);
  await progressLabel(switched.dialog, '原作如何展开 · 这次研究未完成');
  await switched.page.context().addCookies([{ name: 'linggan_ops_session', value: limited.split('=')[1], url, httpOnly: true }]);
  await switched.page.evaluate(() => window.dispatchEvent(new Event('visibilitychange')));
  // Member changes remount the writing context. The previous member's expanded
  // research must disappear before the new member explicitly opens it again.
  const collapsed = switched.dialog.getByRole('button', { name: '作品研究', exact: true, expanded: false });
  await collapsed.waitFor();
  assert.equal(await progress(switched.dialog).count(), 0);
  assert.equal(await switched.dialog.getByText(math).count(), 0);
  await collapsed.click();
  await switched.dialog.getByText(/当前无法查看这篇作品的研究/).waitFor();
  assert.equal(await progress(switched.dialog).count(), 0);
  assert.equal(await switched.dialog.getByText(math).count(), 0);
  await switched.page.context().close();

  await button(dialog, '撤回登记').click();
  await progressLabel(dialog, '已撤回你的登记。');
  assert.equal((await brief(page)).nomination, null);
  assert.equal((await brief(other.page)).nomination.request_ref, beta.nomination.request_ref);
  await advance('progress_complete');
  await refresh(other.dialog);
  await progressLabel(other.dialog, '本次登记已完成。');
  await button(other.dialog, '登记研究').waitFor();
  assert.equal(await button(other.dialog, '撤回登记').count(), 0);
  const complete = await brief(other.page);
  assert.equal(complete.nomination, null);
  assert.equal(complete.progress.my_request.request_ref, beta.nomination.request_ref);
  assert.equal(complete.brief_revision, original.brief_revision);
  await progress(other.dialog).scrollIntoViewIfNeeded();
  await shot(other.page, '10-progress-fulfilled-mobile');
  await other.page.context().close();
  await page.bringToFront();
}

async function checkReaderMaterial(page, dialog) {
  const toggle = button(dialog, '读者补充材料');
  await toggle.click();
  const area = dialog.getByRole('region', { name: '这篇作品的读者材料' });
  const row = area.getByRole('article').filter({ hasText: first });
  await button(row, '看完整经历与原声').click();
  await area.getByRole('heading', { name: '完整经历与原声' }).waitFor();
  await button(row, '收藏原话').click();
  await area.getByText('已收入本人材料收藏。', { exact: true }).waitFor();
  const response = await page.request.get('/api/insights/materials?bookmarked=true');
  assert.equal(response.status(), 200);
  const { items } = await response.json();
  assert.equal(items.length, 1);
  assert.equal(items[0].quotes[0].quote, first);
  assert.equal(items[0].uses[0].decision, math);
  await shot(page, 'p12-reader-bookmark');
  await toggle.click();
}

async function proof() {
  const { page, dialog, reads, card } = await open(reader, 1440);
  await dialog.getByText('原题暂缓', { exact: true }).waitFor();
  assert.equal(reads.length, 1);
  await check(dialog, math, first);
  await dialog.getByText(first, { exact: true }).evaluate(element => {
    const range = document.createRange();
    range.selectNodeContents(element);
    const selection = window.getSelection();
    selection.removeAllRanges();
    selection.addRange(range);
  });
  await page.keyboard.press('ControlOrMeta+c');
  await page.evaluate(() => window.getSelection()?.removeAllRanges());
  assert.equal(reads.length, 2);
  await shot(page, '01-desktop');
  await page.keyboard.press('Escape');
  await dialog.getByText(first, { exact: true }).waitFor({ state: 'detached' });
  await check(dialog, oral, second);
  await button(dialog, '收起证据').click();
  await checkReaderMaterial(page, dialog);
  const mobile = await open(reader, 390);
  await check(mobile.dialog, oral, second);
  assert.ok(await mobile.dialog.evaluate(el => el.scrollWidth <= el.clientWidth));
  await shot(mobile.page, '02-narrow');
  await mobile.page.close();
  const restricted = await open(limited, 1440);
  await restricted.dialog.getByText(/当前无法查看这篇作品的研究/).waitFor();
  assert.equal(await restricted.dialog.getByText(math).count(), 0);
  await restricted.page.close();
  await page.bringToFront();
  const imageClaim = dialog.getByText('竖版原图从左上到右下逐渐变亮。', { exact: true });
  await button(imageClaim.locator('..'), '核对依据').click();
  const original = dialog.getByRole('img', { name: '来源原图第 1 张' });
  await original.scrollIntoViewIfNeeded();
  await original.evaluate(el => el.decode());
  assert.equal(await original.evaluate(el => el.naturalWidth), 300);
  await shot(page, '05-image');
  await advance('image_missing');
  await button(dialog, '刷新研究').click();
  await imageClaim.waitFor({ state: 'detached' });
  await dialog.getByText(oral, { exact: true }).waitFor();
  await shot(page, '06-missing');
  const older = await brief(page);
  await advance('supplement');
  await button(dialog, '刷新研究').click();
  await dialog.getByText(/第一处未动笔/).first().waitFor();
  await dialog.getByText(oral, { exact: true }).waitFor();
  await shot(page, '03-supplement');
  assert.equal((await page.request.get(evidencePath(firstRef, older.brief_revision))).status(), 409);
  await proofProgress(page, dialog);
  const beforeWithdrawal = await brief(page);
  await advance('withdraw');
  const bookmarks = await page.request.get('/api/insights/materials?bookmarked=true');
  assert.deepEqual((await bookmarks.json()).items, []);
  assert.equal((await page.request.get(evidencePath(firstRef, beforeWithdrawal.brief_revision))).status(), 404);
  assert.equal((await page.request.get(evidencePath(secondRef, beforeWithdrawal.brief_revision))).status(), 409);
  await button(dialog, '刷新研究').click();
  // Both the initial and revised suggestions can have the same title until refresh.
  const withdrawnTitles = dialog.getByText(math, { exact: true });
  await withdrawnTitles.first().waitFor({ state: 'detached' });
  assert.equal(await withdrawnTitles.count(), 0);
  await check(dialog, oral, second);
  assert.ok(!(await dialog.innerText()).includes('未动笔'));
  await shot(page, '04-withdraw');
  await advance('expression');
  await refresh(dialog);
  await dialog.getByText('仅供表达参考').waitFor();
  await button(dialog, '只借表达').waitFor();
  assert.equal(await button(dialog, '整篇加入待用').count(), 0);
  assert.equal(await button(dialog, '查看相关选题').count(), 0);
  await dialog.getByRole('heading', { name: '表达可以借什么' }).waitFor();
  assert.equal(await dialog.getByRole('heading', { name: '一句话判断' }).count(), 0);
  assert.equal(await dialog.getByText(oral, { exact: true }).count(), 0);
  await shot(page, '11-expression-only');
  await advance('disable');
  await button(dialog, '刷新研究').click();
  await dialog.getByText('研究尚未开放').waitFor();
  assert.equal((await brief(page)).progress, undefined);
  await dialog.getByRole('button', { name: /^收藏《/ }).click();
  await dialog.getByRole('button', { name: /^取消收藏《/ }).waitFor();
  await button(dialog, '登记研究').click();
  await button(dialog, '撤回登记').waitFor();
  const disabled = await brief(page);
  assert.equal(disabled.progress, undefined);
  assert.equal(disabled.nomination.status, 'pending');
  await button(dialog, '撤回登记').click();
  await dialog.getByText('已撤回本人的研究登记').waitFor();
  await button(dialog, '关闭').click();
  await card.waitFor();
  await page.waitForFunction(id => document.activeElement?.getAttribute('data-profile') === id, profile);
  await page.getByRole('button', { name: /^取消收藏《/ }).click();
  await page.getByRole('button', { name: /^收藏《/ }).waitFor();
  assert.deepEqual(errors, []);
  console.error('PASS: PostgreSQL → HTTP → React, desktop/mobile, member progress, shared queue controls, scope, supplement, withdrawal, disable and cancellation');
}
try {
  await proof();
} catch (error) {
  for (const [index, context] of browser.contexts().entries()) {
    const page = context.pages()[0];
    if (!page) continue;
    console.error((await page.locator('body').innerText()).slice(-1250));
    await shot(page, 'failure-' + index);
  }
  throw error;
} finally {
  commands.close();
  await browser.close();
}
