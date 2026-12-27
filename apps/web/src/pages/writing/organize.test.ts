import { describe, expect, it } from 'vitest';
import { emptyDocument, parsePlan, type Picked, type Plan, type Resolved, type WritingEvidence } from './api';
import { preparePicks, withOpening } from './selection';
import { combination, organize } from './organize';

function picked():Picked{
  return {source:{kind:'reader_quote',material_ref:crypto.randomUUID(),revision_ref:crypto.randomUUID(),evidence_ref:crypto.randomUUID()},label:'不可信的显示标题'};
}

function writing(title:string,...texts:string[]):Plan {
  const plan:Plan={plan_ref:crypto.randomUUID(),domain_ref:crypto.randomUUID(),revision:1,updated_at:'2026-12-26T20:00:00Z',title,document:emptyDocument(),sources:[]};
  plan.document.materials=preparePicks(plan.domain_ref,texts.map(picked));
  plan.sources=plan.document.materials.map((m,i):Resolved=>({state:'available',material_id:m.id,text:texts[i]!,title:null,context:null,profile_ref:null,expression_only:false}));
  return plan;
}

function commentEvidence(quote: string, before = '', after = ''): WritingEvidence {
  return {
    ref: crypto.randomUUID(), profile: crypto.randomUUID(), kind: 'comment', role: 'support',
    quote, text: { before, quote, after }, context: null, image: null,
    sourceVersion: '已核版本', observedAt: null, occurredAt: null,
  };
}

describe('私有写案与本地整理',()=>{
  it('首段只使用服务端返回的已核原话，不能覆盖已有正文',()=>{
    const p=writing('如何对作业？','孩子先写了数学。','作业本没有带回。');
    const first=withOpening(p);
    expect(first.document.paragraphs[0]?.text).toBe('有读者说，“孩子先写了数学。”');
    expect(withOpening(first)).toBe(first);
    p.sources[0]!.state='unavailable';
    expect(withOpening(p)).toBe(p);
  });
  it('精确去重，跨域只借表达，当前案可重复编辑',()=>{
    const x=picked();
    const others=preparePicks('mine',[x,x,{...picked(),domain:'other'}]);
    expect(others.map(m=>m.usage)).toEqual(['candidate','reference_only']);
    expect(preparePicks('mine',[x],others)).toEqual(others);
  });
  it('重复编辑和已有步骤不会重复推荐',()=>{
    const p=writing('作业怎么交接','家长后端操作，小朋友前端同步使用');
    p.sources[0]!.editorial_use='画出家庭端至孩子端的交接过程';
    expect(organize(p)[0]?.mode).toBe('reuse');
    p.document.paragraphs.push({id:crypto.randomUUID(),text:'家长录入作业，孩子打开清单。'});
    expect(organize(p)).toEqual([]);
  });
  it('同一句在不同任务下可以被采用或只留备选',()=>{
    const p=writing('周末作业什么时候开始写','我们知道有作业，到上学那天都没拿出来。');
    expect(organize(p)[0]?.mode).toBe('adapt');
    expect(organize({...p,title:'独立解题做到哪一步'})).toEqual([]);
  });
  it('提问保留疑问，独立研究使用限制不会丢失',()=>{
    const p=writing('同步清单','可不可以用手机同步？');
    p.sources[0]!.limits='尚未核实';
    expect(organize(p)[0]).toMatchObject({mode:'check',slot:'reference',reason:'尚未核实'});
  });
  it('只取有效来源，保留未核实和反例边界',()=>{
    const p=writing('课堂与表现','上课走神','孩子不听指令');
    p.sources[0]!.state='unavailable';
    Object.assign(p.sources[1]!,{expression_only:true,limits:'只作为独立反例对照。',editorial_use:'补充课堂任务'});
    expect(organize(p)).toEqual([]);
  });
  it('单篇已有材料+外篇表达形成编排，撤回一项后不再提供',()=>{
    const p=writing('交接作业','家长收到通知','自习室');
    p.sources[1]!.expression_only=true;
    p.sources[1]!.editorial_use='依次画出现场细节和最后一格';
    expect(organize(p).find(x=>x.mode==='reference')?.slot).toBe('visual');
    p.document.paragraphs=p.document.materials.map(m=>({id:crypto.randomUUID(),material_id:m.id,text:'现场'}));
    expect(combination(p)).toEqual({ text: expect.stringContaining('自己的示例'), materialIds: p.document.materials.map(item => item.id) });
    p.sources[0]!.state='unavailable';
    expect(combination(p)).toBeNull();
  });
  it('拒绝回执缺少素材、错误案号或未知引用',()=>{
    const p=writing('自拟','材料');
    expect(parsePlan(p,p.plan_ref).revision).toBe(1);
    expect(()=>parsePlan({...p,sources:[]},p.plan_ref)).toThrow();
    expect(()=>parsePlan(p,crypto.randomUUID())).toThrow();
    p.document.paragraphs.push({id:crypto.randomUUID(),material_id:'bad',text:'空'});
    expect(()=>parsePlan(p,p.plan_ref)).toThrow();
  });
});

describe('编辑增量与跨作品边界',()=>{
  it('动词相同不把作业遗漏推给课堂观察，也不把单独回答推给周末写作业',()=>{
    const p=writing('如何核对课堂上听到了什么','周一才想起周末漏了作业');
    p.sources[0]!.editorial_use='逐项核对作业清单';
    expect(organize(p)).toEqual([]);
    const q=writing('周末作业，怎么提前开始写','单独提问时能答出来');
    q.sources[0]!.editorial_use='向老师核对课堂要求';
    expect(organize(q)).toEqual([]);
  });
  it('表达建议需要匹配本篇的用途',()=>{
    const p=writing('家长和孩子怎样交接任务','');
    Object.assign(p.sources[0]!,{expression_only:true,editorial_use:'第一张找任务入口，第二张找到清单，第三张核更正'});
    expect(organize(p)[0]?.mode).toBe('reference');
    expect(organize({...p,title:'课堂上看着走神，孩子有没有听见'})).toEqual([]);
    p.document.paragraphs.push({id:crypto.randomUUID(),text:'已画清单和更正版本。'});
    expect(organize(p)).toEqual([]);
  });
  it('另一条经历只用于提醒遗漏条件，不能拿打卡证明因果',()=>{
    const p=writing('家长怎样把作业传达给孩子','兑换玩具后很兴奋');
    const src=p.sources[0]!;
    src.context='记下任务和打卡兑换的过程';
    expect(organize(p)).toEqual([]);
    p.document.paragraphs.push({id:crypto.randomUUID(),text:'只要同步一下，孩子就会独立完成。'});
    expect(organize(p)[0]?.slot).toBe('contrast');
    src.context=null;
    expect(organize(p)).toEqual([]);
  });
  it('转述须有紧邻证据，不能从同一评论较远处的老师推断说话人',()=>{
    const p=writing('课堂观察','还能答出来');
    p.sources[0]!.context='“〔还能答出来〕”这是老师的原话。';
    expect(withOpening(p).document.paragraphs[0]?.text).toBe('有读者转述老师的话，“还能答出来”');
    p.sources[0]!.context='老师找我说过。我觉得〔还能答出来〕';
    expect(withOpening(p).document.paragraphs[0]?.text).toBe('有读者说，“还能答出来”');
  });
  it('明确整套起稿时以原话开篇，只带可用切口及步骤，其余保留在材料里',()=>{
    const p=writing('如何分辨','切口','限制','原话','步骤','不可用的步骤');
    const slots=['approach','constraint','quote','step','step'];
    p.document.materials.forEach((item,i)=>{item.source={kind:'selection_fragment',topic_ref:crypto.randomUUID(),plan_ref:crypto.randomUUID(),revision_ref:crypto.randomUUID(),fragment_key:'f'+i,slot_key:slots[i]!};});
    p.sources[2]!.evidence=[commentEvidence('原话')];
    p.sources[4]!.state='unavailable';
    const next=withOpening(p,true);
    expect(next.document.paragraphs.map(x=>x.text)).toEqual(['有读者说，“原话”','切口','步骤']);
    expect(next.document.materials).toHaveLength(5);
    expect(withOpening(next,true)).toBe(next);
  });
});

it('跨作品已采用图序后只补缺口，收尾已写则不再建议',()=>{
  const p=writing('交接作业','家长收到作业通知','借用图序');
  Object.assign(p.sources[1]!, { expression_only: true, editorial_use: '将任务入口和细节按两张图片展示' });
  p.document.paragraphs=p.document.materials.map((m,i)=>({id:crypto.randomUUID(),material_id:m.id,text:i?'第一张展示入口，第二张展示清单':'家长收到作业通知'}));
  expect(combination(p)?.text).toContain('结尾');
  p.document.paragraphs.push({id:crypto.randomUUID(),text:'临时更正了，去哪里查？'});
  expect(combination(p)).toBeNull();
});

it('同一条转述从手选和选题组合开篇时保留同一说话人', () => {
  const plan = writing('课堂观察', '还能答出来');
  const source = plan.sources[0]!;
  const evidence = commentEvidence(source.text!, '家长记下老师说：“', '”');
  source.evidence = [evidence, commentEvidence('另一条独立的发言')];
  const expected = '有读者转述老师的话，“还能答出来”';
  expect(withOpening(plan).document.paragraphs[0]?.text).toBe(expected);

  plan.document.materials[0]!.source = {
    kind: 'selection_fragment', topic_ref: crypto.randomUUID(), plan_ref: crypto.randomUUID(),
    revision_ref: crypto.randomUUID(), fragment_key: 'quote', slot_key: 'quote',
  };
  expect(withOpening(plan, true).document.paragraphs[0]?.text).toBe(expected);
  expect(organize(plan)[0]?.text).toBe(expected);
  source.evidence.push(commentEvidence(source.text!, '另一位家长写：', ''));
  expect(withOpening(plan, true).document.paragraphs[0]?.text).toBe('“还能答出来”');
  source.evidence = [commentEvidence('未对应到原句的研究转述')];
  expect(withOpening(plan, true)).toBe(plan);
  expect(organize(plan)).toEqual([]);
});

it('跨域作品缺少明确写法时只作来源参考', () => {
  const plan = writing('面向家长的入门说明', '第一张图拍到了自习室的门头');
  const card = plan.document.materials[0]!;
  card.source = { kind: 'work', profile_ref: crypto.randomUUID(), evaluation_ref: crypto.randomUUID() };
  card.usage = 'reference_only';
  const source = plan.sources[0]!;
  source.expression_only = true;
  expect(organize(plan)).toEqual([]);
  source.editorial_use = '第一张图交代场景，第二张图标注一个判断细节';
  expect(organize(plan)[0]).toMatchObject({ mode: 'reference', slot: 'visual', text: source.editorial_use });
});
