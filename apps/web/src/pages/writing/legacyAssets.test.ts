import { beforeEach, expect, it, vi } from 'vitest';
import { changeWritingAssets, decodeAssets, type Asset } from './assetsApi';
import { guideKey } from './methods/guides';
import { importLocalAssets } from './legacyAssets';

vi.mock('./assetsApi', async original => ({ ...await original<typeof import('./assetsApi')>(), changeWritingAssets: vi.fn() }));
const member = 'writer', domain = 'learning';
const collection = (who = member,area = domain) => 'writing-collection:v1:' + JSON.stringify([who,area]);
const method = {name:'从现场到行动',steps:['scene','action']};
const note = {id:'note:1',text:'先写一个动作',date:'2026-12-30'};
const draft = 'draft:w:r:p';
const set = (key: string,value: unknown) => localStorage.setItem(key,JSON.stringify(value));

beforeEach(() => {
  localStorage.clear();
  vi.resetAllMocks();
  vi.mocked(changeWritingAssets).mockImplementation(async (_domain,_action,items) => items as Asset[]);
});

it('只搬当前账号和领域的手记、来源指针、写法及本篇提示，成功后不重复发送', async () => {
  set(collection(), {notes:[note],refs:[draft]});
  set(collection('other'), {notes:[note],refs:[]});
  set(collection(member,'other'), {notes:[note],refs:[]});
  set(guideKey(member,domain),[method]);
  set(guideKey(member,domain,'plan'),[method]);
  set(guideKey('other',domain),[method]);
  const result = await importLocalAssets(member,domain,[]);
  expect(result.importFailed).toBe(false);
  expect(changeWritingAssets).toHaveBeenCalledWith(domain,'import',[
    {kind:'note',key:note.id,value:{text:note.text,date:note.date}},
    {kind:'extract',key:draft,value:{}},
  ]);
  expect(changeWritingAssets).toHaveBeenCalledWith(domain,'import',[{kind:'method',key:method.name,value:method}]);
  expect(changeWritingAssets).toHaveBeenCalledWith(domain,'import',[{kind:'guide',key:'plan',value:method}]);
  await importLocalAssets(member,domain,[]);
  expect(changeWritingAssets).toHaveBeenCalledTimes(3);
  expect(Object.keys(localStorage).sort()).toEqual([collection('other'),collection(member,'other'),guideKey('other',domain)].sort());
});

it('网络失败不清空旧手记，其他类别继续导入，重试时只补缺项', async () => {
  set(collection(),{notes:[note],refs:[]});
  set(guideKey(member,domain),[method]);
  vi.mocked(changeWritingAssets).mockImplementation(async (_domain,_action,items) => {
    if (items[0]?.kind === 'note') throw new Error('网络中断');
    return items as Asset[];
  });
  expect((await importLocalAssets(member,domain,[])).importFailed).toBe(true);
  expect(localStorage.getItem(collection())).toContain(note.text);
  expect(localStorage.getItem(guideKey(member,domain))).toBeNull();
  vi.mocked(changeWritingAssets).mockResolvedValueOnce([]);
  expect((await importLocalAssets(member,domain,[])).importFailed).toBe(false);
  expect(localStorage.getItem(collection())).toBeNull();
});

it('旧数据按批从最早到最近导入，保留原顺序', async () => {
  set(collection(), {notes:Array.from({length:41},(_,i) => ({...note,id:'note:'+i})),refs:[]});
  await importLocalAssets(member,domain,[]);
  const calls = vi.mocked(changeWritingAssets).mock.calls;
  expect(calls.map(([, ,items]) => items.length)).toEqual([1,40]);
  expect(calls[1]?.[2][0]?.key).toBe('note:0');
});

it('解码拒绝把原作正文当成摘录或把无效结构显示给用户', () => {
  const items = [{kind:'method',key:method.name,value:method},{kind:'extract',key:draft,value:{}}];
  expect(decodeAssets({items})).toEqual(items);
  expect(() => decodeAssets({items:[{kind:'extract',key:draft,value:{text:'原文'}}]})).toThrow();
  expect(() => decodeAssets({items:[{kind:'guide',key:'p',value:{name:'稿',steps:['unknown']}}]})).toThrow();
});
