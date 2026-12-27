#!/usr/bin/env node
// Canonical Axum + disposable PostgreSQL proof. This script refuses the two current-data hosts.
const assert = require('node:assert/strict');
const fs = require('node:fs/promises');
const path = require('node:path');
const { randomUUID } = require('node:crypto');
const { createRequire } = require('node:module');
const { chromium } = createRequire(path.resolve(__dirname, '../apps/web/package.json'))('playwright');

async function main() {
  const directory = process.env.COLLECTION_PROOF_DIR;
  assert(directory, 'isolated fixture directory is required');
  const fixture = JSON.parse(await fs.readFile(path.join(directory, 'fixture.json'), 'utf8'));
  const origin = new URL(fixture.origin);
  assert(['127.0.0.1', 'localhost'].includes(origin.hostname), 'loopback isolated fixture only');
  assert(origin.port && !['3000', '3001', '3107'].includes(origin.port), 'never mutate production or read-only parity preview');
  const endpoint = suffix => `${origin.origin}${suffix}`;
  const contextReply = await fetch(endpoint('/api/collection/commands/context'));
  assert.equal(contextReply.status, 200);
  const { epoch } = await contextReply.json();
  const reports = [], errors = [], external = [], posts = [];
  async function get(surface) {
    const response = await fetch(endpoint(`/api/collection/workspace/${surface}`));
    assert.equal(response.status, 200); const value = await response.json();
    assert.equal(value.readable, true); return value;
  }
  async function command(action, fields, requestRef = randomUUID(), expected = 'applied') {
    const response = await fetch(endpoint(`/api/collection/commands/${action}`), {
      method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ requestRef, epoch, fields }),
    });
    const receipt = await response.json();
    assert.equal(receipt.requestRef, requestRef); assert.equal(receipt.action, action); assert.equal(receipt.outcome, expected, `${action}: ${JSON.stringify(receipt)}`);
    return receipt;
  }
  async function eventually(read, predicate) {
    for (let attempt = 0; attempt < 80; attempt++) {
      const value = await read(); if (predicate(value)) return value;
      await new Promise(resolve => setTimeout(resolve, 75));
    }
    assert.fail('persisted management read did not reach the expected state');
  }
  const browser = await chromium.launch({ headless: true });
  const context = await browser.newContext({ viewport: { width: 1440, height: 1000 } });
  await context.route('**/*', route => {
    const request = route.request(); const url = new URL(request.url());
    if (url.origin !== origin.origin) { external.push(url.origin); return route.abort(); }
    if (request.method() === 'POST') posts.push(url.pathname);
    return route.continue();
  });
  const page = await context.newPage(); page.on('pageerror', error => errors.push(error.message));
  async function submit(action, click, expected = 'applied') {
    const answer = page.waitForResponse(response => response.request().method() === 'POST' && new URL(response.url()).pathname === `/api/collection/commands/${action}`);
    await click(); const response = await answer; const receipt = await response.json();
    assert.equal(receipt.action, action); assert.equal(receipt.outcome, expected, JSON.stringify(receipt));
    return receipt;
  }
  // The page is a target × domain matrix; a column head opens that domain in the Z05 drawer (the only .domain-card).
  const domainCard = name => page.locator('.domain-card').filter({ has: page.getByRole('heading', { name, exact: true }) });
  const drawer = page.getByRole('dialog');
  async function closeDrawer() { await page.getByRole('button', { name: '关闭领域详情', exact: true }).click(); await drawer.waitFor({ state: 'detached' }); }
  async function openDomain(name) {
    await page.locator('th[data-domain-ref] button').filter({ has: page.getByText(name, { exact: true }) }).click();
    await domainCard(name).waitFor(); return domainCard(name);
  }
  // Each target × domain cell opens its own command panel; the cell's accessible name carries the current relation.
  async function cellCommand(target, domain, state, button) {
    await page.getByRole('button', { name: `${target} 在 ${domain}：${state}`, exact: true }).click();
    const panel = page.getByRole('group', { name: `${target} 在 ${domain} 的用途`, exact: true }); await panel.waitFor();
    await submit('domain-target', () => panel.getByRole('button', { name: button, exact: true }).click());
  }
  const stationRow = reference => page.locator(`[data-station-entry="${reference}"]`);
  async function manage(reference) {
    const panel = page.locator(`[data-station-detail="${reference}"]`);
    if (!await panel.isVisible()) {
      const close = page.getByRole('button', { name: '关闭工位详情', exact: true });
      if (await close.isVisible()) await close.click();
      await stationRow(reference).getByRole('button').click();
      await panel.waitFor({ state: 'visible' });
    }
    return panel;
  }
  try {
    // Domain create/update/pause/resume are actual UI submissions and verified from a new read.
    await page.goto(endpoint(`/collection/domains?return_to=${encodeURIComponent(`/collection/tasks?domain=${fixture.domainRef}`)}`));
    await page.locator('.domain-management').waitFor();
    await page.getByRole('button', { name: '新建领域', exact: true }).click();
    const create = page.locator('.domain-create');
    const initialName = `合成管理领域-${randomUUID().slice(0, 8)}`;
    await create.locator('[name=name]').fill(initialName);
    await create.locator('[name=description]').fill('隔离数据库中的管理页面证明');
    await create.locator('[name=research_goal]').fill('只验证本地领域与工位命令');
    await submit('domain-save', () => create.getByRole('button', { name: '创建领域', exact: true }).click());
    const created = await eventually(() => get('domains'), value => value.domains.some(domain => domain.name === initialName));
    const domain = created.domains.find(domain => domain.name === initialName); assert(domain);
    // A created domain is opened in the drawer from the next server read; the create form is reopened empty for the duplicate check.
    await domainCard(initialName).waitFor(); await closeDrawer();
    await page.getByRole('button', { name: '新建领域', exact: true }).click(); assert.equal(await create.locator('[name=name]').inputValue(), '');
    await create.locator('[name=name]').fill(initialName); await create.locator('[name=research_goal]').fill('重复名称草稿必须保留');
    const duplicate = await submit('domain-save', () => create.getByRole('button', { name: '创建领域', exact: true }).click(), 'rejected');
    assert.equal(duplicate.code, 'name_taken'); assert.equal(await create.locator('[name=research_goal]').inputValue(), '重复名称草稿必须保留');
    await page.getByRole('button', { name: '关闭领域详情', exact: true }).click();
    await drawer.getByRole('button', { name: '放弃修改并关闭', exact: true }).click();
    await drawer.waitFor({ state: 'detached' });
    const finalName = `${initialName}-已编辑`; let card = await openDomain(initialName);
    await card.locator('.domain-fields [name=name]').fill(finalName);
    await card.locator('.domain-fields [name=research_goal]').fill('更新后的隔离研究目标');
    let signalRead;
    const refreshStarted = new Promise(resolve => { signalRead = resolve; });
    let unlockRead;
    const allowRefresh = new Promise(resolve => { unlockRead = resolve; });
    const slowRefresh = async route => {
      signalRead();
      await allowRefresh;
      await route.fallback();
    };
    await page.route('**/api/collection/workspace/domains**', slowRefresh);
    try {
      await submit('domain-save', () => card.getByRole('button', { name: '保存领域设置', exact: true }).click());
      await refreshStarted;
      assert.equal(await card.getByRole('button', { name: '暂停领域', exact: true }).isDisabled(), true);
      assert.equal(await drawer.getByRole('button', { name: '关闭领域详情', exact: true }).isDisabled(), true);
    } finally {
      unlockRead();
    }
    await domainCard(finalName).waitFor(); card = domainCard(finalName);
    await page.unroute('**/api/collection/workspace/domains**', slowRefresh);
    for (const [status, button] of [['paused', '暂停领域'], ['active', '恢复领域']]) {
      await submit('domain-save', () => card.getByRole('button', { name: button, exact: true }).click());
      const refreshed = await eventually(() => get('domains'), value => value.domains.find(item => item.domainRef === domain.domainRef)?.status === status);
      const updated = refreshed.domains.find(item => item.domainRef === domain.domainRef);
      assert.equal(updated.name, finalName);
      assert.equal(updated.researchGoal, '更新后的隔离研究目标');
      await card.getByRole('button', { name: status === 'paused' ? '恢复领域' : '暂停领域', exact: true }).waitFor();
    }
    await closeDrawer();
    const current = await get('domains'); const target = current.targets[0]; assert(target, 'long-term synthetic target is available');
    await cellCommand(target.name, finalName, '未关联', '设为参照');
    await eventually(() => get('domains'), value => value.relations.some(row => row.domainRef === domain.domainRef && row.targetRef === target.targetRef && row.role === 'reference'));
    await cellCommand(target.name, finalName, '参照', '改为主研究');
    await eventually(() => get('domains'), value => value.relations.some(row => row.domainRef === domain.domainRef && row.targetRef === target.targetRef && row.role === 'primary'));
    await cellCommand(target.name, finalName, '主研究', '解除关联');
    await eventually(() => get('domains'), value => !value.relations.some(row => row.domainRef === domain.domainRef && row.targetRef === target.targetRef));
    await page.getByRole('button', { name: `${target.name} 在 ${finalName}：未关联`, exact: true }).waitFor();
    await page.getByRole('button', { name: '新建领域', exact: true }).click();
    const recoveredDomain = '合成回执恢复-' + randomUUID().slice(0, 8);
    await create.locator('[name=name]').fill(recoveredDomain);
    let droppedDomain = 0;
    await page.route('**/api/collection/commands/domain-save', async route => {
      if (route.request().method() !== 'POST') return route.continue();
      droppedDomain++;
      await route.fetch();
      await route.abort('failed');
    });
    await create.getByRole('button', { name: '创建领域', exact: true }).click();
    await create.getByText(/结果未确认/).waitFor();
    await page.getByRole('button', { name: '关闭领域详情', exact: true }).click();
    await drawer.getByRole('button', { name: '收起并保留请求', exact: true }).click();
    await drawer.waitFor({ state: 'detached' });
    await page.getByRole('button', { name: '新建领域', exact: true }).click();
    assert.equal(await create.locator('[name=name]').inputValue(), recoveredDomain);
    await create.getByRole('button', { name: '核实同一请求', exact: true }).click();
    await domainCard(recoveredDomain).waitFor();
    assert.equal(droppedDomain, 1);
    await page.unroute('**/api/collection/commands/domain-save');
    await closeDrawer();
    reports.push('lost domain creation reply survives closing the form and opens the server-confirmed domain with no repeat POST');

    reports.push('domain UI create/update/pause/resume/reference/primary/remove and explicit rejection draft retention');
    await page.screenshot({ path: path.join(directory, 'management-domains-1440.png'), fullPage: false });

    // Prove process identity replay cannot duplicate a local domain command or change its intent.
    const identity = randomUUID(); const replayName = `合成回执领域-${randomUUID().slice(0, 8)}`;
    const fields = { name: replayName, description: '', research_goal: '', status: 'active' };
    const first = await command('domain-save', fields, identity); const replay = await command('domain-save', fields, identity);
    assert.deepEqual(replay, first); assert.equal((await get('domains')).domains.filter(domain => domain.name === replayName).length, 1);
    const conflict = await command('domain-save', { ...fields, name: `${replayName}-冲突` }, identity, 'rejected');
    assert.equal(conflict.code, 'request_identity_conflict');
    assert.equal((await get('domains')).domains.filter(domain => domain.name === `${replayName}-冲突`).length, 0);
    reports.push('same identity replays one persisted domain; changed intent is rejected without a second domain');

    await page.goto(endpoint(`/collection/runtime?return_to=${encodeURIComponent(`/collection/tasks?domain=${fixture.domainRef}&run=${fixture.runRef}`)}`));
    await page.getByRole('dialog',{name:'工位管理',exact:true}).waitFor();await page.getByRole('button', { name: '＋ 新增工位', exact: true }).click();
    // Seven Chinese characters plus this legal eight-hex suffix is the observed
    // boundary: legacy width detection did not mark it truncated, yet its edit
    // control crossed into the adjacent connection-state cell.
    const initialStation = '合成管理工位复-a1b2c3d4';
    await page.getByRole('region',{name:'新增工位',exact:true}).locator('[name=display_name]').fill(initialStation);
    await submit('runtime-register', () => page.getByRole('region',{name:'新增工位',exact:true}).getByRole('button', { name: '登记工位', exact: true }).click());
    const registered = await eventually(() => get('runtime'), value => value.projection.stations.some(station => station.name === initialStation));
    const station = registered.projection.stations.find(station => station.name === initialStation); assert(station);
    const duplicateStation = await command('runtime-register', { display_name: initialStation }, randomUUID(), 'rejected');
    assert.equal(duplicateStation.code, 'station_rejected');
    assert.equal((await get('runtime')).projection.stations.filter(item => item.name === initialStation).length, 1);
    const row = stationRow(station.stationRef); await row.waitFor();
    const [controlBox, rowBox, stateBox, nameBox] = await Promise.all([
      row.getByRole('button').boundingBox(),
      row.boundingBox(),
      row.getByText(/^(可接活|需处理|待确认)$/).boundingBox(),
      row.getByText(initialStation, { exact: true }).boundingBox(),
    ]);
    assert(controlBox && rowBox && stateBox && nameBox && controlBox.x+controlBox.width<=rowBox.x+rowBox.width+1 && nameBox.x+nameBox.width<=stateBox.x+1,'long station name and controls do not overlap the dispatch verdict');
    let modal = await manage(station.stationRef);
    const finalStation = `${initialStation}-已更名`; await modal.locator('[name=display_name]').fill(finalStation);
    await submit('runtime-rename', () => modal.getByRole('button', { name: '保存名称', exact: true }).click());
    await eventually(() => get('runtime'), value => value.projection.stations.find(item => item.stationRef === station.stationRef)?.name === finalStation);
    await row.getByText(finalStation, { exact: true }).waitFor();
    await modal.locator('[name=valid_for_hours]').selectOption('8');
    await submit('runtime-claim-window', () => modal.getByRole('button', { name: '开启认领窗口', exact: true }).click());
    await modal.getByRole('button', { name: '关闭认领窗口', exact: true }).waitFor();
    await submit('runtime-close-window', () => modal.getByRole('button', { name: '关闭认领窗口', exact: true }).click());
    await modal.getByRole('button', { name: '开启认领窗口', exact: true }).waitFor();
    for (const [label, accepting] of [['恢复自动接活', true], ['暂停接活', false], ['恢复自动接活', true]]) {
      await submit('runtime-accepting', () => modal.getByRole('button', { name: label, exact: true }).click());
      await eventually(() => get('runtime'), value => value.projection.stations.find(item => item.stationRef === station.stationRef)?.account?.accepting === accepting);
    }
    modal = await manage(fixture.activeStationRef);
    await submit('runtime-account-bindings', () => modal.getByRole('button', { name: '确认这个观察账号', exact: true }).click());
    await eventually(() => get('runtime'), value => value.projection.stations.find(item => item.stationRef === fixture.activeStationRef)?.account?.bindingState === 'current');
    await modal.getByRole('button', { name: '关闭工位详情', exact: true }).click();
    await page.getByRole('navigation',{name:'工位管理内容'}).getByRole('button',{name:/插件认领/}).click();
    const installation = page.locator(`[data-installation-ref="${fixture.unclaimedRef}"]`);
    if(!await installation.isVisible())await page.getByText(/^较早的安装 ·/).click();
    await installation.waitFor();
    await installation.locator('[name=station_ref]').selectOption(station.stationRef);
    await submit('runtime-claims', () => installation.getByRole('button', { name: '认领到工位', exact: true }).click());
    await eventually(() => get('runtime'), value => !value.projection.unclaimed.some(item => item.installationRef === fixture.unclaimedRef));
    reports.push('station UI register/rename/window open/close/accepting pause/resume/account confirmation/installation claim');

    // The real server applies once; losing that HTTP reply must offer a GET receipt, never POST again.
    await page.getByRole('navigation',{name:'工位管理内容'}).getByRole('button',{name:/^工位\s*\d/}).click();
    modal = await manage(station.stationRef);
    const recoveredName = `${initialStation}-回执核实`; await modal.locator('[name=display_name]').fill(recoveredName);
    let dropped = 0;
    await page.route('**/api/collection/commands/runtime-rename', async route => { dropped++; await route.fetch(); await route.abort('failed'); });
    await modal.getByRole('button', { name: '保存名称', exact: true }).click(); await modal.getByText(/结果未确认/).waitFor();
    assert.equal(await modal.getByRole('button', { name: '保存名称', exact: true }).isDisabled(), true);
    await modal.getByRole('button', { name: '核实同一请求', exact: true }).click();
    await row.getByText(recoveredName, { exact: true }).waitFor(); assert.equal(dropped, 1);
    await page.unroute('**/api/collection/commands/runtime-rename');
    await eventually(() => get('runtime'), value => value.projection.stations.find(item => item.stationRef === station.stationRef)?.name === recoveredName);
    reports.push('lost real rename reply reconciles same request by GET and persists exactly once');
    await page.screenshot({ path: path.join(directory, 'management-runtime-1440.png'), fullPage: false });
    modal = await manage(station.stationRef);
    await submit('runtime-retire', () => modal.getByRole('button', { name: '停用这台工位', exact: true }).click());
    await eventually(() => get('runtime'), value => !value.projection.stations.some(item => item.stationRef === station.stationRef));
    reports.push('station retire removes the registered resource from a fresh read');

    const returnUrl = `/collection/tasks?domain=${fixture.domainRef}&run=${fixture.runRef}`;
    await page.goto(endpoint(`/collection/runtime?station=${fixture.activeStationRef}&return_to=${encodeURIComponent(returnUrl)}`));
    await page.waitForFunction(reference => {
      const focused = document.activeElement;
      return focused?.getAttribute('data-runtime-section') === 'dispatch'
        && focused.closest('[data-station-detail]')?.getAttribute('data-station-detail') === reference;
    }, fixture.activeStationRef);
    await page.getByRole('button', { name: '关闭工位详情', exact: true }).click();
    await page.getByRole('button',{name:'关闭工位管理',exact:true}).click();
    await page.getByRole('dialog',{name:'工位管理',exact:true}).waitFor({state:'detached'});
    assert.equal(new URL(page.url()).pathname+new URL(page.url()).search,returnUrl);
    await page.locator('#collection-run-drawer[open]').waitFor();
    assert.equal(await page.evaluate(()=>document.documentElement.classList.contains('c-run-dialog-open')),true,'underlying task detail keeps its scroll lock');
    await page.locator('[data-close-run-dialog]').click();await page.locator('#collection-run-drawer').waitFor({state:'detached'});
    assert.equal(await page.evaluate(()=>document.documentElement.classList.contains('c-run-dialog-open')),false,'closing the last dialog releases scrolling');
    const previousUrl=`/collection/tasks?domain=${fixture.domainRef}&page=2`;
    const sourceUrl=`/collection/tasks?domain=${fixture.domainRef}&page=1`;
    await page.goto(endpoint(previousUrl));await page.goto(endpoint(sourceUrl));
    await page.getByRole('button',{name:'工位管理，全局执行资源',exact:true}).click();
    await page.getByRole('dialog',{name:'工位管理',exact:true}).waitFor();
    await page.getByRole('button',{name:'关闭工位管理',exact:true}).click();
    await page.getByRole('dialog',{name:'工位管理',exact:true}).waitFor({state:'detached'});
    assert.equal(new URL(page.url()).pathname+new URL(page.url()).search,sourceUrl);
    assert.equal(await page.evaluate(()=>document.documentElement.classList.contains('c-run-dialog-open')),false,'standalone management releases scrolling');
    await page.goBack();assert.equal(new URL(page.url()).pathname+new URL(page.url()).search,previousUrl);
    assert.equal(await page.getByRole('dialog',{name:'工位管理',exact:true}).count(),0,'Back after manual close never reopens management');
    for (const [width, height] of [[1280, 720], [1024, 768], [390, 844]]) {
      await page.setViewportSize({ width, height });
      await page.goto(endpoint('/collection/domains')); await page.locator('.domain-management table').waitFor();
      await page.screenshot({ path: path.join(directory, `management-domains-${width}.png`), fullPage: false });
      await page.goto(endpoint('/collection/runtime')); await page.locator('[data-station-entry]').first().waitFor();
      await page.screenshot({ path: path.join(directory, `management-runtime-${width}.png`), fullPage: false });
    }
    reports.push('source station focus/return query and management surfaces at 1440/1280/1024/390');
    assert.deepEqual(errors, []); assert.deepEqual(external, []);
    await fs.writeFile(path.join(directory, 'management-json-report.json'), JSON.stringify({ reports, errors, external, posts }, null, 2));
    console.log(`Collection management JSON/UI proof: ${reports.length} contracts; ${posts.length} isolated UI commands; no external requests.`);
  } finally { await browser.close(); }
}
main().catch(error => { console.error(error); process.exitCode = 1; });
