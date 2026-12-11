import assert from 'node:assert/strict';
import { once } from 'node:events';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';
import { commentFixture, detailFixture, domainRef, pickCard, sourcePageFixture, weekPageFixture, whyFacts, workFixtures } from '../../src/pages/opportunity/v2/fixtures.ts';
import { detailJson, dossierCommentsJson, dossierJson, listItemJson, listJson, workRef } from '../../src/pages/corpus/evidence/evidenceFixtures.ts';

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

const detailPick = picks[1];
const evidenceWork = workRef(1);
const evidenceList = '/api/local/work-resources';
const evidenceDetail = `${evidenceList}/${evidenceWork}`;
const evidencePath = `/api/local/opportunity/v2/domains/${domainRef}/problems/${detailPick.problemRef}`;
const detail = {
  ...detailFixture(), problemRef: detailPick.problemRef, problem: detailPick.problem, why: detailPick.why, pick: detailPick,
  readouts: { total: detailPick.total, recentNew: detailPick.recentNew, works: 2, externalAnswers: null },
  history: [{ week: '2026-11-23', weekLabel: '第 48 周', pickRef: 'previous-pick', status: 'withdrawn', reads: null,
    corrections: [{ decisionRef: 'historic-correction', kind: 'marked_wrong', reason: 'recently_done', at: '2026-11-26T01:00:00Z', undone: false }] }],
};
const detailComments = sourcePageFixture([
  commentFixture,
  { ...commentFixture, commentRef: { ...commentFixture.commentRef, commentExternalId: 'platform' },
    text: '合成评论：放学后留一点空白时间，晚些再一起讨论。', timeBasis: 'platform', commentedOn: '2026-12-02', likes: 3 },
  { ...commentFixture, commentRef: { ...commentFixture.commentRef, commentExternalId: 'withdrawn' }, tombstone: true, text: null },
]);
const detailTabs = [
  ['comments', /^评论/], ['works', /^涉及作品/], ['existing', /^已有内容/], ['history', /^历史/],
];

const mime = { html: 'text/html', js: 'text/javascript', css: 'text/css', json: 'application/json', woff2: 'font/woff2', svg: 'image/svg+xml' };
const server = createServer(async (request, response) => {
  const pathname = new URL(request.url, 'http://localhost').pathname;
  const target = pathname.startsWith('/demo/') ? new URL(pathname.slice(6) || 'index.html', demoDist)
    : pathname.startsWith('/ui-assets/') ? new URL(pathname.slice(11), appDist)
      : pathname.startsWith('/fonts/') ? new URL(pathname.slice(1), appDist)
        : ['/opportunity', '/corpus/evidence'].includes(pathname) ? new URL('index.html', appDist) : null;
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
    '/api/local/auth/session': {
      authenticated: true,
      member: { ref: 'synthetic-admin', displayName: '合成管理员', role: 'admin' },
    },
    '/api/local/opportunity/status': { enabled: true },
    '/api/local/opportunity/v2/status': { enabled: true },
    '/api/local/opportunity/v2/domains': {
      domains: [{ domainRef, name: 'ADHD', status: 'active', targetCount: 0, sampleCount: 0 }],
      selectedDomain: domainRef,
    },
    '/api/local/corpus/shell': {
      domains: [{ domainRef, name: 'ADHD', status: 'active', targetCount: 0, sampleCount: 0 }],
      selectedDomain: domainRef, collectionState: '观察中',
    },
    [`/api/local/opportunity/v2/domains/${domainRef}/weeks/current`]: current,
    [`/api/local/opportunity/v2/domains/${domainRef}/weeks/2026-11-30`]: past,
    [evidencePath]: detail,
    [`${evidencePath}/comments`]: detailComments,
    [`${evidencePath}/works`]: sourcePageFixture([{ ...workFixtures[0], workRef: evidenceWork }, workFixtures[1]]),
    '/api/local/content-understanding/latest': {
      contract: 'content-understanding.read.v1', workRef: evidenceWork, analysis: null,
      materialReadiness: { state: 'ready', kind: 'image_text', gaps: [], scopeNote: null },
    },
    [evidenceList]: listJson([listItemJson(1)]),
    [evidenceDetail]: detailJson(1),
    [`${evidenceDetail}/research-dossier`]: dossierJson(1, {
      note: { platformTitle: '合成作品 1', displayTitle: '合成作品 1' },
      bodyText: '合成作品正文：放学后先休息一会儿，再讨论下一步。',
    }),
    [`${evidenceDetail}/research-dossier/comments`]: dossierCommentsJson(0),
    [`${evidenceDetail}/ocr-recognition`]: { runRef: null, workRef: evidenceWork, state: 'unavailable',
      completedImages: 0, totalImages: 0, currentStage: '尚未配置 OCR 模型。', modelLabel: null,
      unavailableReason: '尚未配置 OCR 模型。', batchRef: null, batchRevision: null, cancelRequested: false,
      scope: null, images: [], pendingCount: 0, failureCode: null },
  };
  const weekPath = `/api/local/opportunity/v2/domains/${domainRef}/weeks/current`;
  const claimPath = '/api/local/opportunity/v2/picks/pick-1/claim';
  const operator = { memberRef: 'synthetic-operator', displayName: 'A8 合成运营' };
  let syntheticCommands = false;
  await page.route('**/*', async route => {
    const url = new URL(route.request().url());
    if (url.origin !== origin) return route.abort();
    if (route.request().method() === 'GET' && url.pathname in replies) return route.fulfill({ json: replies[url.pathname] });
    if (syntheticCommands && route.request().method() === 'POST' && url.pathname === claimPath) {
      const { requestRef } = route.request().postDataJSON();
      assert.match(requestRef, /^[a-f0-9-]{36}$/i);
      const pick = { ...current.picks[0], status: 'writing', owner: operator, actions: ['mark_wrong'] };
      replies[weekPath] = { ...current, picks: [pick, ...current.picks.slice(1)] };
      return route.fulfill({ json: { requestRef, outcome: 'applied', code: null, decisionRef: 'a8-claim',
        actor: { type: 'human', ...operator }, pick, backfill: null, shortfall: false, effectiveWeek: null } });
    }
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
    if (label === 'candidate') {
      const table = page.getByRole('table', { name: '近 4 周每周结果' });
      const rows = table.getByRole('row').filter({ has: page.getByRole('rowheader') });
      assert.equal(await rows.count(), 4);
      for (const row of await rows.all()) {
        assert.deepEqual((await row.getByRole('cell').allTextContents()).slice(1), ['—', '—', '—']);
      }
    }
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
  const readouts = page.getByRole('group', { name: /^关键读数/ });
  const decision = page.getByRole('complementary', { name: '选题决策' });
  const capturePart = (locator, name) => locator.screenshot({ path: resolve(output, `${name}.png`), animations: 'disabled' });
  const captureDetail = async label => {
    await readouts.waitFor();
    await page.getByRole('tabpanel', { name: /^评论/ }).getByRole('table').waitFor();
    await page.evaluate(() => document.fonts.ready.then(() => undefined));
    await screenshot(`${label}-detail-1440`);
    await capturePart(readouts, `${label}-detail-readouts`);
    await capturePart(decision, `${label}-detail-decision`);
    for (const [tab, name] of detailTabs) {
      await page.getByRole('tab', { name }).click();
      const panel = page.getByRole('tabpanel', { name });
      await panel.locator('table, .notice, h2, h3, [class*="notice"]').first().waitFor();
      await capturePart(panel, `${label}-detail-${tab}`);
    }
    const method = page.locator('summary').filter({ hasText: '数字怎么算' });
    await method.click();
    await capturePart(method.locator('..'), `${label}-detail-method`);
  };

  await page.goto(`${origin}/demo/`);
  await waitForHome();
  await page.getByRole('list', { name: '本周入选', exact: true }).getByRole('heading', { level: 3 }).nth(3).getByRole('link').click();
  await captureDetail('demo');

  await page.goto(`${origin}/opportunity?domain=${domainRef}&problem=${detailPick.problemRef}`);
  await page.getByRole('heading', { name: detailPick.problem }).waitFor();
  await captureDetail('candidate');
  await page.getByRole('button', { name: /近 30 天新增/ }).click();
  const selected = page.getByRole('tab', { name: '评论', selected: true });
  assert(await selected.evaluate(element => document.activeElement === element));
  await page.keyboard.press('End');
  assert(await page.getByRole('tab', { name: '历史', selected: true }).evaluate(element => document.activeElement === element));
  await page.keyboard.press('Home');
  assert(await selected.evaluate(element => document.activeElement === element));
  await page.getByRole('table', { name: '评论', exact: true }).waitFor();
  const detailMeasurements = [];
  for (const width of [1440, 1280, 1101, 1099, 1024, 720, 390]) {
    await page.setViewportSize({ width, height: 1120 });
    const layout = await decision.evaluate(element => {
      const main = element.closest('main');
      const readoutsGroup = main.querySelector('[aria-label="关键读数"]');
      return {
        viewport: document.documentElement.clientWidth, document: document.documentElement.scrollWidth,
        main: main.clientWidth, mainScroll: main.scrollWidth,
        decisionAbove: element.getBoundingClientRect().top < readoutsGroup.getBoundingClientRect().top,
        position: getComputedStyle(element).position,
      };
    });
    assert(layout.document <= layout.viewport && layout.mainScroll <= layout.main, `Detail overflow at ${width}px: ${JSON.stringify(layout)}`);
    assert.equal(layout.decisionAbove, width < 1100, `Decision placement at ${width}px`);
    assert.equal(layout.position, 'static');
    if (width === 1099) {
      const expand = decision.getByRole('button', { name: '展开依据与角度' });
      const { width: hitWidth, height: hitHeight } = await expand.boundingBox();
      assert(hitWidth >= 24 && hitHeight >= 24, `Decision toggle hit area: ${hitWidth}×${hitHeight}`);
      await expand.click();
      await decision.getByRole('heading', { name: '为什么选它' }).waitFor();
      await decision.getByRole('button', { name: '收起依据' }).click();
    }
    const panelWidths = {};
    for (const [tab, name] of detailTabs.slice(1)) {
      await page.getByRole('tab', { name }).click();
      const panel = page.getByRole('tabpanel', { name });
      await panel.locator('table, h2').first().waitFor();
      panelWidths[tab] = await panel.evaluate(element => {
        const main = element.closest('main');
        return { document: document.documentElement.scrollWidth, mainScroll: main.scrollWidth };
      });
      assert(panelWidths[tab].document <= layout.viewport && panelWidths[tab].mainScroll <= layout.main,
        `Detail ${tab} overflow at ${width}px: ${JSON.stringify(panelWidths[tab])}`);
    }
    detailMeasurements.push({ width, ...layout, panelWidths });
    await page.getByRole('tab', { name: '评论', exact: true }).click();
    await page.getByRole('table', { name: '评论', exact: true }).waitFor();
    await page.locator('main').evaluate(element => { element.scrollTop = 0; window.scrollTo(0, 0); });
    await screenshot(`candidate-detail-width-${width}`);
  }
  await writeFile(resolve(output, 'detail-measurements.json'), `${JSON.stringify(detailMeasurements, null, 2)}\n`);
  console.table(detailMeasurements, ['width', 'viewport', 'document', 'main', 'mainScroll', 'decisionAbove', 'position']);
  await page.getByRole('tab', { name: '涉及作品', exact: true }).click();
  await page.getByRole('link', { name: '打开作品' }).first().click();
  await page.waitForURL(url => url.pathname === '/corpus/evidence' && url.searchParams.get('work') === evidenceWork);
  const drawer = page.locator('aside[data-drawer-open="true"]');
  await drawer.getByRole('tablist', { name: '作品证据详情' }).waitFor();
  await drawer.getByRole('heading', { name: '合成作品 1', level: 3 }).waitFor();
  await screenshot('candidate-detail-narrow-work-drawer');
  syntheticCommands = true;
  await page.setViewportSize({ width: 1440, height: 1120 });
  await page.goto(`${origin}/opportunity?domain=${domainRef}`);
  await waitForHome();
  const firstCard = page.getByRole('list', { name: '本周入选' }).getByRole('article').first();
  const correction = firstCard.getByRole('button', { name: '标记选错' });
  await correction.focus();
  await page.keyboard.press('Enter');
  const dialog = page.getByRole('dialog', { name: '标记选错' });
  await dialog.waitFor();
  assert.equal(await dialog.getByRole('radio').first().evaluate(element => element === document.activeElement), true);
  await page.keyboard.press('Escape');
  await dialog.waitFor({ state: 'detached' });
  assert.equal(await correction.evaluate(element => element === document.activeElement), true);

  const claim = firstCard.getByRole('button', { name: '领取', exact: true });
  await claim.evaluate(element => {
    const card = element.closest('article');
    const result = new Promise(resolve => {
      element.addEventListener('click', () => {
        const dispatch = performance.now();
        const observer = new MutationObserver(() => {
          if (!card.textContent.includes('A8 合成运营')) return;
          observer.disconnect();
          const rendered = performance.now();
          // The first callback precedes paint. The second observes the next frame.
          requestAnimationFrame(() => requestAnimationFrame(() => resolve({
            clickToDomMs: rendered - dispatch, clickToPaintMs: performance.now() - dispatch,
          })));
        });
        observer.observe(card, { childList: true, subtree: true, characterData: true });
      }, { once: true });
    });
    window.a8ClaimTimings = result;
  });
  await claim.click();
  await firstCard.getByText('A8 合成运营').waitFor();
  const interaction = await page.evaluate(() => window.a8ClaimTimings);
  await writeFile(resolve(output, 'a8-interaction.json'), `${JSON.stringify(interaction, null, 2)}\n`);
  console.log('A8 synthetic claim:', interaction);
  await screenshot('candidate-a8-claimed');
  assert.deepEqual(errors, []);
  await writeFile(resolve(output, 'measurements.json'), `${JSON.stringify(measurements, null, 2)}\n`);
  console.table(measurements);
} finally {
  await browser?.close();
  server.close();
}
