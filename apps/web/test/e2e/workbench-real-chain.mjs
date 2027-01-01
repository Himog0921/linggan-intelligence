// WEB-REACT-001 C: formal React UI + real Axum + isolated PostgreSQL, synthetic materials only.
// The Rust fixture owns the server/database lifecycle. All authoring writes below use the visible UI.
import assert from 'node:assert/strict';
import { createHash, randomUUID } from 'node:crypto';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import path from 'node:path';
import { inflateRawSync, inflateSync } from 'node:zlib';
import { chromium } from 'playwright';

const directory = process.env.CW_BROWSER_PROOF_DIR;
assert.ok(directory, 'CW_BROWSER_PROOF_DIR is required');
const fixture = JSON.parse(await readFile(path.join(directory, 'fixture.json'), 'utf8'));
const { origin, domainRef, accountRef } = fixture;
assert.equal(new URL(origin).hostname, '127.0.0.1');
await mkdir(directory, { recursive: true });
const report = { origin, synthetic: true, steps: [], screenshots: [], pageErrors: [], externalRequests: [], requests: [], failedRequests: [], artifacts: [] };
const browser = await chromium.launch({ headless: true });
const context = await browser.newContext({ viewport: { width: 1440, height: 900 }, locale: 'zh-CN', timezoneId: 'Asia/Shanghai', reducedMotion: 'reduce' });
await context.route('**/*', route => {
  if (new URL(route.request().url()).origin === origin) return route.continue();
  report.externalRequests.push(route.request().url());
  return route.abort();
});
const page = await context.newPage();
context.on('page', surface => surface.on('pageerror', error => report.pageErrors.push(error.message)));
page.on('pageerror', error => report.pageErrors.push(error.message));
context.on('request', request => report.requests.push({ method: request.method(), path: new URL(request.url()).pathname,
  requestId: request.method() === 'POST' && request.headers()['content-type']?.includes('json') ? request.postDataJSON()?.requestId ?? null : null }));
context.on('requestfailed', request => report.failedRequests.push({method:request.method(),path:new URL(request.url()).pathname,error:request.failure()?.errorText}));
page.setDefaultTimeout(20_000);
let finished = false;
let workId;
let workUrl;
const envelope = async () => {
  const response = await context.request.get(`${origin}/ops/api/creation/works/${workId}`);
  assert.equal(response.status(),200); return response.json();
};
// CREATION-ASSETS-001 S1a read-backs: what the page claims is compared with what the server stored.
const creationJson = async path => {
  const response = await context.request.get(`${origin}/ops/api/creation${path}`);
  assert.equal(response.status(),200,path); return response.json();
};
async function selectIdentityAccount(name) {
  const identity = page.getByRole('region', { name: '账号身份' });
  await identity.getByRole('button', { name: /^写作账号：/ }).click();
  const picker = identity.getByRole('group', { name: '选择写作账号' });
  await picker.getByRole('textbox', { name: '搜索账号' }).fill(name);
  await picker.getByRole('button', { name, exact: true }).click();
  await identity.getByRole('button', { name: '写作账号：' + name, exact: true }).waitFor();
}
const bridgeSentence = '我也是示例营里的家长，和孩子一起慢慢练。';
async function step(name, run) {
  try { await run(); report.steps.push({name,result:'PASS'}); console.log(`PASS ${name}`); }
  catch(error) { report.steps.push({name,result:'FAIL',error:String(error?.stack ?? error)}); throw error; }
}
async function screenshot(name, surface = page) {
  await surface.evaluate(async () => {
    await document.fonts.ready;
    await Promise.all([...document.images].filter(i=>i.getBoundingClientRect().top<innerHeight).map(i=>i.decode().catch(()=>{})));
  });
  await surface.screenshot({path:path.join(directory,`${name}.png`)});
  const geometry = await surface.evaluate(() => {
    const metrics=element=>element?{width:element.getBoundingClientRect().width,left:element.getBoundingClientRect().left,clientWidth:element.clientWidth,scrollWidth:element.scrollWidth,scrollLeft:element.scrollLeft,overflowX:getComputedStyle(element).overflowX}:null;
    return {viewport:innerWidth,documentWidth:document.documentElement.scrollWidth,documentScrollLeft:document.documentElement.scrollLeft,workspace:metrics(document.querySelector('main')),app:metrics(document.querySelector('.v7-app'))};
  });
  report.screenshots.push({name,...geometry}); return geometry;
}
async function until(check, description, timeout = 20_000) {
  const deadline=Date.now()+timeout;
  while(Date.now()<deadline) { if(await check())return; await new Promise(resolve=>setTimeout(resolve,50)); }
  throw new Error(`Timed out: ${description}`);
}
// A negative debounce assertion needs a bounded observation window, not a single instant check.
async function remains(check, description, duration=1200) {
  const deadline=Date.now()+duration;
  while(Date.now()<deadline) { assert.ok(await check(),description); await new Promise(resolve=>setTimeout(resolve,50)); }
}
function crc32(bytes) {
  let crc=0xffffffff;
  for(const byte of bytes){crc^=byte;for(let bit=0;bit<8;bit++)crc=(crc>>>1)^((crc&1)?0xedb88320:0);}
  return (crc^0xffffffff)>>>0;
}
function inspectPng(bytes) {
  assert.ok(bytes.subarray(0,8).equals(Buffer.from([137,80,78,71,13,10,26,10])),'PNG signature');
  assert.equal(bytes.readUInt32BE(16),1080);assert.equal(bytes.readUInt32BE(20),1440);
  let offset=8,ended=false;const compressed=[];
  while(offset<bytes.length){const size=bytes.readUInt32BE(offset),type=bytes.toString('ascii',offset+4,offset+8),data=bytes.subarray(offset+8,offset+8+size);
    assert.equal(crc32(bytes.subarray(offset+4,offset+8+size)),bytes.readUInt32BE(offset+8+size),`${type} CRC`);
    if(type==='IDAT')compressed.push(data);if(type==='IEND')ended=true;offset+=12+size;
  }
  assert.ok(ended);const pixels=inflateSync(Buffer.concat(compressed));assert.ok(pixels.length>1080*1440);
  assert.ok(new Set(pixels).size>16,'render includes text/image detail, not an empty solid canvas');
  return {width:1080,height:1440,byteSize:bytes.length,sha256:createHash('sha256').update(bytes).digest('hex')};
}
function inspectZip(bytes) {
  let eocd=bytes.length-22;while(eocd>=0&&bytes.readUInt32LE(eocd)!==0x06054b50)eocd--;
  assert.ok(eocd>=0,'ZIP end record');const count=bytes.readUInt16LE(eocd+10),entries=[];let cursor=bytes.readUInt32LE(eocd+16);
  for(let i=0;i<count;i++){
    assert.equal(bytes.readUInt32LE(cursor),0x02014b50);const method=bytes.readUInt16LE(cursor+10),checksum=bytes.readUInt32LE(cursor+16),size=bytes.readUInt32LE(cursor+20);
    const nameLength=bytes.readUInt16LE(cursor+28),extra=bytes.readUInt16LE(cursor+30),comment=bytes.readUInt16LE(cursor+32),local=bytes.readUInt32LE(cursor+42);
    const name=bytes.toString('utf8',cursor+46,cursor+46+nameLength);assert.equal(bytes.readUInt32LE(local),0x04034b50);
    const start=local+30+bytes.readUInt16LE(local+26)+bytes.readUInt16LE(local+28),compressed=bytes.subarray(start,start+size);
    const content=method===0?compressed:method===8?inflateRawSync(compressed):assert.fail(`unsupported ZIP compression ${method}`);
    assert.equal(crc32(content),checksum,`${name} CRC`);entries.push({name,content});cursor+=46+nameLength+extra+comment;
  }
  return entries;
}
async function download(locator, filename) {
  const pending=page.waitForEvent('download');await locator.click();const result=await pending;const target=path.join(directory,filename);
  await result.saveAs(target);assert.equal(await result.failure(),null);return readFile(target);
}
try {
  await step('合成团队会话允许读取受保护的运营账号', async()=>{
    const password=process.env.CW_BROWSER_AUTH_PASSWORD;
    assert.ok(password,'isolated fixture supplies synthetic team credentials');
    const response=await context.request.post(`${origin}/api/local/auth/login`,{
      headers:{Origin:origin},data:{email:'workbench-browser@example.test',password},
    });
    assert.equal(response.status(),200);
    assert.ok((await response.json()).member.ref);
  });
  await step('设置页不加载创作模块或本地图页字体',async()=>{
    await page.goto(`${origin}/settings/models`);await page.getByRole('heading',{name:'AI 设置'}).waitFor();
    const resources=await page.evaluate(()=>performance.getEntriesByType('resource').map(entry=>entry.name));
    assert.ok(resources.every(url=>!url.includes('WritingPage')&&!url.includes('noto-sans-sc')));
    report.settingsResources=resources.map(url=>new URL(url).pathname);
  });
  const home = origin + '/ops/creation?domain=' + domainRef;
  const title = '周一出门前先看书包里的纸';
  const paragraphs = [
    '鞋带已经系好了，我家孩子突然回头问我，昨天那张回执签字了吗？我们一起回到书桌前，摊开文件夹重新看了一遍。',
    '我把手从拉链上移开，让他先看看书包外层的小口袋，找到了回执背面老师标出的签名处。然后再自己检查一遍。',
    '今天没有要带的纸时，就不重复这一步。你家孩子最容易忘记的是哪一项？写一件你家今天真正遇到的小事吧。',
    '试过几次后，我更愿意让孩子选一个自己顺手的收纳位置。哪种方式更适合，还是要根据每天的情况调整。'
  ];
  const original = paragraphs.join('\n\n');
  const button = (name, root = page) => root.getByRole('button', {name, exact: true});
  const field = (name, root = page) => root.getByRole('textbox', {name, exact: true});
  const body = () => page.getByRole('textbox', {name: /^(第 1 段|正文)$/});
  const history = home + '&view=writing&hub=history';
  let originalUrl, planRef;
  const widths = [[1280,720],[1440,900],[1913,848]];
  const checkSize = async name => {
    const result = await screenshot(name);
    assert.ok(result.documentWidth <= result.viewport, name + ' does not overflow horizontally');
  };
  const checkReceipt = async (dialog, name) => {
    await dialog.getByRole('link',{ name:'运营副本与登记发布' }).waitFor();
    await dialog.getByRole('button',{ name:'下载交付包' }).waitFor();
    for (const [width,height] of widths) {
      await page.setViewportSize({width,height});
      await dialog.evaluate(e=>{e.scrollTop=0;});
      await checkSize(name+'-'+width);
      if (height <= 780) {
        const bottom = await dialog.evaluate(e=>e.getBoundingClientRect().bottom);
        for (const label of ['回到原稿','运营副本与登记发布','再写一篇']) {
          const box = await dialog.getByText(label,{exact:true}).boundingBox();
          assert.ok(box && box.y + box.height <= bottom, label+' visible in short receipt');
        }
      }
    }
  };
  const readPlan = async () => {
    const res = await context.request.get(origin + '/api/insights/writing-plans/' + planRef);
    assert.equal(res.status(), 200);
    return res.json();
  };
  const checkRemoval = async delivered => {
    const before = await readPlan();
    await page.goto(home + '&view=writing');
    const remove = button('移除稿件：' + title);
    const restore = button('恢复稿件：' + title);
    await remove.click();
    await button('撤销').waitFor();
    await remove.waitFor({state:'detached'});
    await page.reload();
    await button('已移除').click();
    await restore.waitFor();
    if (delivered) {
      await checkSize('writing-removed');
      await page.goto(home + '&view=writing&hub=records');
      await button('查看交付').waitFor();
      await page.goto(home + '&view=writing');
      await button('已移除').click();
    }
    await restore.click();
    await restore.waitFor({state:'detached'});
    await button('所有稿件').click();
    await remove.waitFor();
    const after = await readPlan();
    assert.equal(after.revision, before.revision);
    assert.equal(after.updated_at, before.updated_at);
    assert.deepEqual(after.document, before.document);
  };
  await step('旧入口进入共享运营导航，选题池、我的创作、历史稿件和资产均保留当前领域', async () => {
    await page.goto(home + '&section=today');
    const side = page.getByRole('complementary', {name:'运营导航'});
    const sideLink = name => side.getByRole('link',{name,exact:true});
    const primary = page.getByRole('navigation',{name:'一级导航'});
    await primary.waitFor();
    assert.deepEqual(await primary.locator('.v7-nav-zh').allTextContents(),['雷达','主题图谱','语料','洞察','采集','运营']);
    assert.equal(await primary.getByRole('link',{name:'运营'}).getAttribute('aria-current'),'page');
    await page.getByRole('navigation',{name:'创作导航'}).waitFor();
    assert.equal(await sideLink('选题池').getAttribute('aria-current'),'page');
    await sideLink('我的创作').click();
    await button('自己起题').waitFor();
    assert.equal(await page.getByText('LI',{exact:true}).count(),1);
    assert.equal(await sideLink('我的创作').getAttribute('aria-current'),'page');
    await page.getByRole('link',{name:'历史稿件与已发布'}).click();
    await page.getByRole('heading',{name:'历史稿件与已发布'}).waitFor();
    await page.goto(home + '&section=works');
    await page.getByRole('heading',{name:'历史稿件与已发布'}).waitFor();
    await page.goto(home + '&work=' + fixture.legacyWorkId + '&view=body');
    await field('历史稿件标题').waitFor();
    const legacy = await creationJson('/works/' + fixture.legacyWorkId);
    assert.equal(legacy.revision.id, fixture.legacyCurrentRevision);
    assert.equal(await field('历史稿件标题').inputValue(),legacy.revision.document.title);
    await page.goto(home);
    await button('自己起题').waitFor();
    for (const [width,height] of widths) {
      await page.setViewportSize({width,height});
      const heading = page.getByRole('heading',{name:'从选题开始'});
      await heading.waitFor();
      const box = await heading.boundingBox();
      assert.ok(box.y + box.height <= height);
      await checkSize('writing-home-' + width);
    }
  });
  await step('建立个人写案，空正文不能交付，不产生运营稿件',async()=>{
    await button('自己起题').click();
    await field('新写案标题').fill(title);
    await button('开始写').click();
    await body().waitFor();
    originalUrl = page.url();
    planRef = new URL(originalUrl).searchParams.get('plan');
    assert.ok(planRef);
    assert.equal((await readPlan()).title,title);
    assert.equal(await page.getByText('LI',{exact:true}).count(),0);
    await checkRemoval(false);
    await page.goto(originalUrl);
    await button('交付 →').click();
    const checks = page.getByRole('region',{name:'预览与交付'});
    await checks.getByText('请写下自写正文内容',{exact:false}).waitFor();
    await button('确认交付',checks).click();
    await page.getByRole('dialog',{name:'还有内容需要微调'}).waitFor();
    assert.equal(await button('生成交付记录').count(),0);
    await page.keyboard.press('Escape');
    await button('返回修改').click();
    await body().fill(original);
    await until(async()=> (await readPlan()).document.paragraphs.length === paragraphs.length, 'draft persisted');
    await page.reload();
    assert.equal(await body().inputValue(),original);
  });
  await step('中文输入、取消组字、跨段替换、撤销、重做与光标恢复', async () => {
    const area = body();
    const input = await context.newCDPSession(page);
    const compose = text => input.send('Input.imeSetComposition',{text,selectionStart:text.length,selectionEnd:text.length});
    try {
      await area.press('ControlOrMeta+A');
      await compose('zhongwen');
      assert.equal(await area.inputValue(),'zhongwen');
      assert.ok(await button('保存').isDisabled());
      await input.send('Input.insertText',{text:'中文'});
      assert.equal(await area.inputValue(),'中文');
      await area.press('ControlOrMeta+z');
      assert.equal(await area.inputValue(),original);
      await area.press('ControlOrMeta+Shift+z');
      assert.equal(await area.inputValue(),'中文');
      await area.press('ControlOrMeta+z');
      assert.equal(await area.inputValue(),original);
      await area.press('ArrowRight');
      await compose('quxiao');
      await compose('');
      assert.equal(await area.inputValue(),original);
      await area.press('ControlOrMeta+A');
      await area.press('ArrowRight');
      await area.press('/');
      await page.getByText('想找什么？',{exact:true}).waitFor();
      await area.press('Escape');
      assert.equal(await area.inputValue(),original);
      assert.equal(await area.evaluate(e=>e.selectionStart),original.length);
    } finally {await input.detach();}
    assert.deepEqual((await readPlan()).document.paragraphs.map(p=>p.text),paragraphs);
  });
  await step('便签与画布保留，标题打磨、正文和图文预览在三档宽度下可访问', async () => {
    await button('看画布').click();
    await button('自由白板').click();
    await button('灵感便签').click();
    await field('便签内容').fill('内部笔记，仅供构思');
    await button('写作').click();
    await page.reload();
    await button('看画布').click();
    assert.equal(await field('便签内容').inputValue(),'内部笔记，仅供构思');
    await button('写作').click();
    await button('标题').click();
    const references = page.getByRole('group',{name:'爆款原作标题参考'});
    const sameTopic = references.getByRole('region',{name:'同题参考'});
    await sameTopic.getByRole('heading',{name:'同题参考'}).waitFor();
    // The isolated fixture has no eligible peer title. A pending or failed
    // lookup must not satisfy the empty-state check.
    await sameTopic.getByText('暂无同题原作。试着在标题或开头补充具体场景。',{exact:true}).waitFor();
    assert.equal(await sameTopic.getByRole('button').count(),0);
    await button('图文').last().click();
    const studio = page.getByRole('region',{name:'图文卡片工作室'});
    assert.equal(await field('封面大字',studio).inputValue(),title.slice(0,12));
    await button('从正文一键拆出图文内页',studio).click();
    await button('内页 4',studio).waitFor();
    await button('内页 1',studio).click();
    const single = await download(button('下载当前页',studio),'independent-single-page.png');
    report.artifacts.push({ name:'independent-single-page.png', ...inspectPng(single) });
    await page.getByPlaceholder('多个话题用空格分开').fill('整理书包 作业习惯');
    for(const [width,height] of widths) {
      await page.setViewportSize({width,height});
      await checkSize('writing-graphics-'+width);
    }
    await button('预览写案').click();
    const receipt = page.getByRole('region',{name:'预览与交付'});
    await receipt.getByText('封面与内页排版正常',{exact:false}).waitFor();
    await receipt.getByRole('combobox',{name:'发布账号'}).selectOption(accountRef);
    await receipt.getByText('已选定发布账号',{exact:false}).waitFor();
    for(const [width,height] of widths) {
      await page.setViewportSize({width,height});
      await checkSize('writing-preview-'+width);
    }
    await button('确认交付',receipt).click();
    await button('生成交付记录').click();
  });
  let savedImages;
  await step('真实交付、服务器回读，校验五张 PNG 及 ZIP 文案，拒绝夹带便签和来源',async()=>{
    const dialog = page.getByRole('dialog',{name:'交付完成'});
    await dialog.waitFor();
    const open = dialog.getByRole('link',{name:'运营副本与登记发布'});
    workUrl = new URL(await open.getAttribute('href'),origin).href;
    workId = new URL(workUrl).searchParams.get('work');
    assert.ok(workId);
    const saved = (await envelope()).revision.document;
    assert.equal(saved.accountRef,accountRef);
    assert.equal(saved.title,title);
    assert.deepEqual(saved.paragraphs.map(p=>p.text),paragraphs);
    assert.deepEqual(saved.tags,['整理书包','作业习惯']);
    const zip = await download(button('下载交付包',dialog),'delivery.zip');
    const files = inspectZip(zip);
    const images = files.filter(file=>file.name.endsWith('.png'));
    assert.equal(images.length,5);
    savedImages = images.map(image=>({name:image.name,...inspectPng(image.content)}));
    report.artifacts.push(...savedImages);
    const copy = files.find(file=>file.name==='文案.txt').content.toString('utf8');
    for(const text of [title,...paragraphs,'整理书包','作业习惯']) assert.ok(copy.includes(text));
    assert.ok(!copy.includes('内部笔记'));
    await checkReceipt(dialog,'writing-delivered');
    await open.click();
    assert.equal(await field('历史稿件标题').inputValue(),title);
    assert.equal(await field('正文').inputValue(),original);
    assert.equal(await page.getByRole('combobox',{name:'发布账号'}).inputValue(),accountRef);
    assert.equal(await field('话题').inputValue(),'整理书包 作业习惯');
  });
  await step('历史副本改稿后截断真实保存回执，显式沿用同一请求重试，仅新增一个版本',async()=>{
    const savePath = '/ops/api/creation/works/' + workId + '/save';
    const start = (await envelope()).revision;
    const changed = title + '（复核）';
    await page.route('**'+savePath,async route=>{
      const response = await route.fetch();
      assert.equal(response.status(),200);
      await route.abort('connectionreset');
    },{times:1});
    await field('历史稿件标题').fill(changed);
    await button('保存稿件').click();
    await button('沿用原请求重试').waitFor();
    const saves = ()=>report.requests.filter(r=>r.method==='POST'&&r.path===savePath);
    await remains(()=>saves().length===1,'unknown save must not auto resend');
    await button('沿用原请求重试').click();
    await until(async()=>await button('保存稿件').isDisabled(),'save resolved');
    const actual = (await envelope()).revision;
    assert.equal(actual.document.title,changed);
    assert.equal(actual.number,start.number+1);
    assert.equal(saves().length,2);
    assert.ok(saves()[0].requestId);
    assert.equal(saves()[0].requestId,saves()[1].requestId);
    report.saveReconciledRequestId=saves()[0].requestId;
    await page.reload();
    assert.equal(await field('历史稿件标题').inputValue(),changed);
    await button('检查与交付').click();
    await button('登记发布').waitFor();
    await checkSize('writing-history-delivery');
  });
  await step('双标签版本冲突保留本地文字，确认重新读取后使用服务器文字，原写案和图文包保持不变',async()=>{
    const second = await context.newPage();
    second.setDefaultTimeout(20_000);
    await second.goto(workUrl);
    const local = second.getByLabel('正文',{exact:true});
    const localText = '本页版本保留自己的新表达。';
    const serverText = '服务器版本保留两分钟的起点。';
    assert.equal(await local.inputValue(),original);
    await local.fill(localText);
    await page.goto(workUrl);
    await field('正文').fill(serverText);
    await button('保存稿件').click();
    await page.getByText('✓ 已保存',{exact:true}).waitFor();
    const conflict = second.waitForResponse(r=>r.request().method()==='POST' && new URL(r.url()).pathname==='/ops/api/creation/works/'+workId+'/save');
    await second.getByRole('button',{name:'保存稿件'}).click();
    assert.equal((await conflict).status(),409);
    await second.getByText(/版本冲突/).waitFor();
    assert.equal(await local.inputValue(),localText);
    assert.deepEqual((await envelope()).revision.document.paragraphs.map(p=>p.text),[serverText]);
    await screenshot('writing-history-conflict',second);
    second.on('dialog',dialog=>dialog.accept());
    await Promise.all([second.waitForEvent('load'),second.getByRole('button',{name:'重新读取',exact:true}).click()]);
    assert.equal(await local.inputValue(),serverText);
    await second.close();
    await page.goto(originalUrl);
    assert.equal(await field('写案标题').inputValue(),title);
    assert.equal(await body().inputValue(),original);
    await checkRemoval(true);
    await page.goto(history);
    await page.getByRole('heading',{name:'历史稿件与已发布'}).waitFor();
    await page.goto(home + '&view=writing&hub=records');
    await button('查看交付').click();
    const reopened = page.getByRole('dialog',{name:'交付版本'});
    await checkReceipt(reopened,'writing-reopened');
    const files = inspectZip(await download(button('下载交付包',reopened),'reopened.zip'));
    assert.deepEqual(files.filter(file=>file.name.endsWith('.png')).map(image=>({name:image.name,...inspectPng(image.content)})),savedImages);
  });
  await step('资产库：账号身份、产品事实卡、衔接句经页面写入，接口回读与填写一致',async()=>{
    await page.setViewportSize({width:1440,height:900});
    const mineNow=async()=>(await creationJson(`/accounts?domainRef=${domainRef}`)).items.find(item=>item.accountRef===accountRef);
    const mine=await mineNow();assert.ok(mine,'the fixture account is a writable Xiaohongshu account');assert.equal(mine.identity,null,'nothing is assumed about an account nobody described');
    await page.goto(`${origin}/ops/creation?domain=${domainRef}&section=assets`);
    const kinds=page.getByRole('navigation',{name:'资产类型'});
    await page.getByRole('navigation',{name:'资产类型'}).getByRole('button',{name:'账号身份'}).click();
    await selectIdentityAccount(mine.accountName);
    const identity=page.getByRole('form',{name:`${mine.accountName} · 账号身份`});
    await identity.getByLabel('陪跑营学员家长',{exact:true}).check({force:true});await identity.getByLabel('已写明',{exact:true}).check({force:true});
    await identity.getByRole('button',{name:'保存',exact:true}).click();
    await until(async()=>(await mineNow()).identity?.revision===1,'identity revision stored');
    const stored=(await mineNow()).identity;assert.equal(stored.orgRelation,'parent');assert.equal(stored.bioDisclosesRelation,true);
    assert.equal(stored.hasRealPerson,null,'a question nobody answered stays unknown, not "no"');assert.equal(stored.canProvideExperience,null);assert.equal(stored.savedBy,'local_machine');
    await screenshot('workbench-assets-identity');
    await kinds.getByRole('button',{name:'产品与衔接'}).click();
    const productTabs=page.getByRole('group',{name:'产品与衔接'});
    assert.equal(await productTabs.getByRole('button',{name:'产品事实卡'}).getAttribute('aria-pressed'),'true');
    await page.getByRole('region',{name:'产品事实卡'}).getByRole('button',{name:'新建',exact:true}).click();
    const draft=page.getByRole('form',{name:'新建产品事实卡'});
    await draft.getByLabel('规范名称',{exact:true}).fill('示例营');await draft.getByLabel(/^可用叫法/).fill('示例陪跑营');await draft.getByLabel(/^不用的叫法/).fill('示例课');
    await draft.getByRole('button',{name:'保存',exact:true}).click();
    const card=page.getByRole('region',{name:'产品事实卡'});await card.getByText(/这一版还没有确认/).waitFor();
    assert.equal((await creationJson('/fact-cards')).items[0].confirmed,null,'saving a card does not put it in force');
    await card.getByRole('button',{name:'确认这一版',exact:true}).click();await card.getByText(/这一版已确认/).waitFor();
    const confirmed=(await creationJson('/fact-cards')).items[0];assert.equal(confirmed.confirmed.revision,1);assert.deepEqual(confirmed.latest.allowedNames,['示例陪跑营']);assert.deepEqual(confirmed.latest.bannedNames,['示例课']);
    await screenshot('workbench-assets-fact-card');
    await productTabs.getByRole('button',{name:/^衔接句/}).click();
    const parentColumn=page.getByRole('region',{name:'衔接句'}).locator('section').filter({has:page.getByRole('heading',{name:'参加过陪跑营的家长'})});
    await parentColumn.getByRole('button',{name:'加入（待审）',exact:true}).click();
    const entry=page.getByRole('form',{name:'新增衔接句'});await entry.getByLabel('这句话').fill(bridgeSentence);
    const add=entry.getByRole('button',{name:'加入句库（待审）',exact:true});await until(async()=>await add.isEnabled(),'entry check came back');await add.click();
    const review=page.getByRole('region',{name:'审核'});await review.getByText(/现在是“待审”/).waitFor();
    assert.equal((await creationJson('/bridge-sentences?status=ok')).items.length,0,'a new sentence is not usable before review');
    await review.getByRole('button',{name:'审核通过',exact:true}).click();await review.getByText(/现在是“可用”/).waitFor();
    const usable=(await creationJson('/bridge-sentences?status=ok')).items;assert.equal(usable.length,1);assert.equal(usable[0].text,bridgeSentence);assert.equal(usable[0].group,'parent');assert.equal(usable[0].usedCount,0);
    await screenshot('workbench-assets-sentences');
  });
  await step('从证据库结构化提炼、去重并审核样板', async () => {
    const evidenceRef = fixture.noteRefs[0];
    await page.goto(`${origin}/corpus/evidence?domain=${domainRef}&work=${evidenceRef}`);
    await page.getByRole('tab', { name: /^研究底稿/ }).click();
    const open = page.getByRole('button', { name: '复刻成样板', exact: true });
    const forged = await context.request.post(`${origin}/ops/api/creation/structural-templates/from-evidence`, {
      headers: { Origin: origin },
      data: { requestId: randomUUID(), workRef: evidenceRef, domainRef, materialRevision: '0'.repeat(64),
        steps: ['scene'], rawText: '浏览器原文锚点一' },
    });
    assert.equal(forged.status(), 422);
    await open.click();
    const dialog = page.getByRole('dialog', { name: '复刻成样板' });
    const previewRequest = page.waitForResponse(response => new URL(response.url()).pathname.endsWith('/structural-templates/replication-preview'));
    await dialog.getByRole('button', { name: '查看自动复刻输入' }).click();
    const response = await previewRequest;
    assert.equal(response.status(), 200);
    assert.equal(response.headers()['cache-control'], 'no-store');
    const preview = await response.json();
    const input = dialog.getByRole('region', { name: '自动复刻输入' });
    await input.locator('pre').nth(0).waitFor();
    assert.equal(await input.locator('pre').nth(0).textContent(), preview.system);
    assert.equal(await input.locator('pre').nth(1).textContent(), preview.prompt);
    assert.ok(preview.system.includes('# 样板复刻'));
    assert.ok(preview.prompt.includes('浏览器原文锚点一'));
    assert.ok(!preview.prompt.includes('浏览器匿名原声一'));
    assert.equal(preview.responseSchema.schema.additionalProperties, false);
    await dialog.getByRole('button', { name: '收起自动复刻输入' }).click();
    assert.equal(await input.count(), 0);
    await dialog.getByRole('button', { name: '＋ 场景' }).click();
    await dialog.getByRole('button', { name: '＋ 观点' }).click();
    await dialog.getByRole('button', { name: '保存待审核' }).click();
    const saved = await dialog.getByText(/已保存 YB-\d+，等待审核。/).textContent();
    const code = saved.match(/YB-\d+/)[0];
    const libraryHref = await dialog.getByRole('link', { name: '打开样板库' }).getAttribute('href');
    assert.ok(libraryHref);
    await page.reload();
    await page.getByRole('tab', { name: /^研究底稿/ }).click();
    await open.click();
    await dialog.getByRole('button', { name: '＋ 开头' }).click();
    await dialog.getByRole('button', { name: '保存待审核' }).click();
    await dialog.getByText(/这篇作品已经入库/).waitFor();
    assert.equal(await dialog.getByRole('link', { name: '打开样板库' }).count(), 0);
    await page.goto(new URL(libraryHref, origin).href);
    await page.getByRole('navigation',{name:'资产类型'}).getByRole('button',{name:'写法库'}).click();
    await page.getByRole('group',{name:'写法库'}).getByRole('button',{name:'样板库'}).click();
    const library = page.getByRole('region', { name: '样板库' });
    await library.getByRole('button', { name: code, exact: true }).click();
    await library.getByRole('link', { name: /查看来源作品/ }).waitFor();
    await library.getByText('结构：场景 → 观点', { exact: true }).waitFor();
    await library.getByRole('button', { name: '审核通过' }).click();
    await library.locator('p').filter({ hasText: /^已通过$/ }).waitFor();
    const items = await creationJson(`/structural-templates?domainRef=${domainRef}`);
    const derived = items.filter(item => item.evidenceSource?.workRef === evidenceRef);
    assert.equal(derived.length, 1);
    assert.deepEqual(derived[0].steps, ['scene', 'reflection']);
    assert.equal(derived[0].status, 'ok');
    assert.ok(!JSON.stringify(derived).includes('浏览器原文锚点一'));
    await screenshot('evidence-structural-template-approved');
    await page.goto(workUrl);
  });
  await step('没有外部请求、未授权模型执行或页面脚本错误',async()=>{
    assert.deepEqual(report.externalRequests,[]);assert.deepEqual(report.pageErrors,[]);
    assert.ok(report.requests.every(request=>!request.path.includes('/ai/requests')), 'no AI requests');
    assert.ok(report.requests.every(request=>!request.path.includes('/probes')),'no model/provider probe');
    const unexpected=report.failedRequests.filter(request=>!(request.method==='POST'&&request.path.endsWith('/save'))&&!request.error?.includes('ERR_ABORTED'));
    assert.deepEqual(unexpected,[]);report.finalRevision=(await envelope()).revision.id;
  });
  finished=true;
} catch(error) {
  report.overflowDiagnostics=await page.evaluate(()=>{
    const main=document.querySelector('main');if(!main)return [];
    const edge=main.getBoundingClientRect();
    const describe=node=>{const box=node.getBoundingClientRect(),style=getComputedStyle(node);return {tag:node.tagName,className:node.className,label:node.getAttribute('aria-label'),text:node.textContent?.slice(0,100),x:box.x,right:box.right,width:box.width,clientWidth:node.clientWidth,scrollWidth:node.scrollWidth,scrollLeft:node.scrollLeft,display:style.display,minWidth:style.minWidth,widthStyle:style.width,overflowX:style.overflowX,gridColumns:style.gridTemplateColumns,columns:style.columns};};
    return [...main.querySelectorAll('*')].filter(node=>{const box=node.getBoundingClientRect();return box.width>0&&(box.left<edge.left-1||box.right>edge.right+1||node.scrollWidth>node.clientWidth+1);}).slice(0,300).map(node=>({node:describe(node),parent:node.parentElement?describe(node.parentElement):null}));
  }).catch(()=>[]);
  await page.screenshot({path:path.join(directory,'failure.png')}).catch(()=>undefined);
  await writeFile(path.join(directory,'failure-body.txt'),await page.locator('body').innerText().catch(()=>''));
  report.error=String(error?.stack??error);throw error;
} finally {
  report.finished=finished;report.workUrl=workUrl;await writeFile(path.join(directory,'report.json'),JSON.stringify(report,null,2));await browser.close();
}
console.log(`WEB-REACT-001 content workbench real-chain proof: ${report.steps.length} steps passed`);
