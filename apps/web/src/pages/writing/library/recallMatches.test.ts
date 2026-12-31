import { it, expect } from 'vitest';
import { writingStage } from './rail';
import type { LibraryItem } from './model';
import { recallMatches } from './recallMatches';

it('正文选区尚未到文末时不提前进入结尾，短开头及收尾词按 V13 判断',()=>{
  const tail = '你家最容易漏在哪一步？';
  const text = '起'.repeat(20)+'\n\n'+'中'.repeat(78-tail.length)+'\n\n'+tail;
  expect(text).toHaveLength(102);
  expect(writingStage(text,20,tail)).toBe('开头');
  expect(writingStage(text,100,tail)).toBe('正文');
  expect(writingStage(text,102,tail)).toBe('结尾');
  expect(writingStage(text,102,'这天回家后开始整理。')).toBe('正文');
  expect(writingStage('句'.repeat(112),112,'今天')).toBe('正文');
});

it('只在有上下文依据时提示积累，正文已用过和只读素材不重复提示',()=>{
  const row:LibraryItem={id:'1',label:'句式',saved:true,kind:'personal',title:'手记',text:'一早才想起来还差一项。'};
  const rows=[row,{...row,id:'2',text:'收书包时核对清单。'},{...row,id:'3',text:'记得穿鞋。'},
    {...row,id:'4',text:'我把书包放在门口。',referenceOnly:true}];
  const result=recallMatches(rows,'周一早上检查书包','收书包时核对清单。','正文',new Map([['1',.68],['2',.91]]));
  expect(result.map(hit=>hit.item.id)).toEqual(['1']);
  expect(recallMatches(rows,'','','正文')).toEqual([]);
});
