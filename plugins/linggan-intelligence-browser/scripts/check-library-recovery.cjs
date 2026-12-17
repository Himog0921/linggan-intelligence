// Run with an isolated profile. Optional input is a local quick export; never print its text.
const {chromium} = require('../../../apps/web/node_modules/playwright');
const path = require('node:path');
const fs = require('node:fs');
const assert = require('node:assert/strict');
const dir = path.resolve(process.argv[2] || 'dist-public');
const work = { platform:'xhs',noteId:'sample',title:'图片作品',createdAt:1700000000000 };
const fixture = {notes:[work],authors:[],comments:[
  {...work,commentId:'first',text:'主评论',likes:0,level:1,reportedReplyCount:2},
  {...work,commentId:'second',text:'回复',likes:null,level:2,rootCommentId:'first'},
]};
const data = process.argv[3] ? JSON.parse(fs.readFileSync(process.argv[3],'utf8')) : fixture;
const payload = obj => ({name:'library.json',mimeType:'application/json',buffer:Buffer.from(JSON.stringify(obj))});
async function fresh(fn) {
  const ctx = await chromium.launchPersistentContext('',{channel:'chromium',headless:true,
    args:['--disable-extensions-except='+dir,'--load-extension='+dir,'--host-resolver-rules=MAP * ~NOTFOUND','--proxy-server=http://127.0.0.1:1','--proxy-bypass-list=<-loopback>']});
  try {
    ctx.setDefaultTimeout(20000);
    await ctx.route(/^https?:/,r=>r.abort());
    const worker=ctx.serviceWorkers()[0] || await ctx.waitForEvent('serviceworker');
    const panel=ctx.pages()[0];
    await panel.goto('chrome-extension://'+new URL(worker.url()).host+'/dashboard.html');
    await panel.getByRole('button',{name:'本机资料'}).click();
    const dialog=panel.getByRole('dialog',{name:'本机资料'});
    const button=name=>dialog.getByRole('button',{name,exact:true});
    async function readFile(input) {
      await dialog.locator('input[type=file]').setInputFiles(payload(input));
      await dialog.getByText(/恢复预览/).waitFor();
    }
    async function restore(input) {
      await readFile(input);
      await dialog.getByRole('button',{name:/确认恢复/}).click();
      await dialog.getByText(/恢复完成/).waitFor();
    }
    async function backup() {
      const [file]=await Promise.all([panel.waitForEvent('download'),button('下载资料备份').click()]);
      return JSON.parse(fs.readFileSync(await file.path(),'utf8'));
    }
    return await fn({readFile,restore,backup,dialog,panel,button});
  } finally { await ctx.close(); }
}
async function test() {
  const initial=await fresh(async({restore,backup,dialog,panel,button,readFile})=>{
    await readFile(data);
    await button('取消').click();
    assert.equal((await backup()).comments.length,0);
    await restore(data);
    const saved=await backup();
    for (const key of ['notes','authors','comments','observations']) assert.equal(saved[key].length,data[key]?.length || 0);
    assert.deepEqual(saved.observations.map(o=>o.depth),(data.observations || []).map(o=>o.depth));
    const works = new Map(saved.notes.map(r=>[r.noteId,r]));
    for(const row of data.notes) {
      for(const key of ['bodyText','content','title','likes','comments','collects','batchRank','searchKeyword'])
        assert.ok((works.get(row.noteId)?.[key]??null)===(row[key]??null),'note '+key+' mismatch');
      const recorded=works.get(row.noteId);
      for(const key of ['likesObservation','mediaDownloadSummary']) assert.deepEqual(recorded[key],row[key] || undefined);
      if (row.commentObservation) {
        const {collectionRunId,...expected}=row.commentObservation;
        if (!expected.collectionReceipt) delete expected.collectionReceipt;
        assert.deepEqual(recorded.commentObservation,expected);
      }
    }
    const byKey = rows=>new Map(rows.map(r=>[JSON.stringify([r.platform,r.noteId,r.commentId]),r]));
    const actual=byKey(saved.comments);
    for (const [key,row] of byKey(data.comments)) {
      const restored=actual.get(key);
      assert.ok(restored);
      assert.deepEqual(restored.repairHistory,row.repairHistory || undefined);
      for(const k of ['text','likes','parentCommentId','rootCommentId']) assert.ok((restored[k]??null)===(row[k]??null),k+' mismatch');
    }
    await readFile(saved);
    assert.ok(await button('确认恢复 0 条').isDisabled());
    await button('取消').click();
    for (const label of ['资料备份','评论树','运行情况']) {
      await button(label).click();
      if (label==='评论树') {
        await dialog.locator('summary').first().click();
        if (!process.argv[3]) {
          await dialog.getByLabel('回复缺口').selectOption('missing');
          await dialog.getByText(/缺 1 条/).waitFor();
        }
      }
      if (label==='运行情况') await dialog.getByText('交付与页面检查').waitFor();
      for (const width of [1280,388]) {
        await panel.setViewportSize({width,height:800});
        assert.ok(await dialog.evaluate(el=>el.scrollWidth<=el.clientWidth+1),'dialog width '+label);
        assert.ok(await dialog.locator('.library-body').evaluate(el=>el.scrollWidth<=el.clientWidth+1),'body width '+label);
        if (process.env.LIBRARY_PROOF_DIR && !process.argv[3])
          await panel.screenshot({path:path.join(process.env.LIBRARY_PROOF_DIR,path.basename(dir)+'-'+label+'-'+width+'.png')});
      }
    }
    return saved;
  });
  await fresh(async({restore,backup})=>{
    await restore(initial);
    const roundtrip=await backup();
    for(const table of ['notes','comments','authors','observations','observationHeads','mediaAssets'])
      assert.ok(JSON.stringify(initial[table])===JSON.stringify(roundtrip[table]),table+' mismatch after restore');
  });
  console.log('PASS',path.basename(dir),'预览取消、合并去重、空白恢复、再导出、评论树、运行情况、宽窄屏',initial.notes.length,initial.comments.length,initial.authors.length,initial.observations.length);
}
test().catch(e=>{ console.error(e.stack?.slice(0,760));process.exitCode=1; });
