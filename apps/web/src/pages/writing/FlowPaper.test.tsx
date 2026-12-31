import { useRef, useState } from 'react';
import { render, screen, fireEvent, act } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, expect, it, vi } from 'vitest';
import { EvidenceProvider } from './evidence';
import type { Plan, Paragraph } from './api';
import { FlowPaper } from './FlowPaper';
import { insertExtract, type Cursor } from './draftFlow';
import { textRuns, toCursor } from './paperRanges';
import { loadSpacing, storeSpacing } from './paperSpacing';

const rows:Paragraph[]=[{id:'a',text:'周一😀'},{id:'b',text:'漏交作业'},{id:'c',text:'你怎么核对？'}];
const draft:Plan={
  plan_ref:'draft',domain_ref:'domain',title:'交作业',revision:1,updated_at:'',
  document:{paragraphs:rows,materials:[],layout:{}},sources:[],
};
const memory={id:'memo1',kind:'personal' as const,label:'手记',title:'周一作业',text:'收书包前核对作业'};
const library={items:[memory],loading:false,readerLoading:false,personalLoading:false};
const save=vi.fn();
const collect=vi.fn();
const notice=vi.fn();

function Paper({start=rows}:{start?:Paragraph[]}) {
  const [active,onActive]=useState<string>();
  const cursor=useRef<Cursor | undefined>(undefined);
  const [separators,setSeparators]=useState(()=>new Map<string,string>());
  const [paragraphs,set]=useState(start);
  const plan={...draft,document:{...draft.document,paragraphs}};
  return <EvidenceProvider docked owner="me" draft={plan} library={library}>
    <FlowPaper draft={plan} separators={separators} setSeparators={setSeparators} cursor={cursor}
      active={active} onActive={onActive} onEdit={next=>{set(next);save(next);}} onCollect={collect}
      onInsert={vi.fn()} onCompose={vi.fn()} onNotice={notice} onMove={vi.fn()} onRemove={vi.fn()}
      onSource={vi.fn()} checking={false}/>
  </EvidenceProvider>;
}

beforeEach(()=>{localStorage.clear();vi.clearAllMocks();});

it('连续选取、复制和剪切多段，再通过原位置粘贴，始终保留同一输入框',async()=>{
  const user=userEvent.setup();
  render(<Paper/>);
  const field=screen.getByRole('textbox') as HTMLTextAreaElement;
  await user.click(field);
  const text='周一😀\n\n漏交作业\n\n你怎么核对？';
  expect(field).toHaveValue(text);
  field.setSelectionRange(2,text.indexOf('核对'));
  fireEvent.select(field);
  expect((await user.copy())?.getData('text/plain')).toBe(text.slice(2,text.indexOf('核对')));
  expect(screen.queryByRole('group',{name:'选区操作'})).toBeNull();
  await user.cut();
  expect(field).toHaveValue('周一核对？');
  expect(save).toHaveBeenLastCalledWith([{id:'a',text:'周一核对？'}]);
  expect(field.selectionStart).toBe(2);
  await user.paste();
  expect(screen.getByRole('textbox')).toBe(field);
  expect(field).toHaveValue(text);
});

it('回删空行后可继续合并前后段，重按回车时不跳光标，后续段落标识稳定',async()=>{
  const user=userEvent.setup();
  render(<Paper/>);
  const field=screen.getByRole('textbox') as HTMLTextAreaElement;
  await user.click(field);
  field.setSelectionRange(6,6);
  await user.keyboard('{Backspace}');
  expect(field).toHaveValue('周一😀\n漏交作业\n\n你怎么核对？');
  await user.keyboard('{Backspace}');
  expect(field).toHaveValue('周一😀漏交作业\n\n你怎么核对？');
  expect(field.selectionStart).toBe(4);
  await user.keyboard('{Enter}明天');
  expect(field).toHaveValue('周一😀\n明天漏交作业\n\n你怎么核对？');
  expect(field.selectionStart).toBe(7);
  expect(save.mock.lastCall![0][2]).toEqual(rows[2]);
});

it('末段行内取材只绑定第三段，回车输入法确认不会误挂证据，定位只选择这一段',async()=>{
  const user=userEvent.setup();
  render(<Paper/>);
  const field=screen.getByRole('textbox') as HTMLTextAreaElement;
  await user.click(field);
  const body=field.value;
  fireEvent.compositionStart(field);
  fireEvent.change(field,{target:{value:body+'＠',selectionStart:body.length+1}});
  fireEvent.keyDown(field,{key:'Enter',isComposing:true});
  expect(screen.queryByRole('listbox')).toBeNull();
  fireEvent.compositionEnd(field);
  await user.keyboard('{Tab}');
  expect(field).toHaveValue(body);
  expect(field.selectionStart).toBe(body.length);
  expect(save).not.toHaveBeenCalled();
  await user.click(screen.getByRole('button',{name:'第 3 段的出处'}));
  await user.click(screen.getByRole('button',{name:'定位'}));
  await act(async()=>{await new Promise(resolve=>requestAnimationFrame(resolve));});
  expect(field.value.slice(field.selectionStart,field.selectionEnd)).toBe('你怎么核对？');
});

it('跨段替换摘录保留前后文字，混合或不可见来源不进入自写区',()=>{
  const run=textRuns(rows,new Map())[0]!;
  const at=toCursor(run.spans,2,run.text.indexOf('核对'));
  const value=insertExtract(draft,at,memory);
  expect(value?.plan.document.paragraphs).toEqual([{id:'a',text:'周一'+memory.text+'核对？'}]);
  const mixed=[rows[0]!,{...rows[1]!,material_id:'revoked'},rows[2]!];
  expect(insertExtract({...draft,document:{...draft.document,paragraphs:mixed}},at,memory)).toBeNull();
  const {container}=render(<Paper start={mixed}/>);
  expect(screen.getAllByRole('textbox').map(node=>(node as HTMLTextAreaElement).value)).toEqual(['周一😀','你怎么核对？']);
  expect(container.innerHTML).not.toContain('漏交作业');
});

it('空稿首行输入、粘贴多段和中文选区替换不丢失焦点，不因空行产生空白正文',async()=>{
  const user=userEvent.setup();
  render(<Paper start={[]}/>);
  const field=screen.getByRole('textbox') as HTMLTextAreaElement;
  await user.type(field,'第一段');
  await user.paste('\n \n第二段\n第三段');
  expect(save.mock.lastCall![0].map((p:Paragraph)=>p.text)).toEqual(['第一段','第二段','第三段']);
  field.setSelectionRange(1,field.value.length-1);
  await user.keyboard('合并');
  expect(field).toHaveValue('第合并段');
  expect(field).toHaveFocus();
  expect(field.selectionStart).toBe(3);
});

it('连续中文输入只记录最终确认的词，不把候选拼音写进稿件或历史',()=>{
  render(<Paper/>);
  const field=screen.getByRole('textbox') as HTMLTextAreaElement;
  const original=field.value;
  fireEvent.compositionStart(field);
  for (const tail of ['z','zuo','zuoye','作业'])fireEvent.change(field,{target:{value:original+tail}});
  expect(save).not.toHaveBeenCalled();
  fireEvent.compositionEnd(field);
  expect(field).toHaveValue(original+'作业');
  expect(save).toHaveBeenCalledOnce();
});

it('选中两段文字后用行内命令，退出时还原原来的选区',async()=>{
  const user=userEvent.setup();
  render(<Paper/>);
  const field=screen.getByRole('textbox') as HTMLTextAreaElement;
  await user.click(field);
  field.setSelectionRange(2,10);
  const original=field.value;
  await user.keyboard('/{Escape}');
  expect(field).toHaveValue(original);
  expect([field.selectionStart,field.selectionEnd]).toEqual([2,10]);
  expect(save).not.toHaveBeenCalled();
});

it('重开时按成员、领域、稿件和版本恢复单回车，不缓存正文或关联素材',()=>{
  storeSpacing(draft,'me',new Map([['b','\n'],['c','\n\n']]));
  const restored=loadSpacing(draft,'me');
  expect(textRuns(rows,restored)[0]?.text).toBe('周一😀\n漏交作业\n\n你怎么核对？');
  expect(JSON.stringify(localStorage)).not.toContain('作业');
  expect(loadSpacing(draft,'someone').size).toBe(0);
  expect(loadSpacing({...draft,revision:2},'me').size).toBe(0);
  expect(loadSpacing({...draft,domain_ref:'different'},'me').size).toBe(0);
  expect(loadSpacing({...draft,plan_ref:'different'},'me').size).toBe(0);
});
