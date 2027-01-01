import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, within } from '@testing-library/react';
import { expect, it, vi } from 'vitest';
import { readTitleExamples, type Note } from '../insights/api';
import { StudioTitles } from './StudioTitles';
import type { Plan } from './api';

vi.mock('../insights/api', async original=>({
  ...await original<typeof import('../insights/api')>(), readTitleExamples:vi.fn(), detail:vi.fn(),
}));
vi.mock('./titleLanes',async original=>({
  ...await original<typeof import('./titleLanes')>(),
  rankTitleLanes:(notes:Note[])=>notes.map(note=>note.ref==='peer'
    ? {...note,lane:'topic',matchKind:'specific',reason:'物品核对'}
    : {...note,lane:'structure',matchKind:'adjacent',pattern:'反差',template:'明明【行动】，怎么还【结果】？',
      hint:'把期待和意外结果放在一起。'}),
}));

const draft:Plan={
  domain_ref:'d',plan_ref:'plan',revision:1,title:'出门前先收拾书包',updated_at:'2026-05-04',sources:[],
  document:{layout:{},materials:[],paragraphs:[{id:'first',text:'孩子说忘带课本。'}]},
};
function mount(includeTopic=true){
  const note=(ref:string,title:string)=>({ref,title,evaluation:'e',domain:'d',likes:'120',saves:'55',own:false}) as Note;
  const items = [note('structure','明明睡得早，怎么还晚起？')];
  if (includeTopic) items.unshift(note('peer','整理书包的三个步骤'));
  vi.mocked(readTitleExamples).mockResolvedValue(items);
  const apply=vi.fn(),keep=vi.fn();
  render(<QueryClientProvider client={new QueryClient()}>
    <StudioTitles draft={draft} memberRef="member" ideas={[]} setIdeas={keep} apply={apply}/>
  </QueryClientProvider>);
  return {apply,keep};
}

it('同题和结构同时展示且独立溯源，没有封面时仍可查看出处', async ()=>{
  const {apply,keep}=mount();
  const topic=await screen.findByRole('region',{name:'同题参考'});
  const structure=screen.getByRole('region',{name:'可借结构'});
  expect(within(topic).getByRole('button',{name:/整理书包.*赞 120.*藏 55/})).toBeVisible();
  expect(within(topic).queryByText('套用结构')).toBeNull();
  expect(within(structure).getByText('把期待和意外结果放在一起。')).toBeVisible();
  expect(within(structure).getByTitle('暂无可用封面')).toBeVisible();
  fireEvent.click(within(structure).getByRole('button',{name:/明明睡得早/}));
  expect(await screen.findByRole('dialog',{name:'素材出处'})).toBeVisible();
  expect(apply).not.toHaveBeenCalled();
  expect(keep).not.toHaveBeenCalled();
});

it('套用只打开草案，输入法确认不会保存，Tab 选中下一处，回车只留作备选', async ()=>{
  const {apply,keep}=mount(false);
  fireEvent.click(await screen.findByRole('button',{name:'套用结构'}));
  expect(screen.getByText(/暂无同题原作/)).toBeVisible();
  const field=screen.getByRole<HTMLInputElement>('textbox',{name:'按结构改写标题'});
  const selected=()=>field.value.slice(field.selectionStart!,field.selectionEnd!);
  expect(field).toHaveFocus();
  expect(selected()).toBe('【行动】');
  expect(within(screen.getByRole('region',{name:'可借结构'})).getByRole('button',{name:'用作标题'})).toBeDisabled();
  fireEvent.change(field,{target:{value:'明明装进书包，怎么还【结果】？'}});
  field.setSelectionRange(6,6);
  fireEvent.keyDown(field,{key:'Tab'});
  expect(selected()).toBe('【结果】');
  const completed='明明装进书包，怎么还忘带？';
  fireEvent.change(field,{target:{value:completed}});
  fireEvent.keyDown(field,{key:'Enter',isComposing:true});
  expect(keep).not.toHaveBeenCalled();
  fireEvent.keyDown(field,{key:'Enter'});
  expect(keep).toHaveBeenCalledWith([completed]);
  expect(apply).not.toHaveBeenCalled();
});

it('取消与应用结构草稿不串入自拟内容，确认应用时保留旧标题', async ()=>{
  const {apply,keep}=mount(false);
  const activate=await screen.findByRole('button',{name:'套用结构'});
  fireEvent.click(screen.getByText('自拟备选标题'));
  const own=screen.getByLabelText('本次写作的标题草案');
  fireEvent.change(own,{target:{value:'自拟标题'}});
  fireEvent.click(activate);
  const lane=within(screen.getByRole('region',{name:'可借结构'}));
  fireEvent.click(lane.getByRole('button',{name:'取消'}));
  expect(own).toHaveValue('自拟标题');
  expect(keep).not.toHaveBeenCalled();
  fireEvent.click(lane.getByRole('button',{name:'套用结构'}));
  const completed='明明整理好了，怎么还忘了带？';
  fireEvent.change(lane.getByRole('textbox'),{target:{value:completed}});
  fireEvent.click(lane.getByRole('button',{name:'用作标题'}));
  expect(apply).toHaveBeenCalledWith(completed);
  expect(keep).toHaveBeenCalledWith([draft.title,completed]);
  expect(own).toHaveValue('自拟标题');
});
