import assert from 'node:assert/strict';
import { once } from 'node:events';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';
import { domainRef, pickCard, weekPageFixture, whyFacts } from '../../src/pages/opportunity/v2/fixtures.ts';

const appDist = new URL('../../dist/', import.meta.url);
const demoDist = new URL('../../../../docs/opportunity/v2-demo/dist/', import.meta.url);
const output = resolve(process.env.OPPORTUNITY_V2_VISUAL_DIR ?? '/tmp/opportunity-v2-visual');
const base = weekPageFixture();
const ranks = [1, 2, 4, 5, 6, 7, 8, 9];
const picks = ranks.map((rank, index) => {
  const why = whyFacts(rank);
  why.demand = { total: 52 - index * 5, recentNew: 12 - index };
  const writing = index === 1;
  if (rank === 9) {
    why.backfill = { replacedPickRef: 'replaced', replacedProblem: '合成问题：如何开始一次困难的家庭对话',
      replacedRank: 3, cause: 'marked_wrong', reason: 'other', note: null };
  }
  return pickCard({
    pickRef: `pick-${rank}`, problemRef: `problem-${rank}`, rank, why, backfill: rank === 9,
    problem: ['怎样陪孩子度过写作业前的过渡时间？', '放学回家容易烦躁，家长可以先做什么？',
      '孩子每天忘带东西，怎样一起建立检查习惯？', '做不完的任务应该怎么拆成能开始的小步？',
      '孩子一遇到挫折就放弃，怎么陪他重新尝试？', '晚上的收尾流程怎样安排才能坚持下来？',
      '家里和学校观察到的情况不一样时怎么沟通？', '怎样和孩子商量下一次练习的目标？'][index],
    total: why.demand.total, recentNew: why.demand.recentNew, sampleSmall: index === 6,
    status: writing ? 'writing' : 'awaiting_claim',
    owner: writing ? { memberRef: 'synthetic-member', displayName: '合成运营' } : null,
    draft: writing ? { creationIdeaRef: 'synthetic-idea', creationWorkRef: 'synthetic-work' } : null,
    actions: writing ? ['open_draft', 'mark_wrong'] : ['claim', 'mark_wrong'],
  });
});

const current = weekPageFixture({
  picks, weekStats: { ...base.weekStats, validPicks: 8, claimed: 1, backfills: 1 },
  performance: { ...base.performance, weeks: [
    { week: '2026-11-16', weekLabel: '第 47 周', picked: 8, hit: null, publishedMiss: null, withdrawnUnpublished: null },
    { week: '2026-11-23', weekLabel: '第 48 周', picked: 8, hit: null, publishedMiss: null, withdrawnUnpublished: null },
    { ...base.availableWeeks[1], picked: 8, hit: null, publishedMiss: null, withdrawnUnpublished: null },
    { ...base.performance.weeks[0], picked: 8 },
  ] },
  handled: [{ decisionRef: 'synthetic-event', at: base.week.pickedAt, kind: 'marked_wrong', rank: 3,
    problem: picks.at(-1).why.backfill.replacedProblem, reason: 'other', actor: { type: 'system' },
    backfillProblem: picks.at(-1).problem, undoable: true }],
  queue: [{ problemRef: 'queue-10', problem: '孩子不愿意检查作业时，能从哪里开始？', rank: 10,
    total: 22, recentNew: 3, nextBackfill: true }],
  ineligible: [{ problemRef: 'ineligible-11', problem: '合成问题：如何保持一周的家庭计划', reason: 'cooling_down',
    until: '2026-12-28' }],
  ineligibleTotal: 1,
});
const past = weekPageFixture({
  picks: picks.slice(0, 4), weekStats: { ...base.weekStats, validPicks: 4, claimed: 1 },
  week: { ...base.week, ...base.availableWeeks[1], isCurrent: false, range: { start: '2026-11-30', end: '2026-12-06' } },
});

const mime = { html: 'text/html', js: 'text/javascript', css: 'text/css', json: 'application/json', woff2: 'font/woff2', svg: 'image/svg+xml' };
const server = createServer(async (request, response) => {
  const pathname = new URL(request.url, 'http://localhost').pathname;
  const target = pathname.startsWith('/demo/') ? new URL(pathname.slice(6) || 'index.html', demoDist)
    : pathname.startsWith('/ui-assets/') ? new URL(pathname.slice(11), appDist)
      : pathname.startsWith('/fonts/') ? new URL(pathname.slice(1), appDist)
        : pathname === '/opportunity' ? new URL('index.html', appDist) : null;
  if (!target || ![appDist.href, demoDist.href].some(root => target.href.startsWith(root))) {
    response.writeHead(404).end();
    return;
  }
  try {
    const body = await readFile(fileURLToPath(target));
    response.writeHead(200, { 'Content-Type': mime[target.pathname.split('.').at(-1)] ?? 'application/octet-stream' }).end(body);
  } catch {
    if (!response.headersSent) response.writeHead(404);
    response.end();
  }
});

await mkdir(output, { recursive: true });
server.listen(0, '127.0.0.1');
await once(server, 'listening');
const origin = `http://127.0.0.1:${server.address().port}`;
let browser;
try {
  browser = await chromium.launch();
  const page = await browser.newPage({ viewport: { width: 1440, height: 1120 }, deviceScaleFactor: 1 });
  await page.clock.setFixedTime(new Date('2026-12-07T04:00:00Z'));
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  const replies = {
    '/api/local/opportunity/status': { enabled: true },
    '/api/local/opportunity/v2/status': { enabled: true },
    '/api/local/corpus/shell': {
      domains: [{ domainRef, name: 'ADHD', status: 'active', targetCount: 0, sampleCount: 0 }],
      selectedDomain: domainRef, collectionState: '观察中',
    },
    [`/api/local/opportunity/v2/domains/${domainRef}/weeks/current`]: current,
    [`/api/local/opportunity/v2/domains/${domainRef}/weeks/2026-11-30`]: past,
  };
  await page.route('**/*', async route => {
    const url = new URL(route.request().url());
    if (url.origin !== origin) return route.abort();
    if (url.pathname in replies) return route.fulfill({ json: replies[url.pathname] });
    if (url.pathname.startsWith('/api/')) errors.push(`Unexpected API request: ${url.pathname}`);
    return route.continue();
  });

  const waitForHome = async () => {
    await page.getByRole('heading', { name: '机会首页', exact: true }).waitFor();
    await page.getByRole('list', { name: '本周入选', exact: true }).waitFor();
    await page.evaluate(() => document.fonts.ready.then(() => undefined));
  };
  const screenshot = async name => {
    await page.mouse.move(2, 2);
    await page.screenshot({ path: resolve(output, `${name}.png`), animations: 'disabled' });
  };
  const captureDetails = async label => {
    await page.getByRole('button', { name: '每周明细' }).click();
    await screenshot(`${label}-performance`);
    await page.getByRole('button', { name: '收起每周' }).click();
    const summary = page.locator('summary').filter({ hasText: '没有入选的问题' });
    await summary.click();
    await summary.locator('..').screenshot({ path: resolve(output, `${label}-queue.png`), animations: 'disabled' });
  };
  await page.goto(`${origin}/demo/`);
  await waitForHome();
  await screenshot('demo-1440');
  await captureDetails('demo');
  await page.getByRole('combobox', { name: '周次' }).click();
  await page.getByRole('option', { name: '第 48 周' }).click();
  await screenshot('demo-history');

  await page.goto(`${origin}/opportunity?domain=${domainRef}`);
  await waitForHome();
  const measurements = [];
  for (const width of [1440, 1280, 1024, 720, 390]) {
    await page.setViewportSize({ width, height: 1120 });
    const layout = await page.getByRole('list', { name: '本周入选', exact: true }).evaluate(grid => {
      const main = grid.closest('main');
      return {
        viewport: document.documentElement.clientWidth, document: document.documentElement.scrollWidth,
        main: main.clientWidth, mainScroll: main.scrollWidth,
        columns: getComputedStyle(grid).gridTemplateColumns.split(' ').length,
      };
    });
    measurements.push({ width, ...layout });
    assert(layout.document <= layout.viewport, `Document overflow at ${width}px: ${JSON.stringify(layout)}`);
    assert(layout.mainScroll <= layout.main, `Main overflow at ${width}px: ${JSON.stringify(layout)}`);
    await screenshot(`candidate-${width}`);
  }
  assert.deepEqual([...new Set(measurements.map(value => value.columns))], [4, 3, 2, 1]);
  await page.setViewportSize({ width: 1440, height: 1120 });
  await captureDetails('candidate');
  await page.getByRole('combobox', { name: '周次' }).click();
  await page.getByRole('option', { name: '第 49 周' }).click();
  await page.getByRole('table', { name: '往期入选' }).waitFor();
  await screenshot('candidate-history');
  assert.deepEqual(errors, []);
  await writeFile(resolve(output, 'measurements.json'), `${JSON.stringify(measurements, null, 2)}\n`);
  console.table(measurements);
} finally {
  await browser?.close();
  server.close();
}
