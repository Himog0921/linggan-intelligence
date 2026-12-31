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
