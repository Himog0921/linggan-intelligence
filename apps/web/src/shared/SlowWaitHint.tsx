import { useEffect, useState } from 'react';
import { ActionButton } from './ActionButton';
import styles from './SlowWaitHint.module.css';

export interface SlowWaitHintProps {
  /** 是否处于等待读取状态。变为 false 时重置计时。 */
  active: boolean;
  /** 正在读取的区域说明，如「所选领域的作品」「评论研究概览」。 */
  subject: string;
  /** 超过 3 秒时的补充提示（可说明用户仍可先进行哪些操作）。 */
  hint?: string;
  /** 超过 10 秒时提供的局部重试动作。 */
  onRetry?: () => void;
  /** 超过 10 秒时提供的返回或取消动作。 */
  onCancel?: () => void;
  cancelLabel?: string;
  slowMs?: number;
  verySlowMs?: number;
}

/**
 * 分级等待反馈（阶段 1）：
 * - 3 秒内不额外打断；
 * - 超过 3 秒明示具体等待区块；
 * - 超过 10 秒给出局部重试与退出/返回操作，不阻塞已有可用区域。
 */
export function SlowWaitHint({
  active,
  subject,
  hint,
  onRetry,
  onCancel,
  cancelLabel = '返回上一页',
  slowMs = 3000,
  verySlowMs = 10000,
}: SlowWaitHintProps) {
  const [stage, setStage] = useState<'none' | 'slow' | 'very_slow'>('none');

  useEffect(() => {
    if (!active) return;
    const t1 = window.setTimeout(() => setStage('slow'), slowMs);
    const t2 = window.setTimeout(() => setStage('very_slow'), verySlowMs);
    return () => {
      window.clearTimeout(t1);
      window.clearTimeout(t2);
      setStage('none');
    };
  }, [active, slowMs, verySlowMs]);

  if (!active || stage === 'none') return null;

  return (
    <div
      className={stage === 'very_slow' ? styles.waitRecovery : styles.waitHint}
      role="status"
      aria-live="polite"
      data-wait-stage={stage}
    >
      <p>
        {stage === 'very_slow'
          ? `读取${subject}时间较长，仍在等待服务器响应。${hint ? `${hint}` : ''}`
          : `正在读取${subject}，请稍候。${hint ? `${hint}` : ''}`}
      </p>
      {stage === 'very_slow' && (onRetry || onCancel) ? (
        <div className={styles.waitActions}>
          {onRetry ? (
            <ActionButton size="compact" variant="outline" onClick={onRetry}>
              重新读取
            </ActionButton>
          ) : null}
          {onCancel ? (
            <ActionButton size="compact" variant="quiet" onClick={onCancel}>
              {cancelLabel}
            </ActionButton>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}
