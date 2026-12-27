// Isolated extension profile, no real site requests or credentials.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { chromium } = require('../../../apps/web/node_modules/playwright');
const build = path.resolve(process.argv[2] || 'dist-public');
const prior = process.argv[3] && path.resolve(process.argv[3]);
const artifacts = process.env.OBSERVATION_PROOF_DIR;
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'history-proof-'));
const dir = path.join(tmp, 'plugin');
const profile = path.join(tmp, 'profile');
const noteId = 'dy_7719445593597284778';
const button = (page, name) => page.getByRole('button', { name, exact:true });
let extensionId;

async function visit(bundle, run, retire = false) {
  fs.cpSync(bundle,dir,{recursive:true});
  const ctx = await chromium.launchPersistentContext(profile, {
    channel:'chromium', headless:true,
    args:['--disable-extensions-except='+dir,'--load-extension='+dir,
      '--host-resolver-rules=MAP * ~NOTFOUND','--proxy-server=http://127.0.0.1:1','--proxy-bypass-list=<-loopback>'],
  });
  try {
    ctx.setDefaultTimeout(12000);
    await ctx.route(/^https?:/, r=>r.abort());
    // An idle MV3 worker is not guaranteed to run until the first message.
    if (!extensionId) {
      const sw = ctx.serviceWorkers()[0] || await ctx.waitForEvent('serviceworker');
      extensionId = new URL(sw.url()).host;
    }
    const page = ctx.pages()[0];
    await page.goto('chrome-extension://'+extensionId+'/popup.html');
    assert.equal(await page.evaluate(()=>chrome.runtime.id),extensionId);
    await page.locator('#btnExport').waitFor();
    assert.equal(await page.evaluate(()=>chrome.runtime.getManifest().version),
      JSON.parse(fs.readFileSync(path.join(bundle,'manifest.json'))).version);
    const write = async (store,method,record) => page.evaluate(async input=>{
      const response=await chrome.runtime.sendMessage(input);
      if (!response?.success) throw new Error(response?.message || 'write failed');
      return response.data;
    },{action:'localLibrary',store,method,args:[record]});
    await run({page,write});
  } finally {
    await ctx.close();
  }
  // Chromium's command-line unpacked loader can retain the previous worker
  // after switching bundles. Model a fresh worker ONLY for the throwaway
  // test profile, preserving its original IndexedDB and extension storage.
  if (retire) fs.rmSync(path.join(profile,'Default','Service Worker'),{recursive:true,force:true});
}

async function download(page,element) {
  const [file] = await Promise.all([page.waitForEvent('download'),element.click()]);
  return fs.readFileSync(await file.path(),'utf8');
}
const snapshot = async page=> JSON.parse(await download(page,page.locator('#btnExport')));
async function check() {
  const note={ noteId, platform:'douyin', title:'离线验证', dataQuality:'full', sourceTier:'api', likes:12, comments:2, shares:null, collects:0 };
  const t=Date.UTC(2026,11,17,4);
  const row=(id,likes)=>({id,level:1,likes,text:'不导出这个字段',root:id});
  const read={noteId,platform:'douyin',origin:'manual',limit:30,depth:2,sort:'hot',stopReason:'target_reached',partial:false};
  let hasHistory = false;
  if (prior) await visit(prior,async({page,write})=>{
    await write('notes','upsert',{...note,collectedAt:t-1000});
    await write('comments','upsert',{noteId,platform:'douyin',commentId:'7720109657679938313',likes:0,text:'旧记录'});
    await page.evaluate(()=>chrome.storage.local.set({testPairMarker:'kept'}));
    const initial = await snapshot(page);
    assert.equal(initial.comments.length,1);
    hasHistory = Array.isArray(initial.observations);
    if (hasHistory) assert.equal(initial.observations.length,1);
  }, true);
  await visit(build,async({page,write})=>{
    if (prior) {
      const before=await snapshot(page);
      assert.equal(before.observations.length,hasHistory ? 1 : 0);
      assert.equal(before.comments[0].likes,0);
      assert.equal(before.notes[0].noteId,noteId);
      assert.equal(await page.evaluate(async()=>(await chrome.storage.local.get('testPairMarker')).testPairMarker),'kept');
    }
    await write('notes','upsert',{...note,collectedAt:t});
    await write('comments','observe',{...read,rows:[row('a',0),row('b',1),row('c',null)]});
  });
  await visit(build,async({page,write})=>{
    await write('notes','upsert',{...note,collectedAt:t+1000,likes:0,comments:4,shares:5});
    const input={...read,rows:[row('a',0),row('b',0),row('d',5)]};
    await write('comments','observe',input);
    await write('comments','observe',{...input,origin:'scheduled'});
    await write('comments','observe',{...read,platform:'xhs',noteId:'6b1a761b000000002a00dde1',rows:[],sort:'platform',depth:['twoLevel',2,false],stopReason:'explicit_empty_state'});
    const after=await snapshot(page);
    assert.equal(after.observations.length,hasHistory ? 7 : 6);
    assert.equal(after.observations[0].observed,0);
    assert.equal(after.observations[1].added,null);
    const comparison=after.observations[2];
    assert.deepEqual([comparison.added,comparison.updated,comparison.unchanged,comparison.unseen],[1,1,1,1]);
    assert.equal(after.observations[3].delta.likes,-12);
    assert.equal(after.observations[3].delta.shares,null);
    assert.ok(!JSON.stringify(after).includes('不导出这个字段'));
    const [panel]=await Promise.all([page.context().waitForEvent('page'),page.locator('#btnDashboard').click()]);
    await button(panel,'观察记录').click();
    const dialog=panel.getByRole('dialog',{name:'观察记录'});
    await dialog.getByText(hasHistory ? '共 7 次' : '共 6 次',{exact:true}).waitFor();
    assert.match(await dialog.innerText(),/新增 1 · 更新 1 · 未变 1 · 未见 1/);
    assert.ok(await dialog.evaluate(d=>{
      const style = getComputedStyle(d);
      return style.borderTopWidth === style.getPropertyValue('--lgi-action-border-width').trim()
        && style.boxShadow !== 'none' && style.fontVariantNumeric === 'tabular-nums';
    }), '观察历史应加载插件自带的 LIDS 主题');
    for (const width of [1280,388]) {
      await panel.setViewportSize({width,height:800});
      assert.ok(await dialog.evaluate(d=>d.scrollWidth<=d.clientWidth+1));
      if(artifacts)await panel.screenshot({path:path.join(artifacts,path.basename(build)+'-history-'+width+'.png'),animations:'disabled'});
    }
    await dialog.getByPlaceholder('按作品 ID 筛选').fill(noteId.slice(3));
    await dialog.getByRole('combobox', { name: '观察类型' }).click();
    await dialog.getByRole('option', { name: '评论', exact: true }).click();
    await dialog.getByRole('combobox', { name: '观察来源' }).click();
    await dialog.getByRole('option', { name: '本机手动', exact: true }).click();
    await dialog.getByText('共 2 次',{exact:true}).waitFor();
    const filtered=JSON.parse(await download(panel,button(dialog,'导出 JSON')));
    assert.deepEqual(filtered,after.observations.filter(r=>r.noteId===noteId&&r.origin==='manual'&&r.kind==='comments'));
    const csv=await download(panel,button(dialog,'导出 CSV'));
    assert.equal(csv.trim().split(/\r?\n/).length,3);
    assert.ok(csv.includes('本次未见')&&csv.includes(',1,1,1,1,'));
    await panel.keyboard.press('Escape');
    await dialog.waitFor({state:'hidden'});
    console.log('PASS 观察历史、重启、零值、范围隔离、窄屏和导出');
  }, Boolean(prior));
  if(prior)await visit(prior,async({page})=>{
    const data=await snapshot(page);
    assert.equal(data.comments[0].text,'旧记录');
    assert.equal(data.notes[0].likes,0);
    console.log('PASS 旧版原位升级再回退，历史作品和评论可读');
  });
}
check().catch(e=>{console.error(e);process.exitCode=1;}).finally(()=>fs.rmSync(tmp,{recursive:true,force:true}));
