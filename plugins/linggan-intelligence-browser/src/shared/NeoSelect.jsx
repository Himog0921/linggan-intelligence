import React, { useEffect, useId, useRef, useState } from 'react';

const FONT_STACK = "'SF Pro Text','Segoe UI','PingFang SC','Microsoft YaHei',sans-serif";

/**
 * 统一的新粗野主义自定义下拉组件（零原生毛玻璃菜单）。
 * 使用内联基础样式以隔绝宿主网页（小红书/抖音）样式污染，同时支持外部 className 与 style 覆盖。
 */
export default function NeoSelect({
  id,
  value = '',
  options = [],
  placeholder = '请选择',
  ariaLabel,
  disabled = false,
  compact = false,
  className = '',
  style = {},
  menuAlign = 'left',
  onChange,
}) {
  const [open, setOpen] = useState(false);
  const [hoverIdx, setHoverIdx] = useState(-1);
  const [openUp, setOpenUp] = useState(false);
  const wrapRef = useRef(null);
  const generatedId = useId();
  const triggerId = id || generatedId;

  const normalizedOptions = (options || []).map((opt) => (
    typeof opt === 'object' && opt !== null
      ? { value: String(opt.value ?? ''), label: String(opt.label ?? opt.value ?? ''), disabled: Boolean(opt.disabled) }
      : { value: String(opt), label: String(opt), disabled: false }
  ));

  const selectedOption = normalizedOptions.find((opt) => opt.value === String(value ?? ''));
  const displayLabel = selectedOption ? selectedOption.label : placeholder;

  useEffect(() => {
    if (!open) return undefined;
    const handlePointerDown = (event) => {
      if (wrapRef.current && !wrapRef.current.contains(event.target)) {
        setOpen(false);
      }
    };
    const handleKeyDown = (event) => {
      if (event.key === 'Escape') {
        event.stopPropagation();
        setOpen(false);
        return;
      }
      if (!normalizedOptions.length) return;
      if (event.key === 'ArrowDown') {
        event.preventDefault();
        setHoverIdx((prev) => {
          let next = prev < 0 ? 0 : (prev + 1) % normalizedOptions.length;
          for (let i = 0; i < normalizedOptions.length && normalizedOptions[next]?.disabled; i += 1) {
            next = (next + 1) % normalizedOptions.length;
          }
          return next;
        });
      } else if (event.key === 'ArrowUp') {
        event.preventDefault();
        setHoverIdx((prev) => {
          let next = prev <= 0 ? normalizedOptions.length - 1 : prev - 1;
          for (let i = 0; i < normalizedOptions.length && normalizedOptions[next]?.disabled; i += 1) {
            next = next <= 0 ? normalizedOptions.length - 1 : next - 1;
          }
          return next;
        });
      } else if (event.key === 'Enter' && hoverIdx >= 0) {
        event.preventDefault();
        const opt = normalizedOptions[hoverIdx];
        if (opt && !opt.disabled) {
          onChange?.(opt.value);
          setOpen(false);
        }
      }
    };
    document.addEventListener('pointerdown', handlePointerDown, true);
    document.addEventListener('keydown', handleKeyDown, true);
    return () => {
      document.removeEventListener('pointerdown', handlePointerDown, true);
      document.removeEventListener('keydown', handleKeyDown, true);
    };
  }, [open, hoverIdx, normalizedOptions, onChange]);

  const toggleOpen = () => {
    if (disabled) return;
    if (!open && wrapRef.current) {
      const rect = wrapRef.current.getBoundingClientRect();
      const spaceBelow = window.innerHeight - rect.bottom;
      setOpenUp(spaceBelow < 220 && rect.top > spaceBelow);
      const currentIdx = normalizedOptions.findIndex((opt) => opt.value === String(value ?? ''));
      setHoverIdx(currentIdx >= 0 ? currentIdx : 0);
    }
    setOpen((prev) => !prev);
  };

  const triggerHeight = compact ? '32px' : '36px';

  return (
    <div
      ref={wrapRef}
      className={`lg-neo-select${className ? ' ' + className : ''}`}
      style={{
        position: 'relative',
        display: 'inline-block',
        minWidth: compact ? '96px' : '116px',
        fontFamily: FONT_STACK,
        ...style,
      }}
    >
      <button
        id={triggerId}
        type="button"
        role="combobox"
        aria-expanded={open}
        aria-haspopup="listbox"
        aria-label={ariaLabel}
        disabled={disabled}
        onClick={toggleOpen}
        style={{
          appearance: 'none',
          width: '100%',
          height: triggerHeight,
          display: 'inline-flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          gap: '8px',
          padding: compact ? '0 10px' : '0 12px',
          border: '2px solid #121212',
          borderRadius: '9px',
          background: open ? '#fff3bf' : '#fffdf7',
          color: selectedOption ? '#121212' : '#5a5a5a',
          boxShadow: open ? '1px 1px 0 #121212' : '2px 2px 0 #121212',
          fontSize: compact ? '12px' : '13px',
          fontWeight: 800,
          lineHeight: 1.2,
          fontFamily: FONT_STACK,
          cursor: disabled ? 'not-allowed' : 'pointer',
          opacity: disabled ? 0.55 : 1,
          textAlign: 'left',
          boxSizing: 'border-box',
          transition: 'background 120ms ease, box-shadow 120ms ease',
        }}
      >
        <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap', flex: 1 }}>
          {displayLabel}
        </span>
        <svg
          width="11"
          height="11"
          viewBox="0 0 12 12"
          aria-hidden="true"
          style={{
            flex: '0 0 auto',
            transform: open ? 'rotate(180deg)' : 'rotate(0deg)',
            transition: 'transform 140ms ease',
          }}
        >
          <path d="M2 4l4 4 4-4" fill="none" stroke="#121212" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round" />
        </svg>
      </button>

      {open && (
        <div
          role="listbox"
          aria-label={ariaLabel}
          style={{
            position: 'absolute',
            ...(openUp ? { bottom: 'calc(100% + 5px)' } : { top: 'calc(100% + 5px)' }),
            ...(menuAlign === 'right' ? { right: 0 } : { left: 0 }),
            minWidth: '100%',
            maxWidth: 'min(320px, 85vw)',
            maxHeight: '240px',
            overflowY: 'auto',
            zIndex: 2147483647,
            background: '#fffdf7',
            border: '2px solid #121212',
            borderRadius: '10px',
            boxShadow: '4px 4px 0 #121212',
            padding: '4px',
            boxSizing: 'border-box',
          }}
        >
          {normalizedOptions.map((opt, idx) => {
            const isSelected = opt.value === String(value ?? '');
            const isHovered = idx === hoverIdx;
            return (
              <button
                key={`${opt.value}-${idx}`}
                type="button"
                role="option"
                aria-selected={isSelected}
                disabled={opt.disabled}
                onMouseEnter={() => setHoverIdx(idx)}
                onClick={() => {
                  if (opt.disabled) return;
                  onChange?.(opt.value);
                  setOpen(false);
                }}
                style={{
                  appearance: 'none',
                  width: '100%',
                  display: 'flex',
                  alignItems: 'center',
                  justifyContent: 'space-between',
                  gap: '8px',
                  padding: compact ? '6px 9px' : '8px 10px',
                  border: 'none',
                  borderRadius: '7px',
                  background: isSelected ? '#ffd74d' : (isHovered ? '#fff3bf' : 'transparent'),
                  color: opt.disabled ? '#999' : '#121212',
                  fontSize: compact ? '12px' : '13px',
                  fontWeight: isSelected ? 900 : 700,
                  lineHeight: 1.3,
                  fontFamily: FONT_STACK,
                  textAlign: 'left',
                  cursor: opt.disabled ? 'not-allowed' : 'pointer',
                  boxSizing: 'border-box',
                }}
              >
                <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap', flex: 1 }}>
                  {opt.label}
                </span>
                {isSelected && <span aria-hidden="true" style={{ fontWeight: 900, fontSize: '12px' }}>✓</span>}
              </button>
            );
          })}
        </div>
      )}
    </div>
  );
}
