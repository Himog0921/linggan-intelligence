// Playwright against a real member router and isolated synthetic records. No route interception.
import assert from 'node:assert/strict';
import { mkdir } from 'node:fs/promises';
import { join } from 'node:path';
import { chromium } from 'playwright';

const { INSIGHTS_TEST_URL: url, INSIGHTS_READER: reader, INSIGHTS_OWNER: owner, INSIGHTS_DOMAIN: domain,
  WEB_APP_PROOF_DIR: out, INSIGHTS_PROFILE: profile } = process.env;
assert.match(url, /^http:\/\/127\.0\.0\.1:\d+$/);
assert.ok(domain && reader && owner && profile && out);
await mkdir(out, { recursive: true });
const browser = await chromium.launch();
const button = (page, name) => page.getByRole('button', { name, exact: true });
const oral = '同一道题，口述和落笔差在哪里？';
const errors = [];
const pages = [];
async function open(cookie, width) {
  const context = await browser.newContext({ locale: 'zh-CN', baseURL: url,
    viewport: { width, height: width === 390 ? 844 : 920 } });
  await context.addCookies([{ name: 'linggan_ops_session', value: cookie.split('=')[1], url, httpOnly: true }]);
  const page = await context.newPage();
  page.setDefaultTimeout(12000);
  pages.push(page);
  page.on('pageerror', e => errors.push(e.message));
  page.on('response', r => {
    const path = new URL(r.url()).pathname;
    if (path.startsWith('/api/insights/')) console.error(r.request().method(), path.replace(/[a-f0-9-]{36}/g, '<id>'), r.status());
  });
  await page.goto('/insights/discovery?domain_ref=' + domain);
  await page.locator('[data-profile="' + profile + '"]').click();
  await button(page.getByRole('dialog'), '查看相关选题').click();
  await button(page, oral).click();
  await page.getByRole('heading', { name: oral, level: 2 }).waitFor();
  return page;
}
async function capture(page, name) {
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
  assert.ok(overflow <= 1, name + ' overflow ' + overflow);
  await page.screenshot({ path: join(out, name + '.png') });
}
async function draft(page) {
  await button(page, '选讲法开写案').click();
  await page.getByRole('button', { name: /^选用讲法《/ }).first().click();
  await button(page, '保存个人组合').waitFor();
}
try {
  const desk = await open(reader, 1440);
  await button(desk, '收藏选题').click();
  await button(desk, '取消收藏选题').waitFor();
  await capture(desk, '01-选题依据');
  await draft(desk);
  const phone = await open(reader, 390);
  await button(phone, '取消收藏选题').waitFor();
  await draft(phone);
  await desk.getByLabel('给定位写批注', {exact:true}).fill('先核对是哪一次作业');
  await phone.getByLabel('给定位写批注', {exact:true}).fill('保留家长原话');
  await phone.getByText('我的组合', {exact: true}).evaluate(el => el.scrollIntoView({ block: 'start' }));
  await capture(phone, '02-手机组合');
  await button(desk, '保存个人组合').click();
  await desk.getByText(/已保存个人组合，版本/).waitFor();
  await button(phone, '保存个人组合').click();
  await phone.getByText(/另一端已保存新版本/).waitFor();
  await phone.getByText('批注 · 先核对是哪一次作业', { exact: true }).waitFor();
  await phone.getByText('批注 · 保留家长原话', { exact: true }).waitFor();
  await phone.getByText('个人组合版本冲突').evaluate(el => el.scrollIntoView({ block: 'start' }));
  await capture(phone, '03-跨端冲突');
  await button(phone, '采用当前已保存版本').click();
  await phone.getByText(/已保存的个人版本/).waitFor();
  await button(desk, '收起个人组合').click();
  await button(desk, '提出判断').click();
  const form = desk.locator('form').filter({ has: button(desk, '提交提议') });
  const fields = { question: '谁在场会改变下一次取样吗？', claim: '先记录观察时段', conditions: '家校反馈不一致',
    sample_range: '同一周的两份作业', alternative: '题目难度不同', discriminator: '同题由不同人观察', next_check: '下一次有全程见证时' };
  for (const [name, value] of Object.entries(fields)) await form.locator('[name="' + name + '"]').fill(value);
  await button(desk, '提交提议').click();
  await desk.getByText(fields.claim, { exact: true }).waitFor();
  assert.equal(await desk.getByText('负责人裁定').count(), 0);
  const review = await open(owner, 1440);
  await button(review, '查看复核').click();
  await button(review, '修正').click();
  const replacement = '记录谁接手、在哪里，保留原观察时段。';
  await review.getByLabel('修正后的判断').fill(replacement);
  await review.getByLabel('裁定理由').fill('辅导人和场所同步变化，无法单独归因。');
  await button(review, '确认修正').click();
  await review.getByRole('heading', { name: replacement }).waitFor();
  await review.getByText('裁定记录').click();
  await review.getByRole('region', { name: '经营复核' }).evaluate(el => el.scrollIntoView({ block: 'start' }));
  await capture(review, '04-负责人裁定');
  await desk.reload();
  await button(desk, '查看复核').click();
  await desk.getByRole('heading', { name: replacement }).waitFor();
  await review.goto('/insights/discovery?domain_ref=' + domain + '&materials=true');
  await button(review, '看完整经历与原声').first().click();
  await review.getByText('从这条原话确认选题').click();
  const task = { reader: '家长', scene: '面对空白练习册', decision: '先保留哪一段口述记录？',
    answer_scope: '只限这一道题', reason: '同一句原话可以支持另一项决定。' };
  const formTask = review.locator('form').filter({ has: button(review, '确认并归题') });
  for (const [name, value] of Object.entries(task)) await formTask.locator('[name="' + name + '"]').fill(value);
  await button(review, '确认并归题').click();
  await review.getByText('打开选题核对依据').click();
  await review.getByRole('heading', { level: 2, name: task.decision }).waitFor();
  await capture(review, '05-原话确认选题');
  await review.setViewportSize({width: 768, height: 960});
  await review.goto('/insights/discovery?domain_ref=' + domain + '&materials=true');
  await button(review, '看完整经历与原声').first().click();
  await review.getByText('从这条原话确认选题').press('Enter');
  await button(review, '归入已有选题').press('Enter');
  const existing = review.getByRole('combobox', { name: '选择已有任务' });
  // SelectField dismisses on ancestor scroll. As in the workbench proof,
  // finish the keyboard focus scroll before opening the menu.
  await existing.focus();
  await existing.scrollIntoViewIfNeeded();
  await review.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  await existing.press('Enter');
  const chooser = review.getByRole('listbox', { name: '选择已有任务' });
  const topicOption = chooser.getByRole('option', { name: oral, exact: true });
  await topicOption.waitFor();
  const index = (await chooser.getByRole('option').allTextContents()).indexOf(oral);
  assert.ok(index > 0);
  await existing.press('Home');
  for (let i = 0; i < index; i++) await existing.press('ArrowDown');
  assert.equal(await existing.getAttribute('aria-activedescendant'), await topicOption.getAttribute('id'));
  await review.keyboard.press('Enter');
  assert.equal(await existing.textContent().then(value => value.includes(oral)), true);
  await formTask.locator('[name="reason"]').fill('家长描述了口述与落笔两次不同的观察。');
  await button(review, '确认并归题').evaluate(el => el.scrollIntoView({block: 'center'}));
  await capture(review, '06-归入已有选题');
  await button(review, '确认并归题').press('Enter');
  await review.getByText('打开选题核对依据').click();
  await review.getByRole('heading', { level: 2, name: oral }).waitFor();
  assert.deepEqual(errors, []);
} catch (e) {
  for (const [i, page] of pages.entries()) {
    console.error('page', i, (await page.locator('body').innerText()).slice(-750));
    await page.screenshot({ path: join(out, 'failed-' + i + '.png') });
  }
  throw e;
} finally {
  await browser.close();
}
