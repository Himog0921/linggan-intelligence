// Offline editor. Use existing licensed studies and the user's current draft only.
// These cues describe editorial moves; they never classify a child, account or author.
import type { Material, Plan, Resolved, Slot } from './api';
import { readerOpening, readableParagraphs, verifiedQuoteOpening } from './presentation';

export interface Suggestion {
  materialId:string;
  slot:Slot;
  title:string;
  text:string;
  reason:string;
  mode:'reuse'|'adapt'|'reference'|'check';
}

function normalized(value:string){
  return value.toLowerCase().replace(/[^\p{L}\p{N}]+/gu,'');
}
function overlap(a:string,b:string){
  const left=Array.from(normalized(a)),right=normalized(b);
  if(!left.length||!right.length)return 0;
  if(right.includes(left.join('')))return 1;
  const pairs=new Set(left.slice(1).map((c,i)=>left[i]+c));
  return pairs.size?[...pairs].filter(p=>right.includes(p)).length/pairs.size:0;
}

const lenses = {
  delivery:/交接|传达|通知|清单|同步|家长群|作业群|发给|收到|任务入口|查看任务|录入|发.{0,4}家长|更正后/,
  begin:/开工|动笔|拖延|磨蹭|才写|没.{0,4}拿出来|不会拿出来|开写|启动|开始写|拿出|打开.{0,6}本|第一步/,
  check:/漏项|遗漏|忘记|漏了|少写|漏写|没做|想起来|检查|核对|补作业/,
  instruction:/上课|听课|课堂|听讲|没听|不听讲|讲得慢|指令|坐姿|走神|分心|提问|不专心/,
  recall:/提示|提醒|提一下|记得|独立|一对一|不会做|自己能做|同类题|记不住|隔.{0,2}周/,
  incentive:/兑换|奖励|打卡|积分|奖品|玩具/,
  handwriting:/书写|写字|握笔|落笔|字迹|笔画/,
  homework:/作业|书包|周一|周日|周末|本子/,
} as const;
// A shared activity is more useful than generic characters such as “家长” or “孩子”.
function activities(text:string){
  const labels:string[]=[];
  for(const key of ['delivery','instruction','recall','incentive','handwriting'] as const){
    if(lenses[key].test(text))labels.push(key);
  }
  if(lenses.begin.test(text)||(!labels.length&&(lenses.check.test(text)||lenses.homework.test(text))))labels.push('getting-started');
  return labels;
}
function related(value:string,focus:string){
  const target=activities(focus);
  const from=activities(value);
  if(target.length&&from.length)return from.some(a=>target.includes(a));
  const concrete=(v:string)=>v.replace(/孩子|自己|老师|家长|小朋友|一个|我们|什么|怎么|可以|就是/g,'');
  const a=concrete(value),b=concrete(focus);
  return Math.min(normalized(a).length,normalized(b).length)>=4&&Math.max(overlap(a,b),overlap(b,a))>.3;
}
function duplicate(value:string,body:string){
  return overlap(value,body)>.74 || (/家长.{0,12}(录入|添加|操作|输入)/.test(value)
    && /家长.{0,12}(录入|添加|操作|输入)/.test(body)&&/孩子|小朋友/.test(body));
}
const steps=/一步|步骤|第一|第二|入口|对照|顺序|图序|分镜|分栏|结构|图[一二三]|依次/;
const unresolved=/待核实|无法确认|仍需核对|缺少依据/;
function propose(card:Material,src:Resolved,focus:string,body:string):Suggestion|null{
  const materialId=card.id;
  const text=src.text?.trim()||'';
  const hint=src.editorial_use?.trim();
  const limit=src.limits?.trim().replace(/。{2,}/g,'。');
  const item=(slot:Slot,title:string,content:string,reason:string,mode:Suggestion['mode']):Suggestion=>({
    materialId,slot,title,text:content,reason:limit||reason,mode,
  });
  if(src.expression_only||card.usage==='reference_only'){
    if(limit?.includes('反例'))return null;
    if(!hint||duplicate(hint,body))return null;
    if(focus&&activities(hint).length&&!related(hint,focus))return null;
    if(lenses.delivery.test(hint)&&lenses.delivery.test(body)&&/更正|最新版/.test(body))return null;
    const visual=steps.test(hint)||/图|封面|画面|照片/.test(hint);
    return item(visual?'visual':'reference',visual?'借图序，换成本篇的画面':'借表达方式',hint,'只借写法，不推断本行业事实。','reference');
  }
  if(text&&duplicate(text,body))return null;
  if(card.source.kind==='selection_fragment'){
    if(!text)return null;
    const key=card.source.slot_key;
    const slot=/open|hook|lead|^quote$/.test(key)?'opening':/image|visual|cover/.test(key)?'visual':/end|close/.test(key)?'ending':/contrast|counter/.test(key)?'contrast':'body';
    const excerpt=key==='quote'?verifiedQuoteOpening(src):text;
    return excerpt?item(slot,'沿用选题的讲法',excerpt,'从选中的讲法提取，请对照原始依据。','reuse'):null;
  }
  if(card.source.kind==='work'){
    if(!hint||duplicate(hint,body)||focus&&!related(hint+' '+(src.title??''),focus))return null;
    return item(steps.test(hint)?'visual':'body','这篇已有可借的写法',hint,'源自已有作品研究。','reuse');
  }
  if(!text)return null;
  const fits=!focus||related(text,focus)||!!(hint&&related(hint,focus));
  const context=src.context??'';
  // Only challenge a causal claim if the actual comment contains an additional condition.
  if(lenses.delivery.test(focus)&&/只要.{0,32}就|足以证明|一定会/.test(body)&&lenses.incentive.test(text)
    && /打卡|兑换/.test(context)&&/任务/.test(context)&&!lenses.incentive.test(body)){
    return item('contrast','把结果和条件一起写','另一条记录还提到了任务打卡和兑换奖励。仅凭这些记录，无法断定孩子是因为看到了清单才完成任务。','保留这条发言的条件，不能拼成同一家庭的经历。','adapt');
  }
  const question=/[?？]|能不能|可不可以|是否|可以.{0,16}吗/.test(text);
  if(question){
    if(!fits)return null;
    return item('reference','保留读者的问题','有读者问，“'+text+'”','提问不能证明功能、效果或经历。','check');
  }
  if(!fits)return null;
  if(lenses.instruction.test(focus)&&/坐姿|手乱动|身体动作/.test(text)&&!/坐姿|手部动作/.test(body)){
    return item('contrast','把看到的动作单列出来','记录时把坐姿和手部动作单列一栏。旁边只写这一次老师给出的任务、孩子实际做到了哪一步。','不同课堂的描述不能拼成一次观察。','adapt');
  }
  if(lenses.check.test(text)&&lenses.homework.test(focus)&&!/逐项|逐条|收书包前/.test(body)){
    return item('contrast','先分清开工和检查','这条留言提到，“'+text+'”\n可以先问哪一步已经做了，再把任务清单和完成记录逐项核对。','核对是编辑建议，遗漏原因未知。','adapt');
  }
  if(lenses.begin.test(text)&&(lenses.homework.test(focus)||lenses.delivery.test(focus))&&!/打开.{0,5}本子|拿出.{0,6}本子/.test(body)){
    return item('body','把知道和动手分开','先让孩子指出第一项任务，再看要用的东西有没有拿出来。可以试着把“开始写”换成“打开这一本”。','这是可尝试的动作，未证明有效。','adapt');
  }
  if(lenses.instruction.test(text)&&lenses.instruction.test(focus)&&/提问|回应|回答|做完|答题/.test(text)&&!/实际(完成|做了)|当时要求/.test(body)){
    return item('contrast','把观察和回应分开','请家长记下三件事，老师当时要求什么、看见了什么、孩子实际上做了哪一步。','分开记录不同时间和不同孩子，不能据动作判断理解程度。','adapt');
  }
  if(lenses.recall.test(text)&&lenses.recall.test(focus)&&/想起|记得|提一下|提示|隔/.test(text)&&!/提示后|提示前/.test(body)){
    return item('body','记录给提示前后的变化','先记课堂上做到哪一步。隔一段时间再独立试一次，停住时记下给了什么提示，之后又做到了哪一步。','提醒内容和实际效果需要另查。','adapt');
  }
  if(hint&&!duplicate(hint,body)&&!unresolved.test(hint)){
    return item(steps.test(hint)?'visual':'body','沿用已有研究的建议',hint,'采用前核对这段原话的使用条件。','reuse');
  }
  if(!body&&text.length>6)return item('opening','从读者的经历开篇',readerOpening(text,src.context),'仅代表该条发言。','reuse');
  return null;
}

export function organize(plan:Plan):Suggestion[]{
  const paragraphs=readableParagraphs(plan);
  const body=paragraphs.map(p=>p.text).join('\n');
  const focus=plan.title.trim()||body;
  const results:Suggestion[]=[];
  for(const card of plan.document.materials){
    if(card.usage==='adopted'||paragraphs.some(p=>p.material_id===card.id))continue;
    const src=plan.sources.find(x=>x.material_id===card.id&&x.state==='available');
    if(!src)continue;
    const rec=propose(card,src,focus,body);
    if(rec&&!results.some(x=>x.text===rec.text))results.push(rec);
  }
  return results;
}

export function combination(plan: Plan): { text: string; materialIds: string[] } | null {
  const paragraphs = readableParagraphs(plan);
  const used = plan.sources.filter(source => source.state === 'available' && paragraphs.some(part => part.material_id === source.material_id));
  const body = paragraphs.map(part => part.text).join('\n');
  const facts = used.filter(source => !source.expression_only && source.text?.trim());
  const expressions = used.filter(source => source.expression_only && source.editorial_use?.trim());
  const matches = (lens: RegExp) => facts.filter(source => lens.test(source.text ?? ''));
  const result = (text: string, ...groups: Resolved[][]) => {
    if (groups.some(group => !group.length)) return null;
    const materialIds = Array.from(new Set(groups.flat().map(source => source.material_id)));
    return materialIds.length >= 2 && !duplicate(text, body) ? { text, materialIds } : null;
  };
  const hasSequence = /第一张|图一/.test(body) && /第二张|图二/.test(body);
  if (hasSequence && expressions.length) {
    if (/[?？]|结尾|收尾/.test(body)) return null;
    return result('图序已经齐了。结尾可以问，“如果老师临时改了页码，孩子会去哪儿确认？” 把读者遇到的交接困难留给这一问。', matches(lenses.delivery), expressions);
  }
  return result('先问任务在哪看，再示范第一步怎么做。最后一张图留三格，写下任务入口、先做什么、还有什么要确认。', matches(lenses.delivery), matches(lenses.begin))
    ?? result('画成两栏，开工前拿出第一项要用的本子，收书包前拿清单逐项核对。结尾问一句，“你家最容易卡在哪一步？”', matches(lenses.homework), matches(lenses.check))
    ?? result('把老师看到的动作和孩子完成的任务并排。不同发言分开呈现，只核对同一节课的要求与回应。', matches(lenses.instruction))
    ?? result('把开头的具体问题放在封面，第二张拍判断时要看的细节，最后一张留给读者自己核对。画面用自己的示例。', facts, expressions);
}
