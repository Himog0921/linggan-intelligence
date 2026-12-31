import {QueryClient, QueryClientProvider} from '@tanstack/react-query';
import {fireEvent, render, screen} from '@testing-library/react';
import {beforeEach, expect, it, vi} from 'vitest';
import {detail, type Detail} from '../insights/api';
import type { ReaderMaterial } from '../insights/materialsApi';
import {readerItems} from './library/model';
import type {Library} from './library/useLibrary';
import {StudioLab} from './StudioLab';

vi.mock('../insights/api', async load => ({ ...await load<typeof import('../insights/api')>(), detail:vi.fn() }));
const sample = {
  ref:'profile', domain:'domain', own:false, title:'每天做好三件事', body:'只要先坐下就能做完。',
  published:'2026-06-21T10:00:00+08:00', workSummary:{allowedUse:'content'},
} as unknown as Detail;
function fixture(profile:string,domain='domain') {
  return readerItems({
    profile, domain, revision:'revision', ref:'material', uses:[], workTitle:'观察' + profile, observedAt:'2026-08-01T09:00:00Z',
    quotes:[
      {ref:'after',text:'我家这样也没用。',occurredAt:'2026-06-21T02:01:00Z'},
      {ref:'equal',text:'同一时刻',occurredAt:'2026-06-21T02:00:00Z'},
      {ref:'before',text:'发稿之前',occurredAt:'2026-06-21T09:59:00+08:00'},
      {ref:'unknown',text:'缺时间',occurredAt:null},
      {ref:'contradict',text:'事件时间不可代替引证时间',occurredAt:'2026-08-01T09:00:00Z',
        citation:{ref:'contradict',profile,occurredAt:'2026-06-20T09:00:00Z'}},
      {ref:'other',text:'跨作品',citation:{ref:'other',profile:'wrong',occurredAt:'2026-08-01T09:00:00Z'}},
    ],
  } as unknown as ReaderMaterial);
}

function mount() {
  const library = {
    scope:{domain:'domain',owner:'me',role:'operator'}, readers:{},
    items:[...fixture('profile'), ...fixture('second'), ...fixture('outside','elsewhere')],
  } as unknown as Library;
  render(<QueryClientProvider client={new QueryClient()}><StudioLab library={library} onClose={vi.fn()}/></QueryClientProvider>);
}
beforeEach(() => {
  vi.resetAllMocks();
  vi.mocked(detail).mockImplementation(async ref => ({...sample,ref}));
});

it('同行盲测只依据正文和标题检查，揭晓后展示同篇严格晚于发稿的原话，换篇重新隐藏', async () => {
  mount();
  expect(await screen.findByText('承诺的 3 项，读者能逐项找到吗？')).toBeVisible();
  expect(screen.queryByText('我家这样也没用。')).toBeNull();
  expect(screen.queryByText(/观察outside/)).toBeNull();
  expect(detail).toHaveBeenCalledWith('profile',undefined,expect.any(AbortSignal),'domain');
  fireEvent.click(screen.getByText('揭晓真实留言与判断'));
  expect(await screen.findByText('我家这样也没用。')).toBeVisible();
  expect(screen.queryByText(/同一时刻|发稿之前|缺时间|跨作品|事件时间不可代替/)).toBeNull();
  fireEvent.click(screen.getByRole('button',{name:'下一篇'}));
  await screen.findByText('承诺的 3 项，读者能逐项找到吗？');
  expect(screen.queryByText('我家这样也没用。')).toBeNull();
});
it.each([{own:true},{domain:'outside'},{workSummary:{allowedUse:'restricted'}},{published:'2026-06-21'}])(
  '团队作品、跨域、使用受限或缺精确发布时间均不开放核对 %j', async patch => {
    vi.mocked(detail).mockResolvedValue({...sample,...patch} as Detail);
    mount();
    expect(await screen.findByText(/请切换作品/)).toBeVisible();
    expect(screen.queryByText('揭晓真实留言与判断')).toBeNull();
  });
