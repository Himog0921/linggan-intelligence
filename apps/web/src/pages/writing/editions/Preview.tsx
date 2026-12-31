import { useEffect, useRef, useState } from 'react';
import { RenderError } from '../../workbench/renderer';
import { draw } from './card';
import type { Art } from './graphics';
import styles from './Editions.module.css';

export function Preview({ art }: { art: Art }) {
  const ref = useRef<HTMLCanvasElement>(null);
  const [message, setMessage] = useState('');
  const { title, body, theme, index, total, account } = art;
  useEffect(() => {
    const controller = new AbortController();
    const canvas = ref.current!;
    void draw(canvas, { title, body, theme, index, total, account }, controller.signal).then(() => setMessage('')).catch(error => {
      if (!controller.signal.aborted) setMessage(error instanceof RenderError ? error.message : '未能绘制图页，请重试。');
    });
    return () => controller.abort();
  }, [title, body, theme, index, total, account]);
  return <>
    <canvas className={styles.preview} width={1080} height={1440} ref={ref} aria-label={(index ? '内页 ' + index : '封面') + ' · ' + title} />
    {message && <p className={styles.meta} role="status">{message}</p>}
  </>;
}
