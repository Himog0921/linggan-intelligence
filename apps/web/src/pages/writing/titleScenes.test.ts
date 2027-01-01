import { describe,expect,it } from 'vitest';
import type { Note } from '../insights/api';
import type { Plan } from './api';
import { titleCandidates,titleContext,rankTitles } from './titleExamples';

function review(title:string, ...titles:string[]) {
  const draft = {title,domain_ref:'d',document:{materials:[],paragraphs:[],layout:{}},sources:[]} as unknown as Plan;
  const c = titleContext(draft);
  const notes = titleCandidates(titles.map((t,i)=>({
    title:t,ref:t,domain:'d',likes:i?'50':'5000',own:false,evaluation:'e',
  } as Note)),draft);
  const ranked = rankTitles(notes,new Set([titles[0]!]),c.words,new Map([[titles[0]!,.99]]),c.motifs,c.adjacent);
  return ranked.filter(row=>row.sameTopic).map(row=>row.title);
}

describe('同题参考必须符合原作中的情境与动作',()=>{
  it.each([
    ['家长群里又吵起来，如何回应','A娃应该怎么跟同学沟通','一年级家长群吵翻了'],
    ['家长怎么找数学学习资源','家长如何教育青春期孩子','当一位家长寻求数学学习资源时'],
    ['名校父母也被陪写作业整破防了','一位博士生谈自己的学习经历','学霸爸爸陪写作业，也会破防'],
    ['北京家长给孩子择校，怎么考虑学区','上海学区择校日记','北京小学择校时的几个误区'],
    ['双职工孩子写作业拖延怎么办','孩子写作业总是拖延怎么办','双职工家庭怎么处理作业拖拉'],
    ['周末怎么安排才是减负','我接受了南方周末采访','这个周末，带孩子放松的安排'],
    ['小学上课注意力不集中怎么办','专注力训练的几个小游戏','孩子上课总走神怎么办'],
    ['老师建议检查，幼儿园要怎么沟通','老师暗示劝退该怎么办','幼儿园班主任建议去医院检查'],
    ['学校对读写障碍孩子的支持不够','学校建议劝退','老师说你家孩子太特殊，我们管不了'],
    ['终于和读写障碍孩子和解了','学习困难的原因和解决办法','和读写困难娃和解的经历'],
  ])('%s', (query,bad,good)=>{
    expect(review(query,bad,good)).toEqual([good]);
  });
});
