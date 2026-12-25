import { cleanup, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { lazyPanel } from './lazyPanel';
import { useState } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { MaterialDeskLoadBoundary, PanelLoadBoundary } from './PageLoadFailure';

function ThrowingPanel({ shouldThrow, label }: { shouldThrow: boolean; label: string }) {
  if (shouldThrow) throw new Error('synthetic panel render failure');
  return <p>{label}</p>;
}

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe('PanelLoadBoundary and MaterialDeskLoadBoundary', () => {
  it('隔离单个面板渲染错误，保留兄弟区域状态并支持原地重试恢复', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => undefined);
    const onRetrySpy = vi.fn();

    function Harness() {
      const [draft, setDraft] = useState('保留中的正文草稿');
      const [broken, setBroken] = useState(true);
      return (
        <div>
          <input
            aria-label="正文草稿"
            value={draft}
            onChange={(event) => setDraft(event.target.value)}
          />
          <PanelLoadBoundary
            panelName="作品详情检查器"
            onRetry={() => {
              onRetrySpy();
              setBroken(false);
            }}
          >
            <ThrowingPanel shouldThrow={broken} label="检查器内容已恢复" />
          </PanelLoadBoundary>
        </div>
      );
    }

    render(<Harness />);
    expect(screen.getByRole('alert')).toHaveTextContent(
      '「作品详情检查器」暂时未能显示，页面其余部分仍可正常使用。',
    );
    expect(screen.getByLabelText('正文草稿')).toHaveValue('保留中的正文草稿');

    await userEvent.click(screen.getByRole('button', { name: '重试显示' }));
    expect(onRetrySpy).toHaveBeenCalledTimes(1);
    expect(screen.getByText('检查器内容已恢复')).toBeVisible();
    expect(screen.getByLabelText('正文草稿')).toHaveValue('保留中的正文草稿');
  });

  it('resetKey 变化时自动清除故障态', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => undefined);

    function Harness() {
      const [tab, setTab] = useState<'bad' | 'good'>('bad');
      return (
        <div>
          <button type="button" onClick={() => setTab('good')}>
            切换到正常项
          </button>
          <PanelLoadBoundary panelName="数据概览" resetKey={tab}>
            <ThrowingPanel shouldThrow={tab === 'bad'} label="新标签内容正常" />
          </PanelLoadBoundary>
        </div>
      );
    }

    render(<Harness />);
    expect(screen.getByRole('alert')).toHaveTextContent('「数据概览」暂时未能显示');

    await userEvent.click(screen.getByRole('button', { name: '切换到正常项' }));
    expect(screen.getByText('新标签内容正常')).toBeVisible();
  });

  it('MaterialDeskLoadBoundary 保留编辑保护文案并提供重试按钮', () => {
    vi.spyOn(console, 'error').mockImplementation(() => undefined);

    render(
      <MaterialDeskLoadBoundary>
        <ThrowingPanel shouldThrow label="不会显示" />
      </MaterialDeskLoadBoundary>,
    );

    const alert = screen.getByRole('alert');
    expect(alert).toHaveTextContent('页面内容未能载入，请检查网络或重新加载页面。');
    expect(alert).toHaveTextContent('可以切回正文或画布保存编辑，再重新加载。');
    expect(screen.getByRole('button', { name: '重试显示' })).toBeVisible();
    expect(screen.getByRole('button', { name: '重新加载页面' })).toBeVisible();
  });
});

it('面板首次下载失败后，重试重新请求模块且不重置旁边的草稿', async () => {
  vi.spyOn(console, 'error').mockImplementation(() => undefined);
  const load = vi.fn(async () => ({ default: () => <p>面板已载入</p> }))
    .mockRejectedValueOnce(new Error('synthetic download failure'));
  const DeferredPanel = lazyPanel(load, <p>正在打开…</p>);
  render(<>
    <input aria-label="本地编辑" />
    <PanelLoadBoundary preserveEditor><DeferredPanel /></PanelLoadBoundary>
  </>);
  const draft = screen.getByLabelText('本地编辑');
  await userEvent.type(draft, '保留草稿');
  await userEvent.click(await screen.findByRole('button', { name: '重试显示' }));
  expect(await screen.findByText('面板已载入')).toBeVisible();
  expect(load).toHaveBeenCalledTimes(2);
  expect(draft).toHaveValue('保留草稿');
});
