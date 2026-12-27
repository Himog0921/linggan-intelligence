// Build artifacts and actual P10/P11 Axum routes, with the same isolated fixture protocol.
import assert from 'node:assert/strict';
import { createInterface } from 'node:readline';
import { join } from 'node:path';
import { chromium } from 'playwright';

const { INSIGHTS_TEST_URL: url, INSIGHTS_PROFILE: profile, INSIGHTS_DOMAIN: domain,
  INSIGHTS_READER: reader, INSIGHTS_COMPAT_CLIENT: client, WEB_APP_PROOF_DIR: out } = process.env;
assert.match(url, /^http:\/\/127\.0\.0\.1:\d+$/);
assert.ok(profile && domain && reader && out);
assert.ok(['legacy', 'current'].includes(client));
const browser = await chromium.launch({ headless: true });
const commands = createInterface({ input: process.stdin });
const replies = commands[Symbol.asyncIterator]();
async function advance(name) {
  console.log(name);
  assert.equal((await replies.next()).value, 'ready');
}
const context = await browser.newContext({ locale: 'zh-CN', baseURL: url, viewport: { width: 1440, height: 900 } });
try {
  await context.addCookies([{ name: 'linggan_ops_session', value: reader.split('=')[1], url, httpOnly: true }]);
  const page = await context.newPage();
  page.setDefaultTimeout(18000);
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  const dialog = page.getByRole('dialog');
  const button = name => dialog.getByRole('button', { name, exact: true });
  const summary = async () => {
    const response = await page.request.get('/api/insights/discovery/notes/' + profile + '/research');
    assert.equal(response.status(), 200);
    return response.json();
  };
  await page.goto('/insights/discovery?domain_ref=' + domain);
  await page.locator('[data-profile="' + profile + '"]').click();
  await button('作品研究').click();
  await dialog.getByText('原题暂缓', { exact: true }).waitFor();
  await advance('image_missing');
  await advance('supplement');
  await button('刷新研究').click();
  await dialog.getByText(/第一处未动笔/).first().waitFor();
  await button('登记研究').click();
  await dialog.getByText(client === 'legacy' ? '已登记，精研开放后处理' : '已登记研究', { exact: true }).first().waitFor();
  await button('撤回登记').waitFor();
  const activeRead = page.waitForResponse(response => new URL(response.url()).pathname.endsWith('/research') && response.ok());
  await button('刷新研究').click();
  const pending = await (await activeRead).json();
  assert.equal(pending.nomination.status, 'pending');
  if (client === 'legacy') assert.equal(pending.progress.my_request.request_ref, pending.nomination.request_ref);
  else assert.equal(pending.progress, undefined);
  await dialog.getByText('原题暂缓', { exact: true }).waitFor();
  assert.equal(await dialog.getByRole('region', { name: '研究进度' }).count(), 0);
  await advance('withdraw');
  await advance('disable');
  await button('刷新研究').click();
  await dialog.getByText('研究尚未开放').waitFor();
  const disabled = await summary();
  assert.equal(disabled.progress, undefined);
  assert.equal(disabled.nomination.request_ref, pending.nomination.request_ref);
  await dialog.getByRole('button', { name: /^收藏《/ }).click();
  await dialog.getByRole('button', { name: /^取消收藏《/ }).waitFor();
  await button('撤回登记').click();
  await dialog.getByText('已撤回本人的研究登记').waitFor();
  await button('登记研究').waitFor();
  assert.equal((await summary()).nomination, null);
  await page.screenshot({ path: join(out, '12-cross-p10-p11-' + client + '-client.png') });
  assert.deepEqual(errors, []);
  console.error('PASS cross-version real HTTP and browser: ' + client + ' client, research / registration / cancellation / bookmark');
} finally {
  commands.close();
  await browser.close();
}
