import { it, expect } from 'vitest';
import type { Plan } from './api';
import { titleContext, type TitleNote } from './titleExamples';
import { rankTitleLanes, titleLookup } from './titleLanes';

const context = titleContext({
  title:'周一出门前，孩子忘带课本怎么办',sources:[],
  document:{materials:[],paragraphs:[],layout:{}},
} as unknown as Plan);
const note=(title:string,ref:string)=>({ref,title,likes:'700',saves:'100',domain:'d',evaluation:'ev'} as TitleNote);

it('同题优先，结构只保留一个同型示例，合并查询不超出接口限制',()=>{
  const terms=titleLookup(context);
  expect(terms).toContain('忘带');
  expect(terms.length).toBeLessThanOrEqual(16);
  expect(new Set(terms).size).toBe(terms.length);
  const rows=rankTitleLanes([
    note('孩子放学后，先别急着检查作业','a'),
    note('小学生收拾书包总是忘带课本','b'),
    note('孩子放学后，先别急着让他写作业','c'),
  ],new Set(),context);
  expect(rows.map(r=>r.lane)).toEqual(['topic','structure']);
  expect(rows[1]?.template).toContain('【');
});

it('仅可借表达的原作即使被选题关联，也不会展示为同题事实',()=>{
  const rows=rankTitleLanes([
    {...note('整理书包总是忘带课本','a'),titleUse:'expression_only'},
    {...note('孩子放学后，先别急着检查作业','b'),titleUse:'expression_only'},
  ],new Set(['a','b']),context);
  expect(rows.map(r=>r.lane)).toEqual(['structure']);
});
