import React, { useEffect, useId, useLayoutEffect, useRef, useState } from 'react';

const SELECT_BORDER = 'var(--lgi-action-border-width) solid var(--lgi-ink)';

function focusOption(container, step, fromTrigger) {
  const options = [...container.querySelectorAll('button[role="option"]:enabled')];
  if (!options.length) return;
  const focused = container.getRootNode().activeElement;
  const index = options.indexOf(focused);
  if (fromTrigger || index === -1) {
    const selected = options.find(option => option.getAttribute('aria-selected') === 'true');
    (selected || (step > 0 ? options[0] : options.at(-1))).focus();
    return;
  }
  options[(index + step + options.length) % options.length].focus();
}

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
  const [openUp, setOpenUp] = useState(false);
  const [hovered, setHovered] = useState(null);
  const wrapRef = useRef(null);
  const triggerRef = useRef(null);
  const focusOnOpen = useRef(0);
  const generatedId = useId();
  const triggerId = id || generatedId;
  const listId = `${generatedId}-options`;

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
      if (!event.composedPath().includes(wrapRef.current)) setOpen(false);
    };
    document.addEventListener('pointerdown', handlePointerDown, true);
    return () => document.removeEventListener('pointerdown', handlePointerDown, true);
  }, [open]);

  useLayoutEffect(() => {
    if (!open || !focusOnOpen.current) return;
    focusOption(wrapRef.current, focusOnOpen.current, true);
    focusOnOpen.current = 0;
  }, [open]);

  const openMenu = () => {
    const rect = wrapRef.current.getBoundingClientRect();
    const spaceBelow = window.innerHeight - rect.bottom;
    setOpenUp(spaceBelow < 220 && rect.top > spaceBelow);
    setHovered(null);
    setOpen(true);
  };

  const closeAndFocusTrigger = () => {
    setOpen(false);
    triggerRef.current.focus();
  };

  const handleKeyDown = (event) => {
    if (open && event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      closeAndFocusTrigger();
    } else if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      event.stopPropagation();
      const step = event.key === 'ArrowDown' ? 1 : -1;
      if (open) focusOption(wrapRef.current, step, event.target === triggerRef.current);
      else {
        focusOnOpen.current = step;
        openMenu();
      }
    }
  };

  const triggerHeight = compact ? '32px' : '36px';

  return (
    <div
      ref={wrapRef}
      data-theme="linggan-intelligence"
      onKeyDown={handleKeyDown}
      onBlur={event => {
        if (!event.currentTarget.contains(event.relatedTarget)) setOpen(false);
      }}
      className={`lg-neo-select${className ? ' ' + className : ''}`}
      style={{
        position: 'relative',
        display: 'inline-block',
        minWidth: compact ? '96px' : '116px',
        fontFamily: 'var(--lgi-font-ui)',
        ...style,
      }}
    >
      <button
        ref={triggerRef}
        id={triggerId}
        type="button"
        role="combobox"
        aria-expanded={open}
        aria-haspopup="listbox"
        aria-controls={open ? listId : undefined}
        aria-label={ariaLabel}
        disabled={disabled}
        onClick={() => open ? setOpen(false) : openMenu()}
        style={{
          appearance: 'none',
          width: '100%',
          height: triggerHeight,
          display: 'inline-flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          gap: '8px',
          padding: compact ? '0 10px' : '0 12px',
          border: SELECT_BORDER,
          borderRadius: 'var(--lgi-radius-md)',
          background: open ? 'var(--lgi-focus-warm)' : 'var(--lgi-canvas)',
          color: selectedOption ? 'var(--lgi-ink)' : 'var(--lgi-muted)',
          boxShadow: open ? 'var(--lgi-shadow-contact)' : 'var(--lgi-shadow-brutal)',
          fontSize: compact ? 'var(--lgi-type-label-size)' : 'var(--lgi-type-body-size)',
          fontWeight: 'var(--lgi-weight-semibold)',
          lineHeight: 'var(--lgi-type-label-leading)',
          fontFamily: 'var(--lgi-font-ui)',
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
          <path d="M2 4l4 4 4-4" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round" />
        </svg>
      </button>

      {open && (
        <div
          id={listId}
          role="listbox"
          onMouseLeave={() => setHovered(null)}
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
            background: 'var(--lgi-canvas)',
            border: SELECT_BORDER,
            borderRadius: 'var(--lgi-radius-md)',
            boxShadow: 'var(--lgi-shadow-brutal-lg)',
            padding: '4px',
            boxSizing: 'border-box',
          }}
        >
          {normalizedOptions.map((opt, idx) => {
            const isSelected = opt.value === String(value ?? '');
            return (
              <button
                key={`${opt.value}-${idx}`}
                type="button"
                role="option"
                aria-selected={isSelected}
                disabled={opt.disabled}
                onMouseEnter={() => setHovered(opt.value)}
                onClick={() => {
                  if (opt.disabled) return;
                  onChange?.(opt.value);
                  closeAndFocusTrigger();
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
                  borderRadius: 'var(--lgi-radius-sm)',
                  background: isSelected ? 'var(--lgi-signal-soft)' : (hovered === opt.value ? 'var(--lgi-canvas-low)' : 'transparent'),
                  color: opt.disabled ? 'var(--lgi-muted)' : 'var(--lgi-ink)',
                  fontSize: compact ? 'var(--lgi-type-label-size)' : 'var(--lgi-type-body-size)',
                  fontWeight: isSelected ? 'var(--lgi-weight-semibold)' : 'var(--lgi-weight-medium)',
                  lineHeight: 'var(--lgi-type-label-leading)',
                  fontFamily: 'var(--lgi-font-ui)',
                  textAlign: 'left',
                  cursor: opt.disabled ? 'not-allowed' : 'pointer',
                  boxSizing: 'border-box',
                }}
              >
                <span style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap', flex: 1 }}>
                  {opt.label}
                </span>
                {isSelected && <span aria-hidden="true" style={{ fontWeight: 'var(--lgi-weight-semibold)', fontSize: 'var(--lgi-type-label-size)' }}>✓</span>}
              </button>
            );
          })}
        </div>
      )}
    </div>
  );
}
