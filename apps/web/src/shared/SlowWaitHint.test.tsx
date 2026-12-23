import { act, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { SlowWaitHint } from './SlowWaitHint';

describe('SlowWaitHint 分级等待提示', () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it('3 秒内静默，3 秒后明示等待区域，10 秒后提供局部重试与返回动作', () => {
    const onRetry = vi.fn();
    const onCancel = vi.fn();
    render(
      <SlowWaitHint
        active
        subject="所选领域的作品"
        hint="可先调整筛选。"
        onRetry={onRetry}
        onCancel={onCancel}
      />,
    );
    expect(screen.queryByRole('status')).toBeNull();

    act(() => {
      vi.advanceTimersByTime(3000);
    });
    expect(screen.getByRole('status')).toHaveTextContent('正在读取所选领域的作品，请稍候。可先调整筛选。');
    expect(screen.queryByRole('button', { name: '重新读取' })).toBeNull();

    act(() => {
      vi.advanceTimersByTime(7000);
    });
    expect(screen.getByRole('status')).toHaveTextContent('读取所选领域的作品时间较长');
    fireEvent.click(screen.getByRole('button', { name: '重新读取' }));
    fireEvent.click(screen.getByRole('button', { name: '返回上一页' }));
    expect(onRetry).toHaveBeenCalledTimes(1);
    expect(onCancel).toHaveBeenCalledTimes(1);
  });

  it('读取结束后立即清除提示并重置计时', () => {
    const { rerender } = render(<SlowWaitHint active subject="评论研究概览" />);
    act(() => {
      vi.advanceTimersByTime(10000);
    });
    expect(screen.getByRole('status')).toBeInTheDocument();
    rerender(<SlowWaitHint active={false} subject="评论研究概览" />);
    expect(screen.queryByRole('status')).toBeNull();
  });
});
