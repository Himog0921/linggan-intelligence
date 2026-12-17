'use strict';
const $=(s,root=document)=>root.querySelector(s),all=(s,root=document)=>Array.from(root.querySelectorAll(s));
const articles=all("article"), keys=Object.fromEntries(articles.map(a=>[a.dataset.key,a]));
const icon=k=>document.getElementById('symbol-'+k).innerHTML;
const embedded = document.body.hasAttribute('data-embedded');
if(embedded) $('.tools').append($('#print'));
const current=(node,yes)=>yes?node.setAttribute('aria-current','page'):node.removeAttribute('aria-current');
let toastTimer,active,sideFocus;
function say(text){const t=$('.toast');t.textContent=text;t.hidden=false;clearTimeout(toastTimer);toastTimer=setTimeout(()=>t.hidden=true,2400)}
function sidebar(on){
 document.body.classList.toggle('lock',on);$('#shade').hidden=!on;$('#menu').setAttribute('aria-expanded',String(on));
 if(on){sideFocus=document.activeElement;$('#closeSide').focus()}else if(sideFocus){sideFocus.focus({preventScroll:true});sideFocus=null}
 for(const el of [$('header'),$('main')])el.inert=on;
}
function show(key,focus=false){
 if(!keys[key])key='start';
 active=key;sidebar(false);
 const el=keys[key],d=el.dataset;
 for(const a of articles)a.hidden=a!==el;
 for(const a of all('[data-go]'))current(a,a.dataset.go===key);
 for(const a of all('[data-top]', $('.top')))current(a,a.dataset.top===d.top);
 $('#chapter').textContent=d.name;$('#area').textContent=d.group;document.title=d.name+' · Intelligence CLI 使用手册';
 const item=$('aside [aria-current]');
 if(innerWidth>900 && item){const r=item.getBoundingClientRect();if(r.bottom>innerHeight||r.top<$('header').offsetHeight)item.scrollIntoView({block:'nearest'})}
 window.scrollTo(0,0);if(focus)$('main').focus({preventScroll:true})
}
function go(key){if(key!==active)history.pushState({chapter:key},'');show(key,true)}
document.addEventListener('click',e=>{
 const a=e.target.closest('a[href^="#"]');if(!a||e.metaKey||e.ctrlKey)return;
 const k=a.getAttribute('href').slice(1);if(keys[k]){e.preventDefault();go(k)}else if(k==='content'){e.preventDefault();$('main').focus()}
});
window.addEventListener('popstate',()=>show(history.state?.chapter||'start',true));
$('#menu').onclick=()=>sidebar(true);$('#closeSide').onclick=$('#shade').onclick=()=>sidebar(false);
window.addEventListener('resize',()=>{if(innerWidth>900&&document.body.classList.contains('lock'))sidebar(false)});
let opened;
function openPrint(){if(opened)return;opened=all('details:not([open])');opened.forEach(e=>e.open=true)}
function closePrint(){(opened||[]).forEach(e=>e.open=false);opened=null}
window.addEventListener('beforeprint',openPrint);window.addEventListener('afterprint',closePrint);$('#print').onclick=()=>{openPrint();window.print();closePrint()};
all('.snippet').forEach(s=>{if($('.snippet-head>span',s).textContent==='终端')s.classList.add('terminal')});
async function copy(btn){
 const el=$('.value',btn.closest('.snippet'));const val=el.textContent;
 let ok=false;
 try{await navigator.clipboard.writeText(val);ok=true}catch{
 const sel=window.getSelection(),range=document.createRange();range.selectNodeContents(el);sel.removeAllRanges();sel.addRange(range);
 try{ok=document.execCommand('copy')}catch{} if(ok)sel.removeAllRanges();
 }
 if(!ok){say('文字已选中，请手动复制');return}
 if(!btn.dataset.label)btn.dataset.label=$('span',btn).textContent;
 btn.classList.add('ok');btn.innerHTML=icon('tick')+'<span>已复制</span>';
 clearTimeout(btn.timer);btn.timer=setTimeout(()=>{btn.classList.remove('ok');btn.innerHTML=icon('copy')+'<span>'+btn.dataset.label+'</span>'},1700);
 say(btn.closest('.terminal')?'已复制，粘贴到终端后再执行':'已复制，粘贴到助手对话框后再发送')
}
all('.copy').forEach(b=>b.onclick=()=>copy(b));
const ticks=all('[data-tick]'),store='lgi-guide-checklist-'+$('.manual span').textContent;
function update(){
 const n=ticks.filter(x=>x.checked).length;$('#progress').textContent=n+' / 4';
 all('.segments i').forEach((s,i)=>s.classList.toggle('on',i<n));
 try{localStorage.setItem(store,ticks.map(t=>+t.checked).join(''))}catch{}
}
try{const s=localStorage.getItem(store)||'';ticks.forEach((t,i)=>t.checked=s[i]==='1')}catch{}
ticks.forEach((t,i)=>{t.setAttribute('aria-label','标记第 '+(i+1)+' 步完成');t.onchange=()=>{update();if(ticks.every(x=>x.checked))say('清单已完成，可以去「提问模板」挑一个任务了')}});update();
$('#reset').onclick=()=>{ticks.forEach(x=>x.checked=false);update();say('已清除手册中的完成标记')};
$('#csv').onclick=()=>{
 const a=document.createElement('a');a.href=URL.createObjectURL(new Blob(['\ufeff关键词\r\n自习室\r\n冲刺计划\r\n'],{type:'text/csv;charset=utf-8'}));a.download='关键词示例.csv';document.body.append(a);a.click();a.remove();setTimeout(()=>URL.revokeObjectURL(a.href),1500)
};
const norm=s=>s.toLowerCase().trim().replace(/\s+/g,' ');
function filters(root,selector,count,what,search){
 let selected='全部';const list=all(selector);
 function apply(){
 let n=0;for(const item of list){const hit=(selected==='全部'||selected===item.dataset.filter)&&(!search||norm(item.textContent).includes(norm(search.value)));item.hidden=!hit;if(hit)n++}
 $(count).textContent='显示 '+n+' / '+list.length+' '+what;
 if(search)$('#none').hidden=!!n;all('button',$(root)).forEach(b=>b.setAttribute('aria-pressed',String(b.textContent===selected)))
 }
 for(const tag of ['全部',...new Set(list.map(x=>x.dataset.filter))]){
 const b=document.createElement('button');b.textContent=tag;b.onclick=()=>{selected=tag;apply()};$(root).append(b)
 }
 if(search)search.oninput=apply;
 apply();return ()=>{selected='全部';if(search)search.value='';apply()}
}
const resetPrompts=filters('#promptFilters','.promptitem','#pcount','条提问');
const resetCmd=filters('#cmdFilters','.command','#ccount','条命令',$('#cmdfilter'));
const examples=all('.promptitem .value').map(el=>[el,el.textContent]);
$('#domain').oninput=e=>{for(const [el,s] of examples)el.textContent=s.replaceAll('考研自习',()=>e.target.value.trim()||'考研自习')};
const dlg=$('#searchDialog'),q=$('#q'),results=$('#results');
const records=[];
for(const a of articles){
 const {key,name}=a.dataset;
 records.push({key,el:a,title:name,body:$('.intro',a).textContent});
 for(const el of all(':scope > .part,:scope > .step,:scope > details,:scope > .promptitem',a)){
 const title=el.matches('.command')?$('code',el).textContent+'  '+$('summary span',el).textContent:$('h2,summary',el).textContent;
 records.push({key,el,title,body:el.textContent});
 }}
let pos=0,hits=[];
function pick(i){pos=i;const children=Array.from(results.children);children.forEach((x,j)=>x.classList.toggle('chosen',i===j));if(children[i])children[i].scrollIntoView({block:'nearest'})}
function visit(i){
 const row=hits[i];if(!row)return;dlg.close();if(row.key==='commands')resetCmd();if(row.key==='prompts')resetPrompts();
 go(row.key);const node=row.el;if(node.matches('article'))return;
 if(node.matches('details'))node.open=true;
 for(const sub of all('details',node))if(norm(sub.textContent).includes(norm(q.value)))sub.open=true;
 node.scrollIntoView({block:'start'});window.scrollBy(0,-$('header').offsetHeight-15);
 node.classList.add('flash');setTimeout(()=>node.classList.remove('flash'),1300)
}
function search(){
 const term=norm(q.value);results.replaceChildren();pos=0;
 hits=term?records.filter(r=>term.split(' ').every(x=>norm(r.title+' '+r.body).includes(x))).sort((a,b)=>(term.startsWith('--')?2*(Number(b.el.matches('.command'))-Number(a.el.matches('.command'))):0)+Number(norm(b.title).includes(term))-Number(norm(a.title).includes(term))):records.filter(r=>r.el.matches('article'));
 if(!hits.length){const p=document.createElement('p');p.textContent='没有找到匹配内容。试试「升级」「关键词」「L1」或「超时」。';results.append(p);return}
 hits.forEach((r,i)=>{
 const b=document.createElement('button');b.className='result';b.innerHTML=icon(r.key)+'<div><b></b><small></small></div>'+icon('next');
 $('b',b).textContent=r.title;$('small',b).textContent=r.el.matches('article')?$('h1',r.el).textContent:keys[r.key].dataset.name;
 b.onclick=()=>visit(i);results.append(b)
 });results.scrollTop=0;pick(0)
}
function find(){sidebar(false);q.value='';if(!dlg.open)dlg.showModal();search();q.focus()}
$('#find').onclick=find;$('#close').onclick=()=>dlg.close();q.oninput=search;
dlg.addEventListener('click',e=>{if(e.target===dlg){const rect=dlg.getBoundingClientRect();if(e.clientX<rect.left||e.clientX>rect.right||e.clientY<rect.top||e.clientY>rect.bottom)dlg.close()}});
window.addEventListener('keydown',e=>{
 if(e.isComposing)return;
 if((e.metaKey||e.ctrlKey)&&e.key.toLowerCase()==='k'){e.preventDefault();find();return}
 if(e.key==='Escape'&&document.body.classList.contains('lock'))sidebar(false);
 if(!dlg.open||e.target!==q||!hits.length)return;
 if(e.key==='ArrowDown'||e.key==='ArrowUp'){e.preventDefault();pick((pos+hits.length+(e.key==='ArrowDown'?1:-1))%hits.length)}
 if(e.key==='Enter'){e.preventDefault();visit(pos)}
});
show(history.state?.chapter||'start')
const makerInputs=all('.maker input,.maker textarea,.maker select');
function makePrompt(){
 const words=$('#kwlist').value.split(/\r?\n/).map(w=>w.trim()).filter(Boolean),unique=[...new Set(words)],n=Number($('#kwlimit').value),domain=$('#kwdomain').value.trim(),info=$('#kwinfo');
 const invalid=!domain?'请填写领域名称。':!unique.length?'请至少输入一个关键词。':unique.some(k=>Array.from(k).length>80)?'每个关键词最多 80 个字符。':!Number.isInteger(n)||n<1||n>200?'每词篇数须为 1 至 200 的整数。':'';
 info.textContent=invalid||('去重后 '+unique.length+' 个词 × 每词 '+n+' 篇，最多 '+unique.length*n+' 个采集位置'+(words.length!==unique.length?'。已去掉 '+(words.length-unique.length)+' 个重复词。':'。'));
 info.classList.toggle('bad',!!invalid);$('.maker .copy').disabled=!!invalid;
 $('.maker pre').textContent=invalid?'填写完整后就能复制提问。':'请用 Intelligence 在「'+domain+'」领域做单次调研。关键词为'+unique.map(w=>'「'+w+'」').join('、')+'。每词最多 '+n+' 篇，排序选「'+$('#kwsort').value+'」，'+$('#kwcomments').value+'。先生成调研计划 JSON，告诉我去重词数和总位置上限。只预览，不采集，不登记观察目标，不做 L1。'
}
makerInputs.forEach(e=>e.oninput=makePrompt);$('#resetMaker').onclick=()=>{makerInputs.forEach(e=>{if(e.tagName==='SELECT')e.selectedIndex=0;else e.value=e.defaultValue});makePrompt()};makePrompt()

$('#share').onclick=async()=>{
 const url=new URL('/cli',window.parent.location.origin).href;
 try{await navigator.clipboard.writeText(url);say('已复制手册链接，可发给同事')}
 catch{window.prompt('复制下面的手册链接',url)}
};
