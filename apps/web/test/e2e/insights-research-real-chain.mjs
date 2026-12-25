// Rust owns this database and the loopback server. No HTTP interception or test routes.
import assert from 'node:assert/strict';
import { mkdir } from 'node:fs/promises';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { chromium } from 'playwright';

const { INSIGHTS_TEST_URL: url, INSIGHTS_PROFILE: profile, INSIGHTS_DOMAIN: domain,
  INSIGHTS_READER: reader, INSIGHTS_LIMITED: limited, WEB_APP_PROOF_DIR: out } = process.env;
assert.match(url, /^http:\/\/127\.0\.0\.1:\d+$/);
assert.ok(profile && domain && reader && limited && out);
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
  await button(dialog, '作品研究').waitFor();
  assert.equal(reads.length, 0);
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
async function proof() {
  const { page, dialog, reads, card } = await open(reader, 1440);
  await dialog.getByText('原题暂缓', { exact: true }).waitFor();
  assert.equal(reads.length, 1);
  await check(dialog, math, first);
  assert.equal(reads.length, 2);
  await shot(page, '01-desktop');
  await page.keyboard.press('Escape');
  await dialog.getByText(first, { exact: true }).waitFor({ state: 'detached' });
  await check(dialog, oral, second);
  await button(dialog, '收起证据').click();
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
  await advance('supplement');
  await button(dialog, '刷新研究').click();
  await dialog.getByText(/第一处未动笔/).first().waitFor();
  await dialog.getByText(oral, { exact: true }).waitFor();
  await shot(page, '03-supplement');
  await advance('withdraw');
  await button(dialog, '刷新研究').click();
  await dialog.getByText(math, { exact: true }).waitFor({ state: 'detached' });
  await check(dialog, oral, second);
  assert.ok(!(await dialog.innerText()).includes('未动笔'));
  await shot(page, '04-withdraw');
  await advance('disable');
  await button(dialog, '刷新研究').click();
  await dialog.getByText('研究尚未开放').waitFor();
  await dialog.getByRole('button', { name: /^收藏《/ }).click();
  await dialog.getByRole('button', { name: /^取消收藏《/ }).waitFor();
  await button(dialog, '登记研究').click();
  await button(dialog, '撤回登记').click();
  await dialog.getByText('已撤回本人的研究登记').waitFor();
  await button(dialog, '关闭').click();
  await card.waitFor();
  await page.getByRole('button', { name: /^取消收藏《/ }).click();
  await page.getByRole('button', { name: /^收藏《/ }).waitFor();
  assert.deepEqual(errors, []);
  console.error('PASS: PostgreSQL → HTTP → React, desktop/mobile, scope, supplement, withdrawal, disable and cancellation');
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
