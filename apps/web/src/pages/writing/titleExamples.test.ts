import { describe, expect, it } from 'vitest';
import type { Note } from '../insights/api';
import type { TopicDetail } from '../insights/topicsApi';
import type { Plan } from './api';
import { rankTitles, titleCandidates, titleContext } from './titleExamples';

const draft = (title:string, text=''):Plan => ({
  domain_ref:'domain', plan_ref:'draft', title, revision:1, updated_at:'2026-06-01', sources:[],
  document:{materials:[],layout:{},paragraphs:[{id:'p',text}]},
});
const note = (title:string, likes:string|null='480', saves:string|null='67') =>
  ({title,ref:title,likes,saves,comments:null,domain:'domain',own:false,evaluation:'ev'}) as Note;

function recommend(plan:Plan, items:Note[], scores?:Map<string,number>, topic?:TopicDetail) {
  const c=titleContext(plan,topic);
  return rankTitles(titleCandidates(items,plan),new Set(),c.words,scores,c.motifs,c.adjacent);
}

describe('长尾选题和原作动作', () => {
  it('核对交作业不混入热门作业启动或泛清单，向量仅补充相容线索', () => {
    const plan=draft('交作业前要核对些什么？','把书包放在旁边。');
    const items=['作业磨蹭拖拉怎么办','执行功能游戏清单','怎样把作业本带齐','孩子没交作业，别急着怪他'];
    const rows=recommend(plan,items.map(t=>note(t)),new Map(items.map(t=>[t,.94])));
    expect(rows.map(r=>r.title)).toEqual([items[3],items[2]]);
    expect(rows.map(r=>r.matchKind)).toEqual(['specific','adjacent']);
    expect(titleContext(plan).searches).toContain('交作业');
  });

  it('识别催促场景，剔除同字异义及无可靠互动依据的数据', () => {
    const plan=draft('孩子要出门了，怎样少催两次？','孩子忘带练习册，书包也没收好。');
    const rows=recommend(plan,[note('学习习惯从小培养',null,null),note('孩子忘带课本','2',null),
      note('威胁式育儿催生拖拉'),note('被催眠是什么体验'),note('家长忍不住催怎么办'),
      note('如何整理书包',null,'301')]);
    expect(rows.map(r=>r.title)).toEqual(['如何整理书包','家长忍不住催怎么办']);
  });

  it('迟迟才写作业时，往前挪时间不匹配姿势或无关的疑问句',()=>{
    const topic={decision:'孩子总到周一早上才写作业，什么时候值得把时间往前挪？'} as TopicDetail;
    const rows=recommend(draft('周一赶作业，先查哪一步','把练习纸放进书包。'),[
      note('写作业懒散往前趴，阅读书写障碍怎么练'),note('我是什么时候发现自己有阅读障碍的？'),
      note('作业拖拉？试试这些方法'),note('明明知道作业迟早要写，为什么就是动不了'),
    ],undefined,topic);
    expect(rows.map(r=>r.title).sort()).toEqual(['作业拖拉？试试这些方法','明明知道作业迟早要写，为什么就是动不了']);
  });

  it.each([
    ['读课文老是漏字怎么办','读漏一行该如何提醒','训练阅读理解的三个步骤'],
    ['写字太丑怎么练','从字迹潦草到工整','孩子写字怎么这么慢'],
    ['字母总写反','镜面书写如何辨别','汉字书写基础'],
    ['听写生字反复出错','把抄写换成默写试试','每周识字和汉字故事'],
    ['孩子写作业一直拖拉','开始动笔之前卡在哪','小学生时间管理方法'],
    ['孩子在学校被欺负','校园霸凌怎么办','社交能力训练'],
  ])('优先细分动作，区分宽泛参考 %s',(title,direct,broad)=>{
    const rows=recommend(draft(title),[note(broad,'99000'),note(direct,'50')]);
    expect(rows[0]).toMatchObject({title:direct,matchKind:'specific'});
  });

  it('选题决策比标题和正文举例更优先',()=>{
    const plan=draft('书包里放什么','还记得上次孩子忘带书的时候吗？');
    const topic={decision:'读课文时为什么总会漏字？',scene:'亲子朗读',themes:[]} as unknown as TopicDetail;
    const rows=recommend(plan,[note('收拾书包不忘带材料'),note('跳行和漏字的区别')],undefined,topic);
    expect(rows.map(r=>r.title)).toEqual(['跳行和漏字的区别']);
  });
});

describe('标题参考的读者问题与原作研究',()=>{
  it('幼儿园老师建议检查不能用劝退代替，原作有关联也不放宽条件',()=>{
    const plan=draft('幼儿园老师开始暗示我家孩子 ADHD');
    const c=titleContext(plan);
    expect(c.searches).toContain('幼儿园');
    const other=note('老师暗示要劝退怎么办','50000');
    const direct=note('听了幼儿园老师建议去做检查');
    const results=rankTitles(titleCandidates([other,direct],plan),new Set([other.ref]),c.words,undefined,c.motifs,c.adjacent);
    expect(results.map(r=>r.title)).toEqual([direct.title]);
  });
  it('从已有原话和追问补全空标题，屏蔽不可用及仅供表达的来源',()=>{
    const plan=draft('未命名写案');
    const topic={questions:[{question:'被老师约谈后如何寻求学校支持？'}],
      evidence:[{role:'limit',quote:'不想让孩子被区别对待',context:{parentQuote:'想找老师减免作业'}}]} as unknown as TopicDetail;
    expect(titleContext(plan,topic).searches).toContain('老师');
    const s={material_id:'1',profile_ref:null,context:null,title:null,text:'辅导作业时家长忍不住发火'};
    plan.sources=[{...s,state:'unavailable'},{...s,state:'available',expression_only:true}];
    expect(titleContext(plan).searches).not.toContain('辅导作业');
    plan.sources=[{...s,state:'available'}];
    expect(titleContext(plan).searches).toContain('辅导作业');
  });
  it('同一角度优先有可核验作品研究的原作，缺少证据不加权',()=>{
    const template=note('老师沟通的几种方法','600');
    const enriched=note('和老师沟通的四个步骤','100');
    const support={identity:'external',allowedUse:'content',studyPreview:{
      state:'available',shortAction:'先说和老师沟通时发生的事',fragment:'f',revision:'r',proofCount:1,
    }};
    const lead=(proofCount:number)=>recommend(draft('如何跟老师沟通'),[template,{...enriched,workSummary:{
      ...support,studyPreview:{...support.studyPreview,proofCount},
    }} as unknown as Note])[0]?.ref;
    expect(lead(0)).toBe(template.ref);
    expect(lead(1)).toBe(enriched.ref);
  });
  it('区分周末安排与报刊、父母身份与成人学历',()=>{
    expect(recommend(draft('低配周末怎么过'),[note('接受南方周末采访'),note('小学阶段抓什么放什么')])
      .map(r=>r.title)).toEqual(['小学阶段抓什么放什么']);
    expect(recommend(draft('高知家长的落差'),[note('本人也上了985'),note('清华爸爸如何面对陪读')])
      .map(r=>r.title)).toEqual(['清华爸爸如何面对陪读']);
  });
});

it('标题只有反思时补用正文的具体动作，仍保留主问题',()=>{
  const plan=draft('怎么找到合适的思路','以前让孩子把生字抄十遍。');
  const c=titleContext(plan);
  expect(c.searches).toContain('抄写');
  expect(recommend(plan,[note('别再抄写，试试这几步')])).toHaveLength(1);
});

it('核验有效的评论可在同等条件下打破平局，不能把无关原作推入候选',()=>{
  const related=note('跟老师沟通的三个方法','610');
  const withComments=(title:string)=>({...note(title,'500'),workSummary:{
    allowedUse:'content',commentCheck:{verifiedRevision:'r',verifiedEffective:'6'},
  }}) as unknown as Note;
  const items=[related,withComments('和老师沟通的两种方式'),withComments('给孩子准备什么早餐')];
  expect(recommend(draft('怎么跟老师沟通'),items).map(n=>n.title)).toEqual([items[1]!.title,related.title]);
});
