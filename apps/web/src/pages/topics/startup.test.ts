import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { beginInitialTopics, beginTopics, contextUrl } from './startup';
import { requestJson } from '../../shared/api';

vi.mock('../../shared/api', async (actual) => ({ ...(await actual<typeof import('../../shared/api')>()), requestJson: vi.fn() }));

const fixture = { defaultDomainRef: 'alpha', domains: [{ domainRef: 'alpha', name: '甲', status: 'active', targetCount: 10, sampleCount: null }] };
const summary = '/api/local/topic-map/summary?domainRef=alpha&referenceWindowDays=30';
const runs = '/api/local/topic-research/runs?domainRef=alpha';

function start() {
  const route = new AbortController();
  return { route, job: beginTopics({ signal: route.signal, url: location.href } as Request) };
}
beforeEach(() => {
  vi.mocked(requestJson).mockReset().mockResolvedValue(fixture);
  history.replaceState(null, '', '/topics');
  sessionStorage.clear();
});
afterEach(() => {
  history.replaceState(null, '', '/');
  sessionStorage.clear();
});

it('hands each exact initial request over once without changing its body', async () => {
  const { job } = start();
  const signal = new AbortController().signal;
  expect(requestJson).toHaveBeenCalledTimes(1);
  expect(await job?.take(contextUrl,signal)).toEqual(fixture);
  expect(vi.mocked(requestJson).mock.calls.map(([url]) => url)).toEqual([contextUrl, summary, runs]);
  for (const path of [summary,runs]) {
    expect(job?.take(path + '&different=true',signal)).toBeUndefined();
    expect(await job?.take(path,signal)).toBe(fixture);
    expect(job?.take(path,signal)).toBeUndefined();
  }
  expect(job?.take(contextUrl,signal)).toBeUndefined();
  job?.dispose();
});
it('does not start on a deep link, restored domain or workspace', () => {
  for (const path of ['/topics?domain=bravo','/topics?tm=1&domainRef=alpha','/topics/offline-review','/topics/abc','/login']) {
    history.replaceState(null,'',path);
    expect(start().job).toBeNull();
  }
  history.replaceState(null,'','/topics');
  sessionStorage.setItem('linggan.topic-map.view','{}');
  expect(start().job).toBeNull();
  expect(requestJson).not.toHaveBeenCalled();
});
it('does not launch dependent requests after a failed, malformed or domainless context', async () => {
  const signal=new AbortController().signal;
  vi.mocked(requestJson).mockRejectedValueOnce(new Error('forbidden'));
  const failed=start().job;
  await expect(failed?.take(contextUrl,signal)).rejects.toThrow('forbidden');
  failed?.dispose();
  for (const value of [{defaultDomainRef:'alpha'}, {defaultDomainRef:null,domains:[]}]) {
    vi.mocked(requestJson).mockResolvedValueOnce(value);
    const {job}=start();
    await job?.take(contextUrl,signal);
    job?.dispose();
  }
  expect(vi.mocked(requestJson).mock.calls.map(([path])=>path)).toEqual([contextUrl,contextUrl,contextUrl]);
});
it('cancels initial requests on route cancellation, page exit or disposal and never reuses them', async () => {
  for (const mode of ['cancel','pagehide','dispose']) {
    const {job,route}=start();
    const signal=new AbortController().signal;
    await job?.take(contextUrl,signal);
    if (mode==='cancel') route.abort();
    if (mode==='pagehide') window.dispatchEvent(new Event('pagehide'));
    if (mode==='dispose') job?.dispose();
    for (const [,init] of vi.mocked(requestJson).mock.calls.slice(-3)) expect(init?.signal?.aborted).toBe(true);
    expect(job?.take(summary,signal)).toBeUndefined();
  }
});
it('never hands data to another location, and preserves cancellation on an adopted request', async () => {
  const {job}=start();
  const current=new AbortController();
  await job?.take(contextUrl,current.signal);
  void job?.take(summary,current.signal);
  current.abort();
  expect(vi.mocked(requestJson).mock.calls[1]?.[1]?.signal?.aborted).toBe(true);
  history.replaceState(null,'','/login');
  expect(job?.take(runs,new AbortController().signal)).toBeUndefined();
  job?.dispose();
});

it('starts before the route import and transfers request ownership exactly once', async () => {
  const take = beginInitialTopics();
  expect(requestJson).toHaveBeenCalledTimes(1);
  const controller = new AbortController();
  const route = {signal:controller.signal,url:location.href} as Request;
  const owner = take(route);
  expect(take(route)).toBeNull();
  const signal = new AbortController().signal;
  expect(await owner?.take(contextUrl,signal)).toEqual(fixture);
  expect(vi.mocked(requestJson).mock.calls.map(([path]) => path)).toEqual([contextUrl, summary, runs]);
  controller.abort();
  expect(owner?.take(summary,signal)).toBeUndefined();
  expect(vi.mocked(requestJson).mock.calls.every(([,options]) => options?.signal?.aborted)).toBe(true);
});

it.each(['session','moved','cancelled'])('drops the pending first read when the requested scope changes (%s)', async change => {
  const take = beginInitialTopics();
  const signal = new AbortController();
  if(change === 'session')sessionStorage.setItem('linggan.topic-map.view','{}');
  if(change === 'moved')history.replaceState(null,'','/login');
  if(change === 'cancelled')signal.abort();
  expect(take({signal:signal.signal,url:location.href} as Request)).toBeNull();
  await Promise.resolve();
  expect(requestJson).toHaveBeenCalledTimes(1);
  expect(vi.mocked(requestJson).mock.calls[0]?.[1]?.signal?.aborted).toBe(true);
});

it('does not start or yield reads for a stored session or filtered URL', () => {
  for(const path of ['/topics?domain=bravo','/topics/workspace','/topics#picker','/topics']) {
    history.replaceState(null,'',path);
    if(path==='/topics')sessionStorage.setItem('linggan.topic-map.view','{}');
    const take=beginInitialTopics();
    expect(take({url:location.href,signal:new AbortController().signal} as Request)).toBeNull();
  }
  expect(requestJson).not.toHaveBeenCalled();
});
