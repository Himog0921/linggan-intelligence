import type { CSSProperties } from "react";
import { formatCountBoundary } from "../../shared/formatting";
import type { syncProgress } from "./receiptStatus";
import styles from "./SyncProgress.module.css";

const count = (n: number) => formatCountBoundary(n).display;

export function SyncProgress({ progress, paused }: {
  progress: ReturnType<typeof syncProgress>;
  paused: boolean;
}) {
  const { details, images, total, processing, admitted, review, stopped, unavailable } = progress;
  const active = processing > 0 && !paused;
  return <section className={styles.progress} aria-label="本次同步进度">
    <div className={styles.summary} role="status">
      <strong>{active && <i className={styles.pulse} aria-hidden="true" />}
        {paused ? "刷新暂停" : processing ? count(processing) + " 篇处理中"
          : total > 0 && images === total ? "本次首图均可预览" : "本次同步结果"}</strong>
      {stopped > 0 && <span>{count(stopped)} 篇已停止</span>}
      {unavailable > 0 && <span>{count(unavailable)} 篇需核对可见性</span>}
      {review > 0 && <span>{count(review)} 篇待核对</span>}
      {admitted < total && <span>{count(total - admitted)} 篇未受理</span>}
      <span>{active ? "每 10 秒更新 · 可关闭弹窗" : "按本次选中的笔记统计"}</span>
    </div>
    <Meter label="详情已回写" value={details} total={total} />
    <Meter label="本次首图可预览" value={images} total={total} />
  </section>;
}

function Meter({ label, value, total }: { label: string; value: number; total: number }) {
  return <div className={styles.meter} role="progressbar" aria-label={label}
    aria-valuemin={0} aria-valuenow={value} aria-valuemax={total}>
    <span>{label}</span><b>{count(value)} / {count(total)} 篇</b>
    <div className={styles.track}><i style={{ "--fraction": value / total } as CSSProperties}/></div>
  </div>;
}
