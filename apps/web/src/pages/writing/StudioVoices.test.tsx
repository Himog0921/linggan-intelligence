import { fireEvent, render, screen, within } from '@testing-library/react';
import { expect, it, vi } from 'vitest';
import type { ReaderMaterial } from '../insights/materialsApi';
import type { Plan } from './api';
import { insertExtract } from './draftFlow';
import { EvidenceProvider, rankEvidence } from './evidence';
import { StudioVoices } from './StudioVoices';
import { Comment } from './library/Comments';
import { Dock } from './library/Dock';
import { readerItems, type LibraryItem } from './library/model';
import { useRail } from './library/rail';
import type { Library } from './library/useLibrary';

const draft: Plan = {
  domain_ref:'d', plan_ref:'p', title:'整理书包', revision:1, updated_at:'2026-06-01', sources:[],
  document:{materials:[],layout:{},paragraphs:[{id:'1',text:'整理书包，从最小的口袋开始。'}]},
};
const reader = {
  domain:'d', profile:'source', ref:'reader', revision:'r1', uses:[], counter:true, workTitle:'出门前的准备',
  quotes:[{ref:'e',text:'我们家整理书包要半小时。',citation:{
    ref:'e',profile:'source',role:'counter',quote:'我们家整理书包要半小时。',
  }}],
} as unknown as ReaderMaterial;

it('材料级反例仅凭已核对的逐条反例引证开放只读对照，不把同一材料其它话当成反例', () => {
  const quote=reader.quotes[0]!;
  const citation=quote.citation!;
  const rows=readerItems({...reader,quotes:[quote,{...quote,citation:undefined},
    {...quote,citation:{...citation,profile:'other'}},{...quote,citation:{...citation,role:'support'}},
    {...quote,citation:{...citation,ref:'different'}},{...quote,text:'原话改变'},{...quote,text:'  '}]});
  expect(rows).toHaveLength(1);
  const item=rows[0]!;
  expect(item).toMatchObject({label:'反例',referenceOnly:true,candidate:{material:{usage:'reference_only'},source:{expression_only:true}}});
  expect(rankEvidence(rows,'反例','整理书包')).toEqual([item]);
  expect(rankEvidence(rows,'现场','整理书包')).toEqual([]);
  expect(insertExtract(draft,undefined,item)).toBeNull();
  expect(insertExtract(draft,undefined,{...item,referenceOnly:false})).toBeNull();
  const library={rail:{},bookmark:{isPending:false}} as unknown as Library;
  render(<Comment highlight={false} library={library} item={item} stage="正文" terms={[]} onAttach={vi.fn()} onInsert={vi.fn()} trace={vi.fn()}/>);
  expect(screen.getByText('仅供对照')).toBeVisible();
  expect(screen.queryByRole('button',{name:/插入/})).toBeNull();
});

it('同一原话只占一个原声槽位，换一轮也不在反例、共鸣、追问间重复', () => {
  const voice:LibraryItem={id:'x',kind:'reader',label:'原话',title:'整理书包',text:'但我家整理书包没有用，怎么办？'};
  const items=[voice,{...voice,id:'other'}, {...voice,id:'question',text:'想问整理书包需要多久？'}];
  render(<EvidenceProvider owner="me" draft={draft} library={{items,loading:false,personalLoading:false,readerLoading:false}}>
    <StudioVoices plan={draft} count={1} locate={vi.fn()} write={vi.fn()} shared={vi.fn()} lab={vi.fn()} cover={vi.fn()} />
  </EvidenceProvider>);
  expect(screen.getAllByText(voice.text)).toHaveLength(1);
  expect(screen.getByRole('article',{name:'反例参考'})).toHaveTextContent(voice.text);
  expect(screen.getByRole('article',{name:'追问参考'})).toHaveTextContent('想问整理书包需要多久？');
  fireEvent.click(screen.getByRole('button',{name:'换一轮'}));
  expect(screen.getAllByText(voice.text)).toHaveLength(1);
});

it('随文推荐排除本稿已写段落，主动查看旧稿仍能找到', () => {
  const copy=draft.document.paragraphs[0]!.text;
  function Harness() {
    const rail=useRail('feed');
    const library={rail,title:draft.title,account:{},draftLines:[draft.title,copy],items:[
      {id:'saved-opening',kind:'personal',label:'旧稿',saved:true,title:draft.title,text:copy},
      {id:'other',kind:'personal',label:'手记',saved:true,title:'旧笔记',text:'书包里有没有要交的纸？'},
    ]} as unknown as Library;
    return <Dock library={library} contextText={copy} onInsert={vi.fn()} onAttach={vi.fn()} marks={[]} />;
  }
  render(<Harness/>);
  const suggestions=within(screen.getByRole('region',{name:'随文推荐'}));
  expect(suggestions.queryAllByText(copy)).toHaveLength(0);
  expect(suggestions.getAllByText('书包里有没有要交的纸？').length).toBeGreaterThan(0);
  fireEvent.click(screen.getByRole('button',{name:'旧稿'}));
  expect(suggestions.getAllByText(copy).length).toBeGreaterThan(0);
});
