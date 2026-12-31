import { afterEach, expect, it, vi } from 'vitest';
import { listPlans, setPlanVisibility } from './api';

const ref = '00000000-0000-4000-8000-000000000001';
afterEach(()=>vi.unstubAllGlobals());

it('普通列表和已移除列表独立翻页，移除与恢复使用账号范围内同一个稿件地址', async () => {
  const request = vi.fn(async (url:string,init:RequestInit)=>{
    if (init.method==='GET') return Response.json({items:[],next_cursor:null});
    expect(url).toBe('/api/insights/writing-plans/'+ref+'/visibility');
    expect(init.method).toBe('PUT');
    const body = JSON.parse(String(init.body));
    expect(body.domain_ref).toBe('d');
    return Response.json({plan_ref:ref,removed:body.removed});
  });
  vi.stubGlobal('fetch',request);
  await listPlans('d');
  await listPlans('d','after',undefined,true);
  expect(request.mock.calls[0]![0]).toBe('/api/insights/writing-plans?domain_ref=d');
  expect(request.mock.calls[1]![0]).toBe('/api/insights/writing-plans?domain_ref=d&cursor=after&removed=true');
  await expect(setPlanVisibility('d',ref,true)).resolves.toEqual({ref,removed:true});
  await expect(setPlanVisibility('d',ref,false)).resolves.toEqual({ref,removed:false});
});

it('回执缺失、稿件或移除状态不匹配不能当成操作成功', async () => {
  for (const response of [{plan_ref:ref},{plan_ref:ref,removed:false},{plan_ref:ref.replace(/1$/,'2'),removed:true}]) {
    vi.stubGlobal('fetch',vi.fn(async()=>Response.json(response)));
    await expect(setPlanVisibility('d',ref,true)).rejects.toMatchObject({failure:{kind:'invalid_response'}});
  }
});
