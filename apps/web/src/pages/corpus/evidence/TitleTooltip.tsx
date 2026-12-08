import { useCallback, useEffect, useLayoutEffect, useRef, useState, type ReactNode, type RefObject } from 'react';
import { createPortal } from 'react-dom';
import styles from './TitleTooltip.module.css';
import { visibleAnchor } from './evidenceAnchor';

export type TitleTruncation = 'width' | 'lines';

export interface TitleTooltipOptions {
  /** 内容本身不截断、但需要完整说明时也显示（例如「+N」的其余主题）。 */
  always?: boolean;
  /** 悬停出现延迟，默认 280ms。 */
  delay?: number;
  /** 最大宽度，默认沿用证据库的宽度。 */
  maxWidth?: number;
  /** 非交互式提示内容，可包含封面预览。 */
  content?: ReactNode;
  /** 调整特定内容的浮层尺寸与内边距。 */
  className?: string;
}

export interface TitleTooltipController<T extends HTMLElement> {
  anchorRef: RefObject<T | null>;
  onEnter: () => void;
  onLeave: () => void;
  onFocus: () => void;
  onBlur: () => void;
  onPointerDown: () => void;
  /** 容器被隐藏或切走时立即收起：提示是 portal，不能留在原处。 */
  close: () => void;
  /** 可见内容是否被截断；调用方可用它决定是否给这一段文字增加键盘停靠点。 */
  truncated: boolean;
  tooltip: ReactNode;
}

const OPEN_DELAY = 280;
const CLOSE_DELAY = 120;
const GAP = 6;
const VIEWPORT_MARGIN = 8;

/**
 * Shows the full work title only when the visible title is actually clipped.
 *
 * The hint is a small local portal rather than a shared overlay framework: it is used by the evidence
 * work title and the cover title, which clip in different ways (single-line ellipsis vs two-line clamp).
 * It is anchored to the title, flips above the title when the viewport has no room below, and follows
 * scroll/resize so the table's local horizontal scroll cannot clip or strand it. Native `title` attributes
 * are removed from those triggers so the browser tooltip and this hint never appear together.
 */
export function useTitleTooltip<T extends HTMLElement>(text: string, truncation: TitleTruncation, options: TitleTooltipOptions = {}): TitleTooltipController<T> {
  const anchorRef = useRef<T>(null);
  const tipRef = useRef<HTMLDivElement>(null);
  const [open, setOpen] = useState(false);
  const [coords, setCoords] = useState<{ top: number; left: number } | null>(null);
  const [truncated, setTruncated] = useState(false);
  const openTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const closeTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const openNow = useRef(false);
  const hovered = useRef(false);
  const focused = useRef(false);
  const tipHovered = useRef(false);
  const suppressFocus = useRef(false);
  const truncationNow = useRef(truncation);
  const always = options.always ?? false;
  const delay = options.delay ?? OPEN_DELAY;
  const maxWidth = options.maxWidth;

  const clearOpenTimer = useCallback(() => {
    if (openTimer.current !== null) clearTimeout(openTimer.current);
    openTimer.current = null;
  }, []);

  const clearCloseTimer = useCallback(() => {
    if (closeTimer.current !== null) clearTimeout(closeTimer.current);
    closeTimer.current = null;
  }, []);

  const close = useCallback(() => {
    clearOpenTimer();
    clearCloseTimer();
    openNow.current = false;
    tipHovered.current = false;
    setOpen(false);
    setCoords(null);
  }, [clearCloseTimer, clearOpenTimer]);

  const isTruncated = useCallback(() => {
    if (always) return true;
    const element = anchorRef.current;
    if (!element) return false;
    return truncationNow.current === 'width'
      ? element.scrollWidth > element.clientWidth + 1
      : element.scrollHeight > element.clientHeight + 1;
  }, [always]);

  // 单条但溢出的文字也需要键盘取得完整提示；测量只在结果变化时更新，避免布局循环。
  const measureTruncated = useCallback(() => {
    const next = isTruncated();
    setTruncated(current => (current === next ? current : next));
  }, [isTruncated]);

  // 字体、视口或外层布局变化后重新判断是否截断；元素自身宽度由下方的 ResizeObserver 负责。
  useEffect(() => {
    if (always || typeof window === 'undefined') return;
    const onResize = () => measureTruncated();
    window.addEventListener('resize', onResize);
    return () => window.removeEventListener('resize', onResize);
  }, [always, measureTruncated]);

  const updatePosition = useCallback(() => {
    const anchor = anchorRef.current;
    const tip = tipRef.current;
    if (!anchor || !tip) return;
    const { box, workArea, laidOut } = visibleAnchor(anchor);
    if (laidOut && (box.right - box.left <= 1 || box.bottom - box.top <= 1)) {
      close();
      return;
    }
    if (box.bottom < 0 || box.top > window.innerHeight) {
      close();
      return;
    }
    const width = tip.offsetWidth;
    const height = tip.offsetHeight;
    let top = box.bottom + GAP;
    if (top + height > window.innerHeight - VIEWPORT_MARGIN) top = box.top - height - GAP;
    top = Math.max(VIEWPORT_MARGIN, Math.min(top, window.innerHeight - height - VIEWPORT_MARGIN));
    const minLeft = Math.max(workArea.left, 0) + VIEWPORT_MARGIN;
    const maxLeft = Math.min(workArea.right, window.innerWidth) - width - VIEWPORT_MARGIN;
    let left = Math.max(minLeft, Math.min(box.left, maxLeft));
    left = Math.max(VIEWPORT_MARGIN, Math.min(left, window.innerWidth - width - VIEWPORT_MARGIN));
    setCoords({ top, left });
  }, [close]);

  const show = useCallback((immediate: boolean) => {
    clearCloseTimer();
    if (openNow.current) return;
    if (!isTruncated()) return;
    clearOpenTimer();
    const reveal = () => {
      if (!isTruncated()) return;
      openNow.current = true;
      setOpen(true);
    };
    if (immediate) reveal();
    else openTimer.current = setTimeout(() => {
      openTimer.current = null;
      reveal();
    }, delay);
  }, [clearCloseTimer, clearOpenTimer, delay, isTruncated]);

  const maybeClose = useCallback(() => {
    clearOpenTimer();
    if (!openNow.current) return;
    if (hovered.current || focused.current || tipHovered.current) return;
    clearCloseTimer();
    closeTimer.current = setTimeout(() => {
      closeTimer.current = null;
      if (hovered.current || focused.current || tipHovered.current) return;
      close();
    }, CLOSE_DELAY);
  }, [clearCloseTimer, clearOpenTimer, close]);

  const onEnter = useCallback(() => {
    hovered.current = true;
    show(false);
  }, [show]);

  const onLeave = useCallback(() => {
    hovered.current = false;
    maybeClose();
  }, [maybeClose]);

  const onFocus = useCallback(() => {
    // A pointer press also focuses the title. That focus must not open the hint, or opening a detail
    // would leave it floating over the list; keyboard focus (tab/refocus) still opens it immediately.
    if (suppressFocus.current) {
      suppressFocus.current = false;
      return;
    }
    focused.current = true;
    show(true);
  }, [show]);

  const onBlur = useCallback(() => {
    focused.current = false;
    maybeClose();
  }, [maybeClose]);

  const onPointerDown = useCallback(() => {
    suppressFocus.current = true;
    close();
    // Focus normally lands right after pointerdown; clear the flag for later keyboard focus even if
    // this browser does not focus buttons on press.
    window.setTimeout(() => {
      suppressFocus.current = false;
    }, 0);
  }, [close]);

  useEffect(() => () => {
    clearOpenTimer();
    clearCloseTimer();
  }, [clearCloseTimer, clearOpenTimer]);

  useEffect(() => {
    truncationNow.current = truncation;
  }, [truncation]);

  useEffect(() => {
    if (!open) return;
    const onScroll = () => updatePosition();
    window.addEventListener('scroll', onScroll, true);
    window.addEventListener('resize', onScroll);
    return () => {
      window.removeEventListener('scroll', onScroll, true);
      window.removeEventListener('resize', onScroll);
    };
  }, [open, updatePosition]);

  useLayoutEffect(() => {
    if (!open) return;
    updatePosition();
  }, [open, updatePosition, text]);

  useEffect(() => {
    if (!open) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== 'Escape') return;
      event.stopPropagation();
      close();
    };
    document.addEventListener('keydown', onKeyDown, true);
    return () => document.removeEventListener('keydown', onKeyDown, true);
  }, [close, open]);

  // Width changes (inspector width, table local scroll, font swap) re-check truncation and move the hint.
  useEffect(() => {
    const anchor = anchorRef.current;
    if (always || !anchor || typeof ResizeObserver === 'undefined') return;
    const observer = new ResizeObserver(() => {
      measureTruncated();
      if (!isTruncated()) {
        close();
        return;
      }
      if (openNow.current) updatePosition();
    });
    observer.observe(anchor);
    return () => observer.disconnect();
  }, [always, close, isTruncated, measureTruncated, text, updatePosition]);

  const tooltip = open && typeof document !== 'undefined'
    ? createPortal(
      <div
        ref={tipRef}
        className={options.className ? `${styles.tooltip} ${options.className}` : styles.tooltip}
        data-title-tooltip=""
        aria-hidden="true"
        style={{ top: coords?.top ?? 0, left: coords?.left ?? 0, visibility: coords ? 'visible' : 'hidden', ...(maxWidth ? { maxWidth: `${maxWidth}px` } : {}) }}
        onMouseEnter={() => {
          tipHovered.current = true;
          clearCloseTimer();
        }}
        onMouseLeave={() => {
          tipHovered.current = false;
          maybeClose();
        }}
        onClick={event => event.stopPropagation()}
        onPointerDown={event => event.stopPropagation()}
        onMouseDown={event => event.stopPropagation()}
      >
        {options.content ?? text}
      </div>,
      document.body,
    )
    : null;

  return { anchorRef, onEnter, onLeave, onFocus, onBlur, onPointerDown, close, truncated: always || truncated, tooltip };
}
