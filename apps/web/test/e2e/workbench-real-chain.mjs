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
// Action geometry comes from the confirmed M2 source (ALIGN-MATERIAL-006), not from what the browser happens to report.
const m2Source = JSON.parse(await readFile(new URL('../../../../docs/design/lids/control-material.json', import.meta.url), 'utf8'));
const m2 = m2Source.parameters, m2geo = m2Source.geometry;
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
let exportedRecord;
let packageBytes;
const imageSection = () => page.getByRole('region', { name: '封面与内页' });
const stage = async (name, surface = page) => {
  const label = ({材料:'选题与材料',画布:'创作画布'})[name] ?? name;
  const id = ({'选题与材料':'desk','创作画布':'canvas','正文':'body','封面':'cover','内页':'inner','预览与导出':'export'})[label];
  await surface.locator('[data-view]:visible').first().waitFor();
  // Each attempt must let the previous click render before deciding: the desk's own 去稿件 button would
  // otherwise bounce the view straight back and burn the whole attempt budget.
  const arrive = async () => surface.locator(`[data-view="${id}"]:visible`).waitFor({timeout:2_000}).then(()=>true,()=>false);
  for (let attempt = 0; attempt < 5; attempt++) {
    if (await arrive()) return;
    // The desk and the body view hide the step menu; the desk returns through the current frame's 去稿件, the body reaches the image pages through its footer.
    const back = surface.locator('.desk .frame.sel').getByRole('button', {name:'去稿件',exact:true});
    if (await back.count()) { await robustClick(back); continue; }
    await openWritingTools(surface);
    const workflow = surface.locator('details:not([open]) > summary').filter({hasText:'创作步骤'});
    if (await workflow.count()) await robustClick(workflow);
    const button = surface.getByRole('navigation',{name:'创作步骤'}).getByRole('button').filter({hasText:label});
    if (await button.count()) { await robustClick(button); continue; }
    const cover = surface.getByRole('button', {name:'制作封面 →',exact:true});
    if (await cover.count()) {
      // The footer re-renders with save state; a click that lands may already have unmounted the button.
      await robustClick(cover);
      continue;
    }
  }
  await surface.locator(`[data-view="${id}"]:visible`).waitFor()
    .catch(async()=>{throw new Error(`cannot reach ${label} (url=${surface.url()}, alerts=${JSON.stringify(await surface.locator('[role="alert"]').allInnerTexts())})`);});
};
// Save-state renders replace the command row while the image canvases re-lay out, so Playwright's stability
// wait can time out on elements that are otherwise clickable. Dispatch the activation directly instead.
const robustClick = async locator => {
  const target = locator.first();
  try { await target.click({timeout:4_000}); }
  catch { if (await target.count()) await target.dispatchEvent('click').catch(() => undefined); }
};
// The desk is a zoomed, translated canvas, so a fixed offset from a box corner can land on an overlay.
// Walk the box and return a point whose innermost hit still belongs to the draggable element.
const draggableSpot = (box, selector) => page.evaluate(({box,selector}) => {
  for (let dy = 4; dy < box.height; dy += 6) for (let dx = 4; dx < box.width; dx += 6) {
    const element = document.elementFromPoint(box.x + dx, box.y + dy);
    if (!element?.closest(selector)) continue;
    if (element.closest('button, input, select, textarea, [contenteditable="true"]')) continue;
    return {x: box.x + dx, y: box.y + dy};
  }
  return null;
}, {box,selector});
const openWritingTools = async (surface = page) => {
  const summary = surface.locator('details:not([open]) > summary[aria-label^="写稿工具"]:visible').first();
  if (await summary.count()) await robustClick(summary);
};
const save = async (surface = page) => {
  await openWritingTools(surface);
  await robustClick(surface.getByRole('button', {name:'保存',exact:true}));
  // 写稿工具 only exists inside the body editor; the canvas and image views report the same state in the command row.
  await until(async()=>await surface.locator('summary[aria-label="写稿工具，已保存"]:visible').count()>0
    ||await surface.locator('[role="status"]:visible').filter({hasText:/^已保存$/}).count()>0,'save is confirmed');
};
const envelope = async () => {
  const response = await context.request.get(`${origin}/ops/api/creation/works/${workId}`);
  assert.equal(response.status(),200); return response.json();
};
// CREATION-ASSETS-001 S1a read-backs: what the page claims is compared with what the server stored.
const creationJson = async path => {
  const response = await context.request.get(`${origin}/ops/api/creation${path}`);
  assert.equal(response.status(),200,path); return response.json();
};
// The workbench's dropdowns are the shared SelectField: a combobox button that opens a listbox. `choice` is the option's
// visible text (a string is matched from its start), a RegExp, or the option's position (a number).
const choose = async (trigger, choice) => {
  // The menu closes when an ancestor of its trigger scrolls, and a scroll event arrives a frame after the scroll itself:
  // bring the trigger into view and let that event pass first, or it would close the menu that the click just opened.
  await trigger.scrollIntoViewIfNeeded();
  await trigger.page().evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  await trigger.click();
  const menu = trigger.page().getByRole('listbox', { name: await trigger.getAttribute('aria-label'), exact: true });
  const options = menu.getByRole('option');
  const wanted = typeof choice === 'string' ? new RegExp('^' + choice.replace(/[.*+?^$|(){}[\]\\]/g, '\\$&')) : choice;
  await (typeof choice === 'number' ? options.nth(choice) : options.filter({ hasText: wanted }).first()).click();
  await menu.waitFor({ state: 'detached' });
};
// The visible name of the fixture account, as the 所属账号 dropdown lists it.
const fixtureAccountName = async () => (await creationJson(`/accounts?domainRef=${domainRef}`)).items.find(item => item.accountRef === accountRef).accountName;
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
async function assertWholeEditPreview() {
  const canvas=imageSection().locator('figure canvas').last();await canvas.scrollIntoViewIfNeeded();
  const bounds=await canvas.boundingBox(),viewport=page.viewportSize();assert.ok(bounds&&viewport);
  report.editPreviewBounds??=[];report.editPreviewBounds.push({viewport,bounds});
  assert.ok(bounds.height<=viewport.height*0.65+1,'single editor preview is bounded by available viewport');
  assert.ok(Math.abs(bounds.width/bounds.height-0.75)<0.01,'preview preserves full 3:4 artwork ratio');
  assert.ok(bounds.y>=0&&bounds.y+bounds.height<=viewport.height+1,'entire edit preview fits within visible viewport');
}
async function assertHorizontalReachability(locator, description) {
  await locator.scrollIntoViewIfNeeded();
  const bounds=await locator.boundingBox(),viewport=page.viewportSize();assert.ok(bounds&&viewport,`${description} has a layout box`);
  assert.ok(bounds.x>=-0.5,`${description} left edge ${bounds.x} must be inside the viewport`);
  assert.ok(bounds.x+bounds.width<=viewport.width+0.5,`${description} right edge ${bounds.x+bounds.width} must be inside the viewport`);
  const containers=await page.evaluate(()=>[document.documentElement,document.querySelector('.v7-app'),document.querySelector('main')].filter(Boolean).map(node=>({name:node.tagName,client:node.clientWidth,scroll:node.scrollWidth,left:node.scrollLeft})));
  for(const container of containers){assert.equal(container.left,0,`${description}: ${container.name} must not be horizontally shifted`);assert.ok(container.scroll<=container.client+1,`${description}: ${container.name} must not contain clipped horizontal page overflow (${container.scroll}/${container.client})`);}
}
async function assertPrimaryContrast(locator, width, phase='default') {
  const colors=await locator.evaluate(node=>({background:getComputedStyle(node).backgroundColor,foreground:getComputedStyle(node).color}));
  const channels=value=>value.match(/[\d.]+/g).map(Number);
  const background=channels(colors.background),foreground=channels(colors.foreground);
  assert.ok(background.length===3||background[3]===1,'enabled primary button must have an opaque fill');
  const luminance=rgb=>rgb.slice(0,3).map(value=>{const normalized=value/255;return normalized<=0.04045?normalized/12.92:((normalized+0.055)/1.055)**2.4;}).reduce((sum,value,index)=>sum+value*[0.2126,0.7152,0.0722][index],0);
  const values=[luminance(background),luminance(foreground)].sort((a,b)=>b-a),contrast=(values[0]+0.05)/(values[1]+0.05);
  assert.ok(contrast>=4.5,`primary action contrast ${contrast} must be at least 4.5:1`);
  report.primaryContrast??=[];report.primaryContrast.push({width,phase,...colors,contrast});
}

async function v8Style(locator) {
  return locator.evaluate(node=>{
    const style=getComputedStyle(node),before=getComputedStyle(node,'::before'),matrix=new DOMMatrixReadOnly(style.transform);
    return {family:node.getAttribute('data-action-button'),variant:node.getAttribute('data-variant'),disabled:node.matches(':disabled'),busy:node.getAttribute('aria-busy'),focusVisible:node.matches(':focus-visible'),active:node.matches(':active'),clientWidth:node.clientWidth,
      background:style.backgroundColor,backgroundImage:style.backgroundImage,color:style.color,borderWidth:style.borderTopWidth,borderStyle:style.borderTopStyle,borderColor:style.borderTopColor,radius:style.borderRadius,shadow:style.boxShadow,outlineStyle:style.outlineStyle,outlineWidth:style.outlineWidth,outlineColor:style.outlineColor,shift:[matrix.m41,matrix.m42],transition:style.transitionDuration,
      before:{display:before.display,width:parseFloat(before.width),size:before.backgroundSize,image:before.backgroundImage,mask:before.maskImage,transition:before.transitionDuration,timing:before.transitionTimingFunction},
      cells:[...node.querySelectorAll('[aria-hidden="true"] > i')].map(cell=>{const s=getComputedStyle(cell);return {width:s.width,height:s.height,animation:s.animationName,duration:s.animationDuration,timing:s.animationTimingFunction,delay:s.animationDelay,opacity:s.opacity};})};
  });
}
async function recordV8(state,locator) {
  const style=await v8Style(locator);report.v8Actions??=[];report.v8Actions.push({state,...style});await screenshot(`v8-action-${state}`);return style;
}
function shadowHas(style,value) { assert.ok(style.shadow.includes(value),`expected shadow ${value}, got ${style.shadow}`); }
async function assertV8DisabledAction(locator) {
  await locator.scrollIntoViewIfNeeded();const style=await recordV8('disabled-missing-content',locator);
  assert.equal(style.family,'v8');assert.equal(style.disabled,true);assert.equal(style.borderStyle,'dashed');assert.equal(style.shadow,'none');assert.equal(style.before.display,'none');assert.match(style.backgroundImage,/conic-gradient/);assert.deepEqual(style.shift,[0,0]);
  const before=report.requests.filter(item=>item.method==='POST'&&item.path.endsWith('/exports')).length,box=await locator.boundingBox();assert.ok(box);
  await page.mouse.click(box.x+box.width/2,box.y+box.height/2);
  await remains(()=>report.requests.filter(item=>item.method==='POST'&&item.path.endsWith('/exports')).length===before,'disabled missing-content action cannot issue a freeze',200);
}
async function tabTo(locator) {
  for(let index=0;index<100;index++){await page.keyboard.press('Tab');if(await locator.evaluate(node=>document.activeElement===node))return;}
  throw new Error('Keyboard could not reach the actual V8 action');
}
async function assertV8EnabledActionStates(locator) {
  const idle=`${m2.buttonShadow}px ${m2.buttonShadow}px 0px 0px`,lifted=`${m2.buttonShadow+m2.hoverLift}px ${m2.buttonShadow+m2.hoverLift}px 0px 0px`;
  await page.emulateMedia({reducedMotion:'no-preference'});await locator.scrollIntoViewIfNeeded();await page.mouse.move(0,0);
  // A hover transition from the previous state can still be running on a slow runner; measure the idle state once it has settled.
  await until(async()=>{const s=await v8Style(locator);return s.shift[0]===0&&s.shadow.includes(idle);},'the idle state settles before it is measured');
  let style=await recordV8('default',locator);assert.equal(style.family,'v8');assert.equal(style.variant,'primary');assert.equal(style.background,'rgb(198, 50, 20)');assert.equal(style.radius,'0px');assert.equal(style.borderWidth,'2px');assert.equal(style.borderColor,'rgb(11, 15, 18)');shadowHas(style,idle);
  assert.equal(style.before.width,m2.buttonTail,'M2 primary keeps a fixed right-edge texture strip');assert.equal(style.before.size,`${m2.buttonPitch}px ${m2.buttonPitch}px`);assert.match(style.before.image,/conic-gradient/);assert.match(style.before.image,new RegExp(String(m2.buttonOpacity).replace('.','\\.')));assert.match(style.before.mask,/linear-gradient/);
  await locator.hover();await until(async()=>{const s=await v8Style(locator);return s.shift[0]===-m2.hoverLift&&s.shadow.includes(lifted);},'M2 hover lifts the primary action');style=await recordV8('hover',locator);assert.deepEqual(style.shift,[-m2.hoverLift,-m2.hoverLift]);shadowHas(style,lifted);assert.equal(style.before.width,m2.buttonTail,'hover does not widen the texture strip');
  const freezes=()=>report.requests.filter(item=>item.method==='POST'&&item.path.endsWith('/exports')).length,before=freezes();
  try {
    await page.mouse.down();await until(async()=>{const s=await v8Style(locator);return s.shift[0]===m2.pressDepth&&s.shadow==='none';},'held mouse press sinks the action by pressDepth and drops the shadow');style=await recordV8('held-mouse-press',locator);assert.equal(style.active,true);assert.deepEqual(style.shift,[m2.pressDepth,m2.pressDepth]);assert.equal(style.shadow,'none');
  } finally {await page.mouse.move(0,0);await page.mouse.up();}
  assert.equal(freezes(),before,'moving off before release cancels the real export action');
  await tabTo(locator);await until(async()=>{const s=await v8Style(locator);return s.focusVisible&&s.outlineStyle==='solid'&&s.shadow.includes(idle);},'native keyboard focus shows the retained visible button focus once the idle shadow has settled');style=await recordV8('keyboard-focus',locator);assert.equal(style.outlineStyle,'solid');assert.equal(style.outlineWidth,'2px');assert.notEqual(style.outlineColor,'rgba(0, 0, 0, 0)');shadowHas(style,idle);
  await locator.hover();await until(async()=>{const s=await v8Style(locator);return s.shift[0]===-m2.hoverLift&&s.shadow.includes(lifted);},'focused hover keeps the lift');style=await recordV8('focus-hover',locator);assert.equal(style.focusVisible,true);assert.equal(style.outlineStyle,'solid');shadowHas(style,lifted);
  await page.mouse.move(0,0);
  try {
    await page.keyboard.down('Space');await until(async()=>{const s=await v8Style(locator);return s.shift[0]===m2.pressDepth&&s.shadow==='none';},'held keyboard press sinks the action and drops the shadow');style=await recordV8('focus-held-keyboard-press',locator);assert.equal(style.focusVisible,true);assert.equal(style.active,true);assert.equal(style.shadow,'none');assert.equal(style.outlineStyle,'solid');
    await page.keyboard.press('Tab');
  } finally {await page.keyboard.up('Space');}
  assert.equal(freezes(),before,'moving keyboard focus before release cancels the real export action');
  await page.emulateMedia({reducedMotion:'reduce'});await locator.hover();style=await recordV8('reduced-motion',locator);assert.equal(style.transition,'0s');assert.equal(style.before.transition,'0s');assert.deepEqual(style.shift,[0,0],'reduced motion removes the displacement');await page.mouse.move(0,0);
}
async function generateWithV8BusyProof(locator) {
  const pattern='**/ops/api/creation/works/*/exports';let release,freezeEntered=false,handlerFinished=false,routeError,actionError;
  const gate=new Promise(resolve=>{release=resolve;});
  const handler=async route=>{try{const response=await route.fetch();freezeEntered=true;await gate;await route.fulfill({response});}catch(error){routeError=error;}finally{handlerFinished=true;}};
  await page.route(pattern,handler);
  try {
    const count=()=>report.requests.filter(item=>item.method==='POST'&&item.path.endsWith('/exports')).length,before=count();
    await locator.click();await until(()=>freezeEntered,'actual export freeze request reaches the isolated server');await until(async()=>{const s=await v8Style(locator);return s.busy==='true'&&s.cells.length===4;},'busy is backed by the actual held freeze response');
    let style=await recordV8('busy-reduced-motion',locator);assert.equal(style.disabled,true);assert.equal(style.before.display,'block');assert.equal(style.before.width,m2.buttonPitch,'busy keeps one lattice cell');assert.match(style.before.image,/conic-gradient/);assert.match(style.before.image,new RegExp(String(m2geo.secondaryMosaicInkOpacity).replace('.','\\.')));assert.equal(style.cells.length,4);assert.ok(style.cells.every(cell=>cell.animation==='none'&&cell.opacity==='1'));
    await page.emulateMedia({reducedMotion:'no-preference'});style=await recordV8('busy-four-discrete-cells',locator);assert.ok(style.cells.every(cell=>cell.animation!=='none'&&cell.duration==='0.8s'&&/steps\(1\)|step-end/.test(cell.timing)));assert.deepEqual(style.cells.map(cell=>cell.delay),['0s','0.2s','0.4s','0.6s']);
    await locator.hover();assert.equal((await v8Style(locator)).before.width,m2.buttonPitch,'busy retains one lattice cell instead of expanding on hover');const box=await locator.boundingBox();assert.ok(box);await page.mouse.click(box.x+box.width/2,box.y+box.height/2);await page.keyboard.press('Enter');await remains(()=>count()===before+1,'busy native-disabled action cannot send a duplicate freeze',200);
  } catch(error) {actionError=error;} finally {await page.emulateMedia({reducedMotion:'reduce'});release();if(freezeEntered)await until(()=>handlerFinished,'held freeze response is fulfilled before removing its route');await page.unroute(pattern,handler);}
  if(routeError)report.v8RouteError=String(routeError);
  if(actionError)throw actionError;
  if(routeError)throw routeError;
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
    assert.ok(resources.every(url=>!url.includes('WorkbenchPage')&&!url.includes('noto-sans-sc')));
    report.settingsResources=resources.map(url=>new URL(url).pathname);
  });
  await step('创作入口建立真实服务器作品并保存正文',async()=>{
    await page.goto(`${origin}/ops/creation`);assert.equal(new URL(page.url()).pathname,'/ops/creation');
    const domainPicker=page.getByLabel('创作领域',{exact:true});await until(async()=>(await domainPicker.getAttribute('aria-disabled'))!=='true','creation domains loaded');await domainPicker.click();await page.getByRole('navigation',{name:'可选创作领域'}).getByRole('button').first().click();await until(async()=>new URL(page.url()).searchParams.get('domain')===domainRef,'chosen fixture domain');await page.getByLabel('新选题标题').fill('作业启动');
    await page.getByRole('button',{name:'建立选题',exact:true}).click();await page.getByLabel('正文标题').waitFor();
    workId=new URL(page.url()).searchParams.get('work');assert.ok(workId);workUrl=page.url();report.workId=workId;
    await page.getByRole('button',{name:'＋ 继续写一段',exact:true}).click();await page.getByLabel('正文第 1 段').fill('先把练习本放到桌上。');
    await page.locator('summary').filter({hasText:'账号与衔接设置'}).first().click();await choose(page.getByRole('combobox',{name:'所属账号',exact:true}),await fixtureAccountName());await save();
    const saved=await envelope();assert.equal(saved.revision.document.title,'作业启动');assert.equal(saved.revision.document.accountRef,accountRef);assert.equal(saved.revision.document.paragraphs.length,1);
    await screenshot('workbench-1440-topic');
  });
  await step('正文中文组字提交一次撤销和重做，取消组字不改变历史', async () => {
    const body = page.getByLabel('正文第 1 段', { exact: true });
    const original = await body.inputValue();
    await openWritingTools(page);
    const undo = page.getByRole('button', { name: '撤销', exact: true });
    const redo = page.getByRole('button', { name: '重做', exact: true });
    const input = await context.newCDPSession(page);
    const compose = text => input.send('Input.imeSetComposition', {
      text, selectionStart: text.length, selectionEnd: text.length,
    });
    const selectAll = async () => {
      await body.focus();
      await body.press('ControlOrMeta+A');
    };
    try {
      await selectAll();
      await compose('zhong');
      await compose('zhongwen');
      assert.equal(await body.inputValue(), 'zhongwen');
      assert.equal(await undo.isDisabled(), true);
      await input.send('Input.insertText', { text: '中文' });
      assert.equal(await body.inputValue(), '中文');
      await undo.click();
      assert.equal(await body.inputValue(), original);
      await selectAll();
      await compose('quxiao');
      assert.equal(await redo.isDisabled(), true);
      await compose('');
      assert.equal(await body.inputValue(), original);
      await redo.click();
      assert.equal(await body.inputValue(), '中文');
      await undo.click();
      assert.equal(await body.inputValue(), original);
      await save();
    } finally {
      await input.detach();
    }
  });
  await step('创作归属运营，三个工作分区共用同一导航，稿件步骤按需展开', async()=>{
    const primary=page.getByRole('navigation',{name:'一级导航'});
    assert.deepEqual(await primary.locator('.v7-nav-zh').allTextContents(),['雷达','主题图谱','语料','洞察','采集','运营']);
    assert.equal(await primary.getByRole('link',{name:/运营/}).getAttribute('aria-current'),'page');
    const sidebar=page.getByRole('complementary',{name:'运营导航'});
    const activeGroup=sidebar.locator('[data-active-parent="true"]');
    assert.equal(await activeGroup.getByRole('link',{name:'创作',exact:true}).count(),1);
    assert.equal(await activeGroup.getByRole('link',{name:'我的创作',exact:true}).getAttribute('aria-current'),'page');
    assert.equal(await sidebar.getByRole('link',{name:'数据',exact:true}).count(),1);
    assert.equal(await page.getByRole('navigation',{name:'创作页面'}).count(),0);
    assert.equal(await page.getByRole('group',{name:'写稿内容'}).count(),0);
    assert.match(await page.getByRole('navigation',{name:'当前位置'}).innerText(),/创作/);
    assert.equal(await page.getByRole('button',{name:'资产库',exact:true}).count(),1);
    assert.equal(await page.getByRole('navigation',{name:'创作步骤'}).isVisible(),false);
    await screenshot('creation-navigation-hierarchy');
  });
  await step('V8 缺正文与图页时的真实禁用态与请求边界',async()=>{await stage('预览与导出');await assertV8DisabledAction(imageSection().getByRole('button',{name:'保存并生成图文包',exact:true}));});
  await step('封面和四张内页：模板配色对齐、自有图片裁切、稳定排序与撤销',async()=>{
    await stage('封面');const area=imageSection();assert.equal(await area.getAttribute('data-step'),'cover');await area.getByRole('button',{name:'添加封面',exact:true}).click();
    await area.getByRole('button',{name:'预览带入正文标题'}).click();assert.equal(await area.getByLabel('图页标题').inputValue(),'');
    await area.getByRole('button',{name:'确认带入标题'}).click();await until(async()=>await area.getByLabel('图页标题').inputValue()==='作业启动','confirmed title imported');assert.equal(await area.getByLabel('图页标题').inputValue(),'作业启动');
    await area.getByRole('button',{name:'撤销标题带入'}).click();await until(async()=>await area.getByLabel('图页标题').inputValue()==='','title import undone');assert.equal(await area.getByLabel('图页标题').inputValue(),'');
    await area.getByRole('button',{name:'预览带入正文标题'}).click();await area.getByRole('button',{name:'确认带入标题'}).click();
    await area.getByLabel('副标题').fill('先开始两分钟');await area.getByRole('button',{name:/留白大字/}).click();
    await area.getByRole('button',{name:'配色：鼠尾草绿',exact:true}).click();await choose(area.getByRole('combobox',{name:'图页文字对齐',exact:true}),'居中');
    await assertWholeEditPreview();await screenshot('workbench-1440-cover');await stage('内页');assert.equal(await area.getAttribute('data-step'),'inner');const firstInner = area.getByRole('button', { name: /添加内页/ });
    await firstInner.waitFor();
    assert.equal(await firstInner.count(), 1, 'one add action when there are no inner pages');
    await firstInner.click();
    await area.getByRole('navigation', { name: '图页顺序' }).waitFor();
    const definitions=[['观点','把开始缩小','先把练习本放到桌上。'],['原声','听见真实困难','困难常常在第一步。'],['步骤','今天可以这样做','放好练习本。'],['观点','给家庭留出缓冲','允许短暂停顿。']];
    for(const [index,[kind,title,body]] of definitions.entries()){if(index)await area.getByRole('button',{name:`添加${kind}页`,exact:true}).click();await area.getByLabel('图页标题').fill(title);await area.getByLabel(kind==='步骤'?'步骤 1':'文案 1',{exact:true}).fill(body);}
    const dataUrl=await page.evaluate(()=>{const canvas=document.createElement('canvas');canvas.width=640;canvas.height=400;const ctx=canvas.getContext('2d');ctx.fillStyle='#d8e6ca';ctx.fillRect(0,0,640,400);ctx.fillStyle='#42683f';ctx.fillRect(80,50,220,300);ctx.fillStyle='#e4b24b';ctx.beginPath();ctx.arc(450,200,100,0,Math.PI*2);ctx.fill();return canvas.toDataURL('image/png');});
    await area.getByText('自有图片与裁切',{exact:false}).click();await area.getByLabel('自有图片').setInputFiles({name:'synthetic-own-image.png',mimeType:'image/png',buffer:Buffer.from(dataUrl.split(',')[1],'base64')});
    await area.getByText('自有图片已上传；保存作品后保留图片关联').waitFor();
    await area.getByLabel('裁切宽度').fill('80');await area.getByLabel('横向位置').fill('10');await save();
    const before=(await envelope()).revision.document.pages;const ids=before.map(item=>item.id);
    await area.getByRole('button',{name:'上移',exact:true}).click();await save();
    assert.deepEqual((await envelope()).revision.document.pages.map(item=>item.id),[ids[0],ids[1],ids[2],ids[4],ids[3]]);
    await area.getByRole('button',{name:'撤销图页编辑'}).click();await save();assert.deepEqual((await envelope()).revision.document.pages.map(item=>item.id),ids);
    await area.getByRole('button',{name:'删除此页'}).click();await area.getByRole('button',{name:'恢复删除页'}).click();await save();
    assert.deepEqual((await envelope()).revision.document.pages.map(item=>item.id),ids);
    await assertWholeEditPreview();
    const previewAction=area.getByRole('button',{name:/整组预览/}),previewStyle=await recordV8('inner-preview-upper-style-precedence',previewAction);
    assert.equal(previewStyle.family,'v8');assert.equal(previewStyle.variant,'primary');assert.equal(previewStyle.background,'rgb(198, 50, 20)');assert.equal(previewStyle.color,'rgb(255, 255, 255)');assert.equal(previewStyle.borderWidth,'2px');assert.equal(previewStyle.borderColor,'rgb(11, 15, 18)','Workbench parent rules cannot turn the V8 action into a white one-pixel form button');
    await screenshot('workbench-1440-image-edit');
  });
  await step('材料桌搜索并把原笔记与评论放进选题框',async()=>{
    await stage('材料');
    await page.getByRole('button',{name:'找材料',exact:true}).click();
    const shelf=page.getByRole('complementary',{name:'找材料'});await shelf.waitFor();
    for(const kind of ['原笔记','评论']){
      await shelf.getByRole('group',{name:'材料类型'}).getByRole('button',{name:kind,exact:true}).click();
      await until(async()=>await shelf.getByRole('button',{name:'放进框',exact:true}).count()>0,`${kind} listed on the shelf`);
      const before=(await envelope()).revision.document.excerpts.length;
      await shelf.getByRole('button',{name:'放进框',exact:true}).first().click();
      // 已在这个框里 marks a source reference, and one note's title and body share it; the stored excerpt is the real signal.
      await until(async()=>(await envelope()).revision.document.excerpts.length>before,`${kind} placed into the frame`);
    }
    // The desk view autosaves; it has no 保存 button of its own.
    await until(async()=>{const current=(await envelope()).revision.document;return current.excerpts.length===2&&current.canvas.length===2;},'material desk placements reach the server');
    const doc=(await envelope()).revision.document;assert.ok(doc.excerpts.every(item=>item.selectedText));
    report.deskPlacement={excerpts:doc.excerpts.map(item=>item.citation.sourceKind),canvas:doc.canvas.length};
    await screenshot('workbench-desk-placed');
  });
  await step('拖动选题框与材料卡后位置写回服务器，刷新仍在原位',async()=>{
    await stage('材料');
    const frame=()=>page.getByLabel('选题框：作业启动');
    await frame().waitFor();
    const head=frame().locator('.frame-head');await head.waitFor();const headBox=await head.boundingBox();assert.ok(headBox);
    // Press a spot that belongs to the header itself: the title inside it is a contenteditable field and never starts a drag.
    const press=await draggableSpot(headBox,'.frame-head');assert.ok(press,'the frame header exposes a draggable spot');
    const frameSaved=page.waitForResponse(response=>new URL(response.url()).pathname==='/ops/api/creation/desk/positions'&&response.request().method()==='POST');
    await page.mouse.move(press.x,press.y);await page.mouse.down();await page.mouse.move(press.x+110,press.y+70,{steps:8});await page.mouse.up();
    assert.equal((await frameSaved).status(),200);
    const savedFrame=(await creationJson(`/desk/positions?domainRef=${domainRef}`)).items.find(item=>item.workId===workId);assert.ok(savedFrame);
    const card=frame().locator('[data-card]').first();const cardBox=await card.boundingBox();assert.ok(cardBox);
    const cardPress=await draggableSpot(cardBox,'[data-card]');assert.ok(cardPress,'the material card exposes a draggable spot');
    const cardSaved=page.waitForResponse(response=>new URL(response.url()).pathname==='/ops/api/creation/desk/card-positions'&&response.request().method()==='POST');
    await page.mouse.move(cardPress.x,cardPress.y);await page.mouse.down();await page.mouse.move(cardPress.x+80,cardPress.y+60,{steps:8});await page.mouse.up();
    assert.equal((await cardSaved).status(),200);
    const savedCard=(await creationJson(`/desk/card-positions?domainRef=${domainRef}`)).items.find(item=>item.workId===workId);assert.ok(savedCard);
    await page.reload();await stage('材料');
    const restored=frame();await restored.waitFor();
    const left=await restored.evaluate(element=>Number.parseFloat(getComputedStyle(element).left));
    assert.ok(Math.abs(left-savedFrame.x)<1,'saved frame position is restored after reload');
    report.deskPositions={frame:savedFrame,card:savedCard,reloadedLeft:left};
    await screenshot('workbench-desk-arranged');
  });

  await step('画布自己的表达一次放入正文和指定图页，稳定引用可回查',async()=>{
    await stage('画布');const cards=page.locator('article').filter({has:page.getByRole('button',{name:'回到出处 ↗',exact:true})});
    await until(async()=>await cards.count()===2,'both persisted excerpt cards have rendered');
    assert.equal(await cards.count(),2);
    for(let index=0;index<2;index++){
      const card=cards.nth(index);await card.getByRole('textbox',{name:/我的表达/}).fill(index===0?'先把练习本放到桌上。':'先做两分钟，再决定下一步。');
      await card.getByRole('button',{name:'放入正文 / 指定图页 →',exact:true}).click();const dialog=page.getByRole('dialog',{name:'放入作品'});
      await dialog.getByLabel('指定内页',{exact:true}).check();await choose(dialog.getByRole('combobox',{name:'放入图页位置',exact:true}),index+1);await dialog.getByRole('button',{name:'确认放入',exact:true}).click();await dialog.waitFor({state:'detached'});
    }
    await save();const doc=(await envelope()).revision.document;assert.equal(doc.paragraphs.length,3);assert.equal(doc.uses.filter(item=>item.target.kind==='paragraph').length,2);assert.equal(doc.uses.filter(item=>item.target.kind==='pageBlock').length,2);
    await cards.first().getByRole('button',{name:'回到出处 ↗',exact:true}).click();
    await until(async()=>await page.locator('[data-view="desk"]').count()===1,'citation backlink returns to the materials desk');
    const focused=page.getByRole('region',{name:'来源原文'});await focused.waitFor();assert.ok((await focused.innerText()).length>0);await screenshot('workbench-source-backlink');
  });
  await step('来源原文可从材料桌收起，材料卡保留原文与来源',async()=>{
    const focused=page.getByRole('region',{name:'来源原文'});
    if(await focused.count()){await focused.getByRole('button',{name:'收起原文',exact:true}).click();await focused.waitFor({state:'detached'});}
    // 展开原文 only appears once the card owns focus; the immersive desk hides it on idle cards.
    const card=page.getByLabel(/^原笔记：/).first();await card.focus();await card.getByRole('button',{name:'展开原文',exact:true}).click();
    const source=page.getByRole('region',{name:'原文与来源'});await source.waitFor();assert.ok((await source.innerText()).length>0);
    await source.getByRole('button',{name:'收起编辑',exact:true}).click();
    report.citationNavigation={cards:await page.getByLabel(/^原笔记：/).count()};await screenshot('workbench-source-backlink-navigation');
  });
  await step('正文标签保存后重开，图组和引用完整恢复',async()=>{
    await stage('正文');await page.getByLabel('确认发布标签').fill('家庭养育 作业启动');await page.getByLabel('确认发布标签').blur();await save();
    await page.reload();await page.getByLabel('正文第 1 段').waitFor();assert.equal(await page.getByLabel('确认发布标签').inputValue(),'家庭养育 作业启动');
    const doc=(await envelope()).revision.document;assert.equal(doc.pages.length,5);assert.equal(doc.excerpts.length,2);assert.equal(doc.uses.length,4);assert.ok(doc.pages.some(item=>item.assetId));
    report.persistedPageIds=doc.pages.map(item=>item.id);
  });
  await step('正文修改后刷新仍定位关联图页，采用一页保留其他手改',async()=>{
    const doc=(await envelope()).revision.document;
    // 放入作品 may target a paragraph the dialog creates on the spot, so pair the uses by canvas card rather than assuming 正文第 1 段.
    const paragraphUse=doc.uses.find(use=>use.target.kind==='paragraph'&&doc.uses.some(item=>item.target.kind==='pageBlock'&&item.canvasId===use.canvasId));
    assert.ok(paragraphUse,'a canvas card placed into the body also names a page block');
    const linked=doc.uses.find(item=>item.target.kind==='pageBlock'&&item.canvasId===paragraphUse.canvasId);
    const paragraphIndex=doc.paragraphs.findIndex(item=>item.id===paragraphUse.target.paragraphId);assert.ok(paragraphIndex>=0);
    const paragraphLabel=`正文第 ${paragraphIndex+1} 段`,bodyText='先把练习本放好，只做眼前这一小步。';
    const targetPage=doc.pages.find(item=>item.id===linked.target.pageId),other=doc.pages.find(item=>item.kind==='steps');
    await page.getByLabel(paragraphLabel).fill(bodyText);await save();await page.reload();await page.getByLabel(paragraphLabel).waitFor();await stage('内页');
    await imageSection().getByRole('navigation',{name:'图页顺序'}).getByRole('button').filter({hasText:targetPage.title}).click();
    await imageSection().getByRole('button',{name:'带入这一段',exact:true}).waitFor();await imageSection().getByRole('button',{name:'带入这一段',exact:true}).click();await save();
    const after=(await envelope()).revision.document;assert.equal(after.pages.find(item=>item.id===targetPage.id).blocks.find(item=>item.id===linked.target.blockId).text,bodyText);assert.deepEqual(after.pages.find(item=>item.id===other.id),other);
    await screenshot('workbench-a09-persisted-update');
  });
  await step('保存实际提交后断开回执：未确认、无自动重试、GET 核实原编号',async()=>{
    await stage('正文');let intercepted=false;let originalId;let committed;
    const pattern='**/ops/api/creation/works/*/save';
    await page.route(pattern,async route=>{if(intercepted)return route.continue();intercepted=true;originalId=route.request().postDataJSON().requestId;committed=await route.fetch();assert.equal(committed.status(),200);await route.abort('connectionreset');});
    await page.getByLabel('正文第 2 段').fill('先做两分钟，再给自己一次选择。');await openWritingTools();await page.getByRole('button',{name:'保存',exact:true}).click();
    await page.getByRole('button',{name:'沿用原请求重试',exact:true}).waitFor();const count=report.requests.filter(item=>item.method==='POST'&&item.path.endsWith('/save')).length;
    await remains(()=>report.requests.filter(item=>item.method==='POST'&&item.path.endsWith('/save')).length===count,'unknown save must not auto resend');
    assert.ok(await page.locator('summary[aria-label="写稿工具，结果未确认"]').count());
    await page.getByRole('button',{name:'沿用原请求重试',exact:true}).click();await page.locator('summary[aria-label="写稿工具，已保存"]').waitFor();
    assert.ok(report.requests.some(item=>item.method==='GET'&&item.path===`/ops/api/creation/requests/${originalId}`));
    assert.equal(report.requests.filter(item=>item.method==='POST'&&item.path.endsWith('/save')).length,count,'GET receipt avoids duplicate POST after committed save');
    await page.unroute(pattern);report.saveReconciledRequestId=originalId;await screenshot('workbench-after-unknown-save-recovery');
  });
  await step('实际冻结版本、完整五页 PNG 和发布 ZIP 校验',async()=>{
    await stage('预览与导出');const area=imageSection();assert.equal(await area.getAttribute('data-step'),'export');
    await until(async()=>await area.getByRole('button',{name:'保存并生成图文包',exact:true}).isEnabled(),'all five target-pixel previews and export checks ready',45_000);
    const exportAction=area.getByRole('button',{name:'保存并生成图文包',exact:true});await assertV8EnabledActionStates(exportAction);await screenshot('workbench-1440-complete-preview');await generateWithV8BusyProof(exportAction);
    await area.getByText('图文包已生成，可下载',{exact:true}).waitFor({timeout:60_000});assert.equal(await area.getByText('作品有新编辑。生成新版图文包后下载；历史包保留生成时的内容。',{exact:true}).count(),0,'save receipt alone must not be reported as a new edit after export');const history=area.locator('details').filter({has:page.getByText(/已生成与中断的图文包/)});assert.ok(await history.getAttribute('open')!==null);
    packageBytes=await download(area.getByRole('link',{name:'重新下载图文包',exact:true}).first(),'creation-package.zip');
    const entries=inspectZip(packageBytes);assert.deepEqual(entries.map(entry=>entry.name),['正文.txt','01-封面.png','02-内页.png','03-内页.png','04-内页.png','05-内页.png']);
    const current=await envelope();exportedRecord=current.exports.find(record=>record.state==='complete');assert.ok(exportedRecord);assert.equal(exportedRecord.rendererVersion,'creation-renderer.v3');
    assert.ok(exportedRecord.fontVersion.includes('ed05125987c35ee57be16be7242568f1d516fbf497bc0ef4161499ca9e8d8fce'));
    const body=entries[0].content.toString('utf8');assert.ok(body.startsWith('作业启动'));assert.ok(body.includes('家庭养育'));assert.ok(body.includes('作业启动'));
    for(const paragraph of current.revision.document.paragraphs)assert.ok(body.includes(paragraph.text));
    for(const excerpt of current.revision.document.excerpts)assert.ok(!body.includes(excerpt.id)&&!body.includes(excerpt.citation.sourceRef),'no internal citation metadata');
    assert.ok(!body.includes('content-workbench.v1')&&!body.includes('rendererVersion'));
    for(const entry of entries.slice(1)){const info=inspectPng(entry.content);await writeFile(path.join(directory,entry.name),entry.content);report.artifacts.push({name:entry.name,...info});}
    assert.equal(createHash('sha256').update(packageBytes).digest('hex'),exportedRecord.packageSha256);report.exportId=exportedRecord.id;report.exportRevision=exportedRecord.revisionId;
    const single=await download(area.getByRole('link',{name:'下载第 1 张 PNG',exact:true}).first(),'single-cover.png');assert.ok(single.equals(entries[1].content));inspectPng(single);
  });
  await step('单页独立冻结生成，不借用可变编辑器内容',async()=>{
    const area=imageSection();await area.getByRole('button',{name:/放大封面：/}).click();const inspection=area.getByRole('dialog');await inspection.getByRole('button',{name:'保存并生成此页 PNG',exact:true}).click();
    await area.getByText('单页 PNG 已生成，可在下方下载；其余图页可继续生成图文包',{exact:true}).first().waitFor({timeout:60_000});
    const current=await envelope(),partial=current.exports.find(record=>record.state==='rendering'&&record.pages.filter(item=>item.sha256).length===1);assert.ok(partial);
    const ready=partial.pages.find(item=>item.sha256);const link=area.locator(`a[href="/ops/api/creation/exports/${partial.id}/pages/${ready.pageId}"]`);
    await inspection.getByRole('button',{name:'关闭图片预览',exact:true}).click();const bytes=await download(link,'independent-single-page.png');inspectPng(bytes);report.singlePageExportId=partial.id;
  });
  await step('双标签版本冲突保留双方文字，历史图文包保持不可变',async()=>{
    await stage('正文');await save();const second=await context.newPage();second.setDefaultTimeout(20_000);await second.goto(page.url());await second.getByLabel('正文第 2 段').waitFor();
    await page.getByLabel('正文第 2 段').fill('服务器版本：保留两分钟的起点。');await save();
    await second.getByLabel('正文第 2 段').fill('本页版本：保留自己的新表达。');await openWritingTools(second);await second.getByRole('button',{name:'保存',exact:true}).click();
    const conflict=second.getByRole('dialog',{name:'服务器已有新版本'});await conflict.waitFor();await conflict.getByText('服务器版本：保留两分钟的起点。',{exact:false}).waitFor();await conflict.getByText('本页版本：保留自己的新表达。',{exact:false}).waitFor();
    await screenshot('workbench-second-tab-conflict',second);await conflict.getByRole('button',{name:'保留本页编辑，另存新版本',exact:true}).click();await save(second);await second.close();
    await page.reload();await page.getByLabel('正文第 2 段').waitFor();assert.equal(await page.getByLabel('正文第 2 段').inputValue(),'本页版本：保留自己的新表达。');
    const response=await context.request.get(`${origin}/ops/api/creation/exports/${exportedRecord.id}/download`);assert.equal(response.status(),200);assert.ok((await response.body()).equals(packageBytes));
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
  await step('检查与复制：必改挡住复制，选句并统一叫法后才能复制，剪贴板内容与服务器记录一致',async()=>{
    await context.grantPermissions(['clipboard-read','clipboard-write'],{origin});
    const refused=await context.request.post(`${origin}/ops/api/creation/works/${workId}/copy`,{headers:{Origin:origin},data:{requestId:randomUUID(),expectedRevision:(await envelope()).revision.id}});
    assert.equal(refused.status(),409);assert.equal((await refused.json()).code,'creation_assets_blocked','the server refuses a copy with a 必改 left even when the page is bypassed');
    assert.equal((await creationJson(`/works/${workId}/copy-status`)).copied,null,'a refused copy leaves no record');
    await page.goto(`${origin}/ops/creation?domain=${domainRef}&work=${workId}&view=body`);
    const panel=page.getByRole('complementary',{name:'检查与复制'}),footer=page.getByRole('region',{name:'复制',exact:true}),copy=footer.getByRole('button',{name:'复制到小红书',exact:true});
    await panel.getByText('账号与衔接设置').click();
    await until(async()=>await panel.getByLabel('本篇的衔接句').inputValue()===bridgeSentence,'the approved sentence is placed in the draft');
    const account=panel.getByRole('combobox',{name:'所属账号',exact:true});await choose(account,'还没选');
    await panel.getByText('这篇还没选账号，不知道能不能放衔接句').waitFor();await panel.getByText(/^必须先改 1$/).waitFor();assert.equal(await copy.isDisabled(),true,'a 必改 left keeps the copy button disabled');
    await choose(account,await fixtureAccountName());await panel.getByText(/^必须先改 \d+$/).waitFor({state:'detached'});
    const first=page.getByLabel('正文第 1 段');await first.fill('今天先把示例课的练习本放到桌上。');
    await panel.getByText(/^提醒 \d+$/).click();
    const wording='“示例课”不是产品的可用叫法，建议统一为“示例营”';await panel.getByText(wording).waitFor();
    await panel.getByRole('button',{name:'统一叫法',exact:true}).click();
    await until(async()=>await first.inputValue()==='今天先把示例营的练习本放到桌上。','the one-click wording fix rewrote the located text');
    await panel.getByText(wording).waitFor({state:'detached'});await screenshot('workbench-1440-checks-before-copy');
    await until(async()=>await copy.isEnabled(),'copy opens once the check is clear');await copy.click();await footer.getByText(/已复制到剪贴板/).waitFor();
    const clipboard=await page.evaluate(()=>navigator.clipboard.readText());
    const current=await envelope(),doc=current.revision.document;
    // Paragraph order is the saved document's order: cards placed into it append paragraphs, so the copy is built from it.
    const kept=doc.paragraphs.filter(item=>item.text.trim()),lines=kept.map(item=>item.text.trimEnd()),bridgeText=doc.bridge?.sentence?.text;
    if(bridgeText){const anchor=doc.bridge.afterParagraph,after=anchor?kept.findIndex(item=>item.id===anchor)+1:0;lines.splice(after>0?after:(lines.length>=2?lines.length-1:lines.length),0,bridgeText);}
    const tagLine=doc.tags.map(item=>`#${item.trim().replace(/^[#＃]+/u,'')}`).join(' ');
    assert.equal(clipboard,lines.join('\nㅤ\n')+(tagLine?`\n${tagLine}`:''));
    assert.ok(clipboard.includes(bridgeSentence)&&kept.every(item=>clipboard.includes(item.text.trim())));
    assert.equal((await creationJson(`/works/${workId}/copy-status`)).copied.revisionId,current.revision.id,'the copy is recorded against the saved revision it came from');
    assert.equal(current.revision.document.bridge.sentence.sentenceCode,'XJ-0001');assert.equal((await creationJson('/bridge-sentences?status=ok')).items[0].usedCount,1);
    await footer.getByText(/已复制（还没有发布）/,{exact:false}).waitFor();await screenshot('workbench-1440-checks-copied');
    await panel.getByRole('button',{name:'标题',exact:true}).click();await panel.getByRole('button',{name:'复制标题',exact:true}).click();await footer.getByText('标题已复制。').waitFor();
    assert.equal(await page.evaluate(()=>navigator.clipboard.readText()),current.revision.document.title.trim());
    await page.getByLabel('正文第 2 段').fill('本页版本：保留自己的新表达，再补一句。');await until(async()=>!(await footer.innerText()).includes('已复制（还没有发布）'),'edited draft is no longer marked copied');await save();
  });
  await step('预览页“复制出去的文字”等于服务器的复制预览，且看预览不留复制回执',async()=>{
    // The page asks the server what the saved revision would copy; it must show exactly that and must not record a copy.
    const panel=page.getByRole('complementary',{name:'检查与复制'});
    const before=(await creationJson(`/works/${workId}/copy-status`)).copied;
    const server=await creationJson(`/works/${workId}/copy-preview`);
    assert.equal(server.revisionId,(await envelope()).revision.id,'the preview is of the saved current revision');
    await panel.getByRole('button',{name:'预览',exact:true}).click();
    const box=panel.getByLabel(/^复制出去的文字/);await box.waitFor();
    await until(async()=>await box.inputValue()===server.text,'the box shows the text the server would copy');
    assert.deepEqual((await creationJson(`/works/${workId}/copy-status`)).copied,before,'looking at the preview records nothing');
    await panel.getByRole('button',{name:/^检查/}).click();
  });
  for(const [width,height] of [[1440,900],[1280,720]]){
    await step(`${width}×${height} 正文与图组可操作，无页面横向溢出`,async()=>{
      await page.setViewportSize({width,height});await stage('正文');
      for(const name of ['正文标题','正文第 1 段','确认发布标签'])await assertHorizontalReachability(page.getByLabel(name,{exact:true}),name);
      await assertHorizontalReachability(page.getByRole('complementary',{name:'检查与复制'}),'检查与复制面板');await assertHorizontalReachability(page.getByRole('button',{name:'复制到小红书',exact:true}),'复制到小红书');
      let layout=await screenshot(`workbench-${width}x${height}-body`);assert.ok(layout.documentWidth<=layout.viewport);
      await stage('封面');
      for(const name of ['图页标题','副标题','图页文字对齐'])await assertHorizontalReachability(imageSection().getByLabel(name,{exact:true}),name);
      for(const name of ['留白大字','双色分栏','清单笔记'])await assertHorizontalReachability(imageSection().getByRole('button',{name:new RegExp(name)}),name);
      await assertWholeEditPreview();await assertHorizontalReachability(imageSection().locator('canvas').first(),'完整图页画布');layout=await screenshot(`workbench-${width}x${height}-cover`);assert.ok(layout.documentWidth<=layout.viewport);
      await stage('内页');await assertHorizontalReachability(imageSection().getByRole('navigation',{name:'图页顺序'}),'内页缩略导航');await assertWholeEditPreview();await screenshot(`workbench-${width}x${height}-inner`);
      await stage('预览与导出');const action=imageSection().getByRole('button',{name:'保存并生成图文包',exact:true});
      await until(async()=>await action.isEnabled(),'export validation ready',45_000);await assertHorizontalReachability(action,'保存并生成图文包');await assertPrimaryContrast(action,width);await action.hover();await assertPrimaryContrast(action,width,'hover');await page.mouse.move(0,0);
      await screenshot(`workbench-${width}x${height}-export`);
      await stage('材料');
      const deskTools=page.getByRole('group',{name:'材料与选题'});await deskTools.waitFor();
      await assertHorizontalReachability(deskTools.getByRole('button',{name:'找材料',exact:true}),'找材料');
      await deskTools.getByRole('button',{name:'找材料',exact:true}).click();
      const shelf=page.getByRole('complementary',{name:'找材料'});await shelf.waitFor();
      await until(async()=>await shelf.getByRole('button',{name:'放进框',exact:true}).count()>0,'desk shelf resolves the long synthetic collection');
      await assertHorizontalReachability(shelf.getByLabel('搜索材料',{exact:true}),'搜索材料');
      const shelfResults=await shelf.getByRole('button',{name:'放进框',exact:true}).count();assert.ok(shelfResults>0,'material shelf lists resolved fragments');
      await assertHorizontalReachability(page.getByLabel('选题框：作业启动'),'选题框');
      report.matrixFragmentSetChecks??=[];report.matrixFragmentSetChecks.push({width,shelfResults});
      layout=await screenshot(`workbench-${width}x${height}-materials`);assert.ok(layout.documentWidth<=layout.viewport);
      await deskTools.getByRole('button',{name:'找材料',exact:true}).click();
    });
  }
  await step('双页面：合成经历撤回后遮盖旧稿并重新编辑',async()=>{
    const mine=(await creationJson(`/accounts?domainRef=${domainRef}`)).items.find(item=>item.accountRef===accountRef);
    await page.goto(`${origin}/ops/creation?domain=${domainRef}&section=assets`);
    await page.getByRole('navigation',{name:'资产类型'}).getByRole('button',{name:'账号身份'}).click();
    await selectIdentityAccount(mine.accountName);
    const identity=page.getByRole('form',{name:`${mine.accountName} · 账号身份`});
    await identity.getByRole('radiogroup',{name:'背后有没有真人'}).getByLabel('有',{exact:true}).check({force:true});
    await identity.getByLabel('真人的角色（如“妈妈”“老师”）').fill('妈妈');
    await identity.getByRole('button',{name:'保存',exact:true}).click();
    await until(async()=>(await creationJson(`/accounts?domainRef=${domainRef}`)).items.find(item=>item.accountRef===accountRef).identity?.hasRealPerson===true,'synthetic person saved');
    assert.equal(await page.getByRole('region',{name:'人设事实'}).count(),0);
    assert.equal(await page.getByLabel('事实名称').count(),0);
    await page.getByRole('navigation',{name:'资产类型'}).getByRole('button',{name:'我的积累'}).click();
    await page.getByRole('group',{name:'我的积累'}).getByRole('button',{name:'经历',exact:true}).click();
    const library=page.getByRole('region',{name:'经历'});await library.getByRole('group',{name:'筛选经历账号'}).getByRole('button').filter({hasText:mine.accountName}).click();
    const testText='合成测试经历：先一起把第一步缩小。';
    await library.getByLabel('标题',{exact:true}).fill('双页撤回测试');await library.getByLabel('经历正文').fill(testText);
    await library.getByRole('button',{name:'保存经历'}).click();
    await library.getByLabel('本人已确认这版内容并同意用于稿件').check();await library.getByRole('button',{name:'登记本人确认'}).click();
    await library.getByText('本人已确认 · 修改内容后需要再次确认。').waitFor();
    const editor=await context.newPage();editor.setDefaultTimeout(20_000);await editor.goto(workUrl);await stage('正文',editor);
    const panel=editor.getByRole('complementary',{name:'检查与复制'});await panel.getByText('账号与衔接设置').click();
    await choose(panel.getByRole('combobox',{name:'所属账号',exact:true}),await fixtureAccountName());await save(editor);
    await editor.getByRole('button',{name:'从经历库选'}).click();await choose(editor.getByRole('combobox',{name:'选择本人已确认的经历',exact:true}),/双页撤回测试/);
    await editor.getByRole('button',{name:'放入正文',exact:true}).click();await save(editor);
    assert.ok((await envelope()).revision.document.experienceSlots.length>0,'saved draft has experience reference');
    if (process.env.CW_BROWSER_TITLE_PROOF === '1') {
      await openWritingTools(editor);
      const experienceText=editor.locator('textarea[aria-label^="正文第"]').last();
      assert.equal(await experienceText.inputValue(),testText);
      await experienceText.focus();await editor.keyboard.press('ControlOrMeta+A');
      await editor.getByRole('button',{name:'改写选段'}).click();
      const rewrite=editor.getByRole('dialog',{name:'改写选段'});await rewrite.getByRole('button',{name:'准备并核对输入'}).click();
      await rewrite.locator('pre').filter({hasText:testText}).first().waitFor();
      await rewrite.getByLabel('已核对不含真实姓名、学校、密码和点赞数，确认输入及额度').check();
      const sent=editor.waitForResponse(response=>new URL(response.url()).pathname==='/ops/api/creation/ai/requests'&&response.request().method()==='POST');
      await rewrite.getByRole('button',{name:'执行一次'}).click();const sentResponse=await sent;const result=await sentResponse.json();assert.equal(sentResponse.ok(),true,`synthetic rewrite enqueue: ${JSON.stringify(result)}`);assert.ok(result.requestId,'synthetic rewrite request id');
      await until(async()=>{const response=await context.request.get(`${origin}/ops/api/creation/ai/requests/${result.requestId}`);if(!response.ok())return false;const state=await response.json();if(['failed','cancelled'].includes(state.state))throw new Error(`synthetic experience rewrite ${state.state}: ${state.failureCode}`);return state.state==='succeeded';},'experience rewrite completed',45_000);
      await rewrite.getByRole('button',{name:'刷新结果'}).click();await rewrite.getByRole('button',{name:'打开改稿对照'}).click();
      await editor.getByRole('button',{name:'采用这一段'}).first().click();
      await until(async()=>(await envelope()).revision.document.paragraphs.some(p=>p.text==='合成经历改写：先做一小步。'),'experience-derived rewrite adopted');
    }
    await library.getByLabel('本人已要求撤回这段经历').check();await library.getByRole('button',{name:'撤回经历'}).click();
    await library.getByText('本人已撤回，经历内容已移除。').waitFor();
    await editor.bringToFront();await editor.getByText(/稿件历史中有已撤回的经历/).first().waitFor();
    assert.equal(await editor.locator('textarea:visible').count(),0);
    await editor.getByRole('button',{name:'撤回后重新开始编辑'}).first().click();
    await editor.getByRole('button',{name:'丢弃本页编辑并继续'}).click();
    try { await editor.getByRole('button',{name:'＋ 继续写一段'}).waitFor(); } catch (error) { await screenshot('experience-after-reset-failure',editor); await writeFile(path.join(directory,'experience-after-reset-body.txt'),await editor.locator('body').innerText()); throw error; }
    assert.ok(!(await envelope()).revision.document.paragraphs.some(item=>item.text.includes(testText)));
    await editor.getByRole('button',{name:'＋ 继续写一段'}).click();
    await editor.locator('textarea[aria-label^="正文第"]').last().fill('撤回后重新编辑的合成文字。'); await save(editor);
    await editor.reload(); await editor.getByRole('button',{name:'＋ 继续写一段'}).waitFor();
    assert.equal(await editor.locator('textarea[aria-label^="正文第"]').last().inputValue(),'撤回后重新编辑的合成文字。');
    assert.ok(!(await envelope()).revision.document.paragraphs.some(item=>item.text.includes(testText)));
    await screenshot('workbench-experience-withdraw-two-pages',editor);await editor.close();
  });
  if (process.env.CW_BROWSER_TITLE_PROOF === '1') await step('标题 skill：生成一批、提示疗效承诺并分别采用封面和笔记标题',async()=>{
    await page.goto(workUrl);await stage('正文');
    await page.getByRole('button',{name:'换一批',exact:true}).click();
    const review=page.getByRole('dialog',{name:'AI 会看到的内容'});await review.waitFor();
    assert.ok((await review.innerText()).includes('撤回后重新编辑的合成文字。'));
    await review.getByLabel('我已核对，发送内容不含真实姓名、学校、密码和点赞数').check();await review.getByRole('button',{name:'确认并生成'}).click();
    const candidate=page.getByRole('button',{name:'先从一小步开始',exact:true});await candidate.waitFor({timeout:45_000});
    const warnedCover=page.getByRole('button',{name:'根治拖延',exact:true});
    await warnedCover.waitFor();
    assert.match(await warnedCover.getAttribute('class')??'',/titleRisk/);
    await candidate.click();await until(async()=>await page.getByLabel('封面大字',{exact:true}).inputValue()==='先从一小步开始','cover title adopted');
    const note=page.getByRole('button',{name:'孩子启动困难时先做这一件小事',exact:true});await until(async()=>await note.isEnabled(),'same batch remains selectable');await note.click();
    await until(async()=>await page.getByLabel('正文标题').inputValue()==='孩子启动困难时先做这一件小事','note title adopted');
    await page.setViewportSize({width:1600,height:1000});
    await screenshot('workbench-title-synthetic-model');
  });
  if (process.env.CW_BROWSER_TITLE_PROOF === '1') await step('结构样板：命名、标签检索、审核、新版本与历史',async()=>{
    await page.getByRole('button',{name:'存为样板',exact:true}).click();
    const dialog=page.getByRole('dialog',{name:'存为样板'});
    await dialog.getByLabel('样板名称').fill('先讲场景');
    await dialog.getByLabel('样板标签').fill('家庭观察，起步');
    await dialog.getByRole('button',{name:'＋ 开头'}).click();await dialog.getByRole('button',{name:'＋ 观点'}).click();
    await dialog.getByRole('button',{name:'保存待审核'}).click();await dialog.getByText(/已保存 YB-\d+，等待审核/).waitFor();await dialog.getByRole('button',{name:'关闭',exact:true}).click();
    await page.goto(`${origin}/ops/creation?domain=${domainRef}&section=assets`);await page.getByRole('navigation',{name:'资产类型'}).getByRole('button',{name:'写法库'}).click();
    await page.getByRole('group',{name:'写法库'}).getByRole('button',{name:'样板库'}).click();
    const library=page.getByRole('region',{name:'样板库'});
    await library.getByRole('textbox',{name:'搜索样板'}).fill('起步');
    await library.getByRole('button',{name:'搜索',exact:true}).click();
    const result=library.getByRole('button',{name:/YB-\d+ · 先讲场景/});
    await result.click();
    await library.getByText('标签：家庭观察、起步',{exact:true}).waitFor();
    await library.getByRole('button',{name:'审核通过'}).click();await library.locator('p').filter({hasText:/^已通过$/}).waitFor();
    await library.getByRole('button',{name:'编辑结构'}).click();
    await library.getByLabel('样板名称').fill('场景加行动');
    await library.getByLabel('样板标签').fill('行动');
    await library.getByRole('button',{name:'＋ 行动'}).click();await library.getByRole('button',{name:'保存新版本'}).click();
    await library.getByText('新版本已保存，等待审核。').waitFor();await library.getByText('版本历史').click();await library.getByText(/第 1 版 · 已通过 · 开头 → 观点 · 先讲场景 · 家庭观察、起步/).waitFor();
    await library.getByText(/第 2 版 · 待审核 · 开头 → 观点 → 行动 · 场景加行动 · 行动/).waitFor();
    await library.getByText('没有符合条件的样板。').waitFor();
    await library.getByRole('textbox',{name:'搜索样板'}).fill('场景加');
    await library.getByRole('button',{name:'搜索',exact:true}).click();
    await library.getByRole('button',{name:/YB-\d+ · 场景加行动/}).waitFor();
    await screenshot('structural-template-version-history');
  });
  await step('一题多号：选题框设置里选另一个账号一次开稿，新稿只带材料，不带正文，也不重复开',async()=>{
    const other=(await creationJson(`/accounts?domainRef=${domainRef}`)).items.find(item=>item.accountRef!==accountRef);
    assert.ok(other,'the fixture domain has a second writable account');
    const ideaName='一题多号合成选题';
    await page.goto(workUrl);await stage('正文');
    // The idea is made on the page: a name, then 建立并关联, then a save that records this draft as the idea's own.
    await page.locator('summary').filter({hasText:'补一个选题框'}).click();
    await page.getByLabel('新选题框名称',{exact:true}).fill(ideaName);
    await page.getByRole('button',{name:'建立并关联',exact:true}).click();await save();
    const anchor=(await envelope()).revision.document;
    assert.equal(anchor.ideaName,ideaName);assert.ok(anchor.ideaRef);assert.ok(anchor.excerpts.length>0&&anchor.canvas.length>0,'the idea draft holds material to share');
    const templateCommand=async (path,data)=>{
      const response=await context.request.post(`${origin}/ops/api/creation/structural-templates${path}`,{headers:{Origin:origin},data:{requestId:randomUUID(),...data}});
      assert.equal(response.status(),200,await response.text());
      return (await response.json()).template;
    };
    const template=await templateCommand('',{workId,expectedRevision:(await envelope()).revision.id,steps:['opening','ending']});
    const approved=await templateCommand(`/${template.code}/review`,{expectedRevision:template.revision,action:'approve'});
    const selection={code:approved.code,revision:approved.revision};
    const before=(await creationJson(`/works?domainRef=${domainRef}`)).items.length;
    await page.reload();
    await stage('材料');
    await page.getByLabel(`选题框：${anchor.title}`, {exact:true}).getByRole('button',{name:'设置',exact:true}).click();
    const settings=page.getByRole('region',{name:'选题框设置'});await settings.waitFor();
    await choose(settings.getByRole('combobox',{name:'写作样板',exact:true}),`${selection.code} · 第 ${selection.revision} 版`);
    const mine=settings.getByRole('button',{name:`${await fixtureAccountName()} · 已开稿`,exact:true});
    assert.equal(await mine.isDisabled(),true,'the idea draft’s own account already has its draft');
    const open=settings.getByRole('button',{name:/^用这组材料开稿/});
    assert.equal(await open.isDisabled(),true,'no account chosen yet');
    await settings.getByRole('group',{name:'给哪些账号写'}).getByRole('button',{name:other.accountName,exact:true}).click();
    const answered=page.waitForResponse(response=>new URL(response.url()).pathname===`/ops/api/creation/idea-boxes/${anchor.ideaRef}/drafts`&&response.request().method()==='POST');
    await open.click();const response=await answered;assert.equal(response.status(),200);
    const opened=await response.json();
    assert.equal(opened.drafts.length,1);assert.equal(opened.drafts[0].accountRef,other.accountRef);assert.equal(opened.drafts[0].created,true);assert.equal(opened.replayed,false);
    await settings.getByText(`已开稿 1 篇：${other.accountName}`).waitFor();
    // The server holds one new draft for that account: the idea's material, none of what the idea's draft wrote.
    const made=(await creationJson(`/works/${opened.drafts[0].workId}`)).revision.document;
    assert.deepEqual((await envelope()).revision.document.writingTemplate,selection);
    assert.deepEqual(made.writingTemplate,selection);
    assert.equal(made.ideaRef,anchor.ideaRef);assert.ok(made.ideaName==null,'only the idea’s own draft holds its name');assert.equal(made.accountRef,other.accountRef);assert.equal(made.title,ideaName);
    assert.equal(made.paragraphs.length,0);assert.equal(made.pages.length,0);assert.ok(!made.experienceSlots?.length&&!made.experienceGaps?.length&&!made.bridge,'nothing of the account’s own experience or bridge is carried over');
    assert.equal(made.excerpts.length,anchor.excerpts.length);assert.equal(made.canvas.length,anchor.canvas.length);
    assert.deepEqual(made.excerpts.map(item=>item.selectedText),anchor.excerpts.map(item=>item.selectedText));
    assert.ok(made.excerpts.every(item=>!anchor.excerpts.some(old=>old.id===item.id)),'each excerpt is the new draft’s own');
    assert.ok(made.canvas.every(card=>!anchor.canvas.some(old=>old.id===card.id)&&made.excerpts.some(item=>item.id===card.excerptId)),'each card quotes one of the new draft’s own excerpts');
    assert.equal((await creationJson(`/works?domainRef=${domainRef}`)).items.length,before+1);
    // The panel now treats that account as written for, and the new draft is a frame on the desk.
    await settings.getByRole('button',{name:`${other.accountName} · 已开稿`,exact:true}).waitFor();
    await until(async()=>await page.getByLabel(`选题框：${ideaName}`).count()>0,'the new draft is a frame on the desk');
    assert.equal(await open.isDisabled(),true,'nothing is left to open');
    report.ideaDrafts={ideaRef:anchor.ideaRef,opened:opened.drafts.length,skippedExcerpts:opened.skippedExcerpts};
    await screenshot('workbench-idea-drafts');
    if (process.env.CW_BROWSER_DRAFT_CONTEXT_PROOF === '1') {
      const draftId=opened.drafts[0].workId;
      const beforePurpose=(await creationJson(`/works/${draftId}`)).revision;
      const restrictedCard=beforePurpose.document.canvas[0];
      const restrictedText=beforePurpose.document.excerpts.find(excerpt=>excerpt.id===restrictedCard.excerptId).selectedText;
      assert.ok(restrictedText);
      const purposeUpdate=await context.request.post(`${origin}/ops/api/creation/works/${draftId}/save`,{
        headers:{Origin:origin},
        data:{requestId:randomUUID(),expectedRevision:beforePurpose.id,document:{...beforePurpose.document,
          canvas:beforePurpose.document.canvas.map(card=>card.id===restrictedCard.id?{...card,group:'reference_only'}:card)}}
      });
      assert.equal(purposeUpdate.status(),200,await purposeUpdate.text());
      await page.goto(`${origin}/ops/creation?domain=${domainRef}&work=${draftId}&view=body`);
      await page.locator('summary[aria-label^="写稿工具"]:visible').first().waitFor();
      await openWritingTools(page);
      await page.getByRole('button',{name:'按材料起草',exact:true}).click();
      const draft=page.getByRole('dialog',{name:'按所选材料起草'});
      const previewResponse=page.waitForResponse(response=>new URL(response.url()).pathname==='/ops/api/creation/ai/preview'&&response.request().method()==='POST');
      await draft.getByRole('button',{name:'准备并核对输入',exact:true}).click();
      const responsePreview=await previewResponse;
      assert.equal(responsePreview.status(),200);
      const exactPreview=await responsePreview.json();
      await draft.getByText('AI 会看到的内容',{exact:true}).waitFor();
      await draft.getByText('只做参考',{exact:true}).waitFor();
      await draft.getByText('反例',{exact:true}).waitFor();
      assert.ok(exactPreview.draftMaterialCards.some(card=>card.purpose==='reference_only'&&restrictedText.startsWith(card.excerpt)));
      const input=draft.locator('pre').filter({hasText:'"draftContext"'});
      await input.waitFor();
      const displayedInput=await input.textContent();
      assert.equal(displayedInput,exactPreview.outboundPrompt);
      const confirmedInput=JSON.parse(displayedInput);
      assert.equal(confirmedInput.angle,made.angle);
      assert.deepEqual(confirmedInput.draftContext.writingTemplate,{...selection,steps:['opening','ending']});
      assert.equal(confirmedInput.draftContext.materialCards.length,made.canvas.length);
      await draft.getByLabel('已核对不含真实姓名、学校、密码和点赞数，确认输入及额度').check();
      const sent=page.waitForResponse(response=>new URL(response.url()).pathname==='/ops/api/creation/ai/requests'&&response.request().method()==='POST');
      await draft.getByRole('button',{name:'执行一次',exact:true}).click();
      const response=await sent; assert.equal(response.status(),200,await response.text());
      const request=await response.json();
      await until(async()=>{
        const state=await creationJson(`/ai/requests/${request.requestId}`);
        if(['failed','cancelled'].includes(state.state)) throw new Error(`synthetic draft ${state.state}: ${state.failureCode}`);
        return state.suggestion?.paragraphs?.[0]?.text==='合成正文候选：先写一件具体的小事。';
      },'synthetic draft suggestion received',45_000);
      await draft.getByRole('button',{name:'刷新结果'}).click();
      await draft.getByRole('button',{name:'打开改稿对照'}).click();
      await page.getByText('合成正文候选：先写一件具体的小事。',{exact:true}).first().waitFor();
      assert.equal((await creationJson(`/works/${draftId}`)).revision.document.paragraphs.length,0);
      await screenshot('workbench-draft-context-suggestion');
      await page.getByLabel('编辑改稿 第 1 段',{exact:true}).fill(restrictedText);
      const blockedAdoption=page.waitForResponse(response=>new URL(response.url()).pathname===`/ops/api/creation/ai/requests/${request.requestId}/adopt`&&response.request().method()==='POST');
      await page.getByRole('button',{name:'采用这一段',exact:true}).click();
      const rejected=await blockedAdoption;
      assert.equal(rejected.status(),400);
      assert.match(await rejected.text(),/creation_ai_material_quote_forbidden/);
      await page.getByText(/无法采用。请重新生成/).first().waitFor();
      assert.equal((await creationJson(`/works/${draftId}`)).revision.document.paragraphs.length,0);
      report.restrictedDraftAdoptionBlocked=true;
      await page.getByRole('button',{name:'返回正文',exact:true}).click();
      const writeParagraph=async (index,text)=>{
        await page.getByRole('button',{name:'＋ 继续写一段',exact:true}).click();
        await page.getByLabel(`正文第 ${index} 段`,{exact:true}).fill(text);
      };
      await writeParagraph(1,'目标段原文');
      await writeParagraph(2,'其他段原文');
      await save(page);
      const rewrite=async ()=>{
        await openWritingTools(page);
        await page.getByLabel('正文第 1 段',{exact:true}).focus();
        await page.keyboard.press('ControlOrMeta+A');
        await page.getByRole('button',{name:'改写选段',exact:true}).click();
        const panel=page.getByRole('dialog',{name:'改写选段',exact:true});
        await panel.getByRole('button',{name:'准备并核对输入'}).click();
        await panel.locator('pre').filter({hasText:'目标段原文'}).first().waitFor();
        await panel.getByLabel('已核对不含真实姓名、学校、密码和点赞数，确认输入及额度').check();
        const waiting=page.waitForResponse(response=>new URL(response.url()).pathname==='/ops/api/creation/ai/requests'&&response.request().method()==='POST');
        await panel.getByRole('button',{name:'执行一次',exact:true}).click();
        const response=await waiting;
        assert.equal(response.status(),200,await response.text());
        const command=await response.json();
        await until(async()=>{
          const state=await creationJson(`/ai/requests/${command.requestId}`);
          if(['failed','cancelled'].includes(state.state)) throw new Error(`synthetic targeted rewrite ${state.state}: ${state.failureCode}`);
          return !!state.rewriteTarget && state.state==='succeeded';
        },'target rewrite candidate received');
        await panel.getByRole('button',{name:'刷新结果'}).click();
        await panel.getByRole('button',{name:'打开改稿对照'}).click();
      };
      const editFromOtherPage=async (index,text)=>{
        const {revision}=await creationJson(`/works/${draftId}`);
        const document=revision.document;
        document.paragraphs[index].text=text;
        const response=await context.request.post(`${origin}/ops/api/creation/works/${draftId}/save`,{
          headers:{Origin:origin},data:{requestId:randomUUID(),expectedRevision:revision.id,document}
        });
        assert.equal(response.status(),200,await response.text());
      };
      await rewrite();
      await editFromOtherPage(1,'另一编辑保留');
      await page.getByLabel('编辑改稿 第 1 段',{exact:true}).fill('采用前手改');
      await page.getByRole('button',{name:'采用这一段',exact:true}).click();
      await until(async()=>(await creationJson(`/works/${draftId}`)).revision.document.paragraphs[0].text==='采用前手改','edited target adopted');
      await page.getByLabel('正文第 2 段',{exact:true}).waitFor();
      assert.equal(await page.getByLabel('正文第 2 段',{exact:true}).inputValue(),'另一编辑保留');
      await page.getByRole('button',{name:'撤销这次采用',exact:true}).click();
      await until(async()=>(await creationJson(`/works/${draftId}`)).revision.document.paragraphs[0].text==='目标段原文','one undo saved on server');
      assert.equal((await creationJson(`/works/${draftId}`)).revision.document.paragraphs[1].text,'另一编辑保留');
      await rewrite();
      await editFromOtherPage(0,'目标段原文加了新尾句');
      await page.getByRole('button',{name:'采用这一段',exact:true}).click();
      await page.getByText(/目标段已经变化.*重新选择/).first().waitFor();
      assert.equal((await creationJson(`/works/${draftId}`)).revision.document.paragraphs[0].text,'目标段原文加了新尾句');
      await screenshot('workbench-rewrite-target-changed');
    }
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
    const expectedCalls = (process.env.CW_BROWSER_TITLE_PROOF === '1' ? 2 : 0) + (process.env.CW_BROWSER_DRAFT_CONTEXT_PROOF === '1' ? 3 : 0);
    assert.equal(report.requests.filter(request=>request.method==='POST'&&request.path==='/ops/api/creation/ai/requests').length,expectedCalls,'only explicit synthetic requests');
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
