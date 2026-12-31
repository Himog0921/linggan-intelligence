import { useState } from 'react';
import { fireEvent, render, screen, within } from '@testing-library/react';
import { beforeEach, expect, it, vi } from 'vitest';
import type { Plan } from './api';
import type { Library } from './library/useLibrary';
import { arrange, collect, weave } from './canvasLayout';
import { WritingCanvas } from './WritingCanvas';

const materials = [
  { id:'a', usage:'candidate', slot:'opening', source:{ kind:'reader_quote', material_ref:'voice', revision_ref:'revision', evidence_ref:'quote' } },
  { id:'b', usage:'reference_only', slot:'body', source:{ kind:'work', profile_ref:'profile', evaluation_ref:'eval' } },
  { id:'c', usage:'candidate', slot:'body', source:{ kind:'work', profile_ref:'profile-2', evaluation_ref:'eval-2' } },
] satisfies Plan['document']['materials'];
const initial: Plan = {
  plan_ref:'plan', domain_ref:'domain', revision:1, updated_at:'2026-12-29', title:'周一赶作业',
  document:{ paragraphs:[{ id:'p',text:'自写开场。' }], layout:{}, materials },
  sources:materials.map(({ id }) => ({
    material_id:id,state:id === 'c' ? 'unavailable' : 'available', text:'原声' + id,
    title:'材料' + id, editorial_use:'表达参考', context:null, profile_ref:null,
  })),
};
const remember = vi.fn(async () => true);
const notice = vi.fn();
const changed = vi.fn<(value: Plan) => void>();
const latest = () => changed.mock.lastCall![0];
function WithEditor({ empty = false }: { empty?: boolean }) {
  const [plan,update] = useState(empty ? { ...initial,document:{ ...initial.document,materials:[] } } : initial);
  return <WritingCanvas plan={plan} checking={false} library={{ pocket:{}, remember } as unknown as Library}
    onMoveCard={vi.fn()} onOpenCard={vi.fn()} onChange={transform => {
      const next = transform(plan);
      changed(next);
      update(next);
    }} onWrite={vi.fn()} onTitle={vi.fn()}
    onFind={vi.fn()} onSelectSlot={vi.fn()} onSlot={vi.fn()} onNotice={notice} onRemove={vi.fn()} />;
}

const button = (name:string) => screen.getByRole('button',{ name });
beforeEach(() => { localStorage.clear(); vi.clearAllMocks(); });

it('五条泳道按实测高度避让，在预览槽位重新排序并过滤失效与仅可参考原文', () => {
  const cards = collect(initial,false,[]);
  const { rows,counts } = arrange(cards,{ b:310 },false,1440,{ id:'a',x:340,y:248 });
  expect(counts).toEqual([0,3,0,0,0]);
  expect(rows.map(row => row.id)).toEqual(['b','a','c']);
  expect(rows[1]?.point).toEqual({ x:332,y:408 });
  expect(weave(rows,false)).toEqual([expect.objectContaining({ text:'【参考原话】原声a',material_id:'a' })]);
  expect(weave(arrange(collect(initial,true,[]),{},false,1440).rows,false)).toEqual([]);
});

it('便签可换泳道、另存为个人手记、恢复本稿状态，拼入自写正文时不带标签', async () => {
  const view = render(<WithEditor empty />);
  expect(button('从素材库添加')).toBeVisible();
  const controls = screen.getAllByRole('button',{ name:'在此泳道记便签' });
  expect(controls).toHaveLength(5);
  fireEvent.click(controls[2]!);
  const input = screen.getByLabelText('便签内容');
  expect(input).toHaveFocus();
  fireEvent.change(input,{ target:{ value:'举个反例。' } });
  const card = screen.getByRole('group',{ name:/灵感便签：举个/ });
  fireEvent.click(within(card).getByRole('button',{ name:'反例' }));
  fireEvent.keyDown(card,{ altKey:true,key:'ArrowRight' });
  expect(card).toHaveStyle({ left:'932px',top:'86px' });
  fireEvent.click(button('存入手记'));
  expect(remember).toHaveBeenCalledWith('举个反例。');
  view.unmount();
  render(<WithEditor empty />);
  expect(screen.getByLabelText('便签内容')).toHaveValue('举个反例。');
  expect(button('反例')).toHaveAttribute('aria-pressed','true');
  fireEvent.click(button('按顺序拼入正文'));
  expect(latest().document.paragraphs[1]).toMatchObject({ text:'举个反例。',material_id:null });
  fireEvent.click(button('删除'));
  expect(button('从素材库添加')).toBeVisible();
});

it('素材批注、移动和拼稿都更新真实写案，保留原声关联', () => {
  render(<WithEditor />);
  expect(screen.queryByText('原声c')).toBeNull();
  const card = screen.getByRole('group',{ name:/读者原话：原声a/ });
  fireEvent.change(within(card).getByLabelText('素材备注'),{ target:{ value:'周一出门再检查。' } });
  fireEvent.keyDown(card,{ key:'ArrowRight',altKey:true });
  expect(latest().document.layout.a?.x).toBe(332);
  expect(latest().document.materials[0]?.slot).toBe('body');
  fireEvent.click(button('放大'));
  expect(button('110%')).toBeVisible();
  fireEvent.click(button('按顺序拼入正文'));
  expect(latest().document.paragraphs).toHaveLength(2);
  expect(latest().document.paragraphs[1]).toMatchObject({ text:'周一出门再检查。',material_id:'a' });
  expect(latest().document.materials[0]?.usage).toBe('adopted');
});

it('拖过泳道时预留位置，松开才写入画布布局，取消不改变稿件', () => {
  render(<WithEditor />);
  const card = screen.getByRole('group',{ name:/读者原话：原声a/ });
  fireEvent.pointerDown(card,{ pointerId:1,button:0,clientX:80,clientY:120 });
  fireEvent.pointerMove(card,{ pointerId:1,clientX:708,clientY:130 });
  expect(card).toHaveStyle({ left:'660px',top:'96px' });
  expect(changed).not.toHaveBeenCalled();
  fireEvent.pointerCancel(card,{ pointerId:1 });
  expect(card).toHaveStyle({ left:'32px',top:'86px' });
  expect(changed).not.toHaveBeenCalled();
  fireEvent.pointerDown(card,{ pointerId:2,button:0,clientX:80,clientY:120 });
  fireEvent.pointerMove(card,{ pointerId:2,clientX:708,clientY:130 });
  fireEvent.pointerUp(card,{ pointerId:2 });
  expect(latest().document.layout.a).toEqual({ x:632,y:86 });
  expect(latest().document.materials[0]?.slot).toBe('contrast');
  expect(changed).toHaveBeenCalledOnce();
});
