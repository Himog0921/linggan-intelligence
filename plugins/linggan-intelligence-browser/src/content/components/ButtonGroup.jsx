import React, { useEffect, useRef, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { icon } from '../../shared/icons.js';
import { BRAND_ASSETS, getBrandAssetUrl } from '../../shared/brandAssets.js';
import { getCurrentTheme } from '../../themes/themeManager.js';
import { DEFAULT_TOKENS } from '../../shared/taskUi.js';
import { AC_COLORS } from '../../themes/ac-ui/tokens.js';

const INJECT_LOGO_SRC = getBrandAssetUrl(BRAND_ASSETS.injectLogo);
const INJECT_BANNER_SRC = getBrandAssetUrl(BRAND_ASSETS.banner);
const FLOATING_POSITION_PREFIX = 'lgbbb.content.float';
const FLOATING_COLLAPSED_PREFIX = 'lgbbb.content.collapsed';
const FLOATING_VIEWPORT_GAP = 12;

function getFloatingPositionStorageKey(floatingKey = '') {
  return floatingKey ? `${FLOATING_POSITION_PREFIX}.${floatingKey}` : '';
}

function getCollapsedStorageKey(floatingKey = '') {
  return floatingKey ? `${FLOATING_COLLAPSED_PREFIX}.${floatingKey}` : '';
}

async function readCollapsedState(floatingKey = '') {
  const key = getCollapsedStorageKey(floatingKey);
  if (!key) return false;
  try {
    const res = await chrome.storage?.local?.get(key);
    if (typeof res?.[key] === 'boolean') return res[key];
  } catch {}
  try {
    return window.localStorage.getItem(key) === '1';
  } catch {
    return false;
  }
}

async function writeCollapsedState(floatingKey = '', collapsed = false) {
  const key = getCollapsedStorageKey(floatingKey);
  if (!key) return;
  try {
    await chrome.storage?.local?.set({ [key]: Boolean(collapsed) });
    return;
  } catch {}
  try {
    window.localStorage.setItem(key, collapsed ? '1' : '0');
  } catch {}
}

async function readFloatingPosition(floatingKey = '') {
  const storageKey = getFloatingPositionStorageKey(floatingKey);
  if (!storageKey) return null;

  try {
    const result = await chrome.storage?.local?.get(storageKey);
    if (result?.[storageKey]) return result[storageKey];
  } catch {
    // ignore extension storage read failure
  }

  try {
    const raw = window.localStorage.getItem(storageKey);
    return raw ? JSON.parse(raw) : null;
  } catch {
    return null;
  }
}

async function writeFloatingPosition(floatingKey = '', value = null) {
  const storageKey = getFloatingPositionStorageKey(floatingKey);
  if (!storageKey || !value) return;

  try {
    await chrome.storage?.local?.set({ [storageKey]: value });
    return;
  } catch {
    // ignore extension storage write failure
  }

  try {
    window.localStorage.setItem(storageKey, JSON.stringify(value));
  } catch {
    // ignore UX-only storage failure
  }
}

function clampFloatingPosition(left = 0, top = 0, width = 0, height = 0) {
  const maxLeft = Math.max(FLOATING_VIEWPORT_GAP, window.innerWidth - width - FLOATING_VIEWPORT_GAP);
  const maxTop = Math.max(FLOATING_VIEWPORT_GAP, window.innerHeight - height - FLOATING_VIEWPORT_GAP);

  return {
    left: Math.min(Math.max(FLOATING_VIEWPORT_GAP, left), maxLeft),
    top: Math.min(Math.max(FLOATING_VIEWPORT_GAP, top), maxTop),
  };
}

function applyFloatingPosition(host, position = null) {
  if (!host || !position) return;

  const rect = host.getBoundingClientRect();
  const width = rect.width || host.offsetWidth || 0;
  const height = rect.height || host.offsetHeight || 0;
  const next = clampFloatingPosition(Number(position.left || rect.left), Number(position.top || rect.top), width, height);

  host.style.left = `${next.left}px`;
  host.style.top = `${next.top}px`;
  host.style.right = 'auto';
  host.style.bottom = 'auto';
}

function ButtonGroup({
  buttons = [],
  platform = 'xhs',
  compact = false,
  brandVariant = 'logo',
  floatingKey = '',
  awarenessKey = floatingKey,
  containerStyle = {},
  brandStyle = {},
  buttonStyle = {},
}) {
  const [logoFailed, setLogoFailed] = useState(false);
  const [isDragging, setIsDragging] = useState(false);
  const [pendingAction, setPendingAction] = useState('');
  const [collapsed, setCollapsed] = useState(false);
  const groupRef = useRef(null);
  const dragStateRef = useRef(null);
  const pendingTimerRef = useRef(null);
  const theme = getCurrentTheme();
  const isAc = theme === 'ac-ui';
  const isDy = platform === 'douyin';
  const btnPrefix = isDy ? 'lgboom-dy-btn' : 'lgboom-btn';
  const isBannerBrand = brandVariant === 'banner';
  const isFloating = Boolean(floatingKey);
  const logoHeight = isBannerBrand ? 28 : (compact ? 36 : 44);
  const bannerShellStyle = isBannerBrand
    ? {
        display: 'inline-flex',
        alignItems: 'center',
        justifyContent: 'center',
        padding: compact ? '4px 6px' : '5px 6px',
        border: `3px solid ${DEFAULT_TOKENS.line}`,
        borderRadius: compact ? '14px' : '16px',
        background: '#fff8d6',
        lineHeight: 0,
      }
    : null;

  const groupBase = {
    display: 'flex', alignItems: 'center', boxSizing: 'border-box',
    maxWidth: 'calc(100vw - 40px)', flexWrap: isBannerBrand ? 'nowrap' : 'wrap',
    gap: '8px', padding: compact ? '9px 12px' : '12px',
    background: isAc ? '#f2f2f2' : DEFAULT_TOKENS.surface,
    borderRadius: isAc ? '6px' : '14px',
    border: isAc ? '1px solid #ddd' : '3px solid ' + DEFAULT_TOKENS.line,
    boxShadow: isAc ? '0 2px 8px rgba(0,0,0,0.06)' : '3px 3px 0 #121212',
    fontFamily: "'Segoe UI','PingFang SC','Microsoft YaHei',sans-serif",
    fontSize: '13px', fontWeight: 700, lineHeight: 1.4, color: '#121212',
  };
  const brandBase = {
    display: 'flex', alignItems: 'center', justifyContent: 'center', flex: '0 0 auto',
    marginRight: isBannerBrand ? 0 : 4, minHeight: '28px',
  };

  useEffect(() => () => {
    if (pendingTimerRef.current) clearTimeout(pendingTimerRef.current);
  }, []);

  useEffect(() => {
    if (!isFloating) return undefined;

    let cancelled = false;
    const host = groupRef.current?.parentElement;
    if (!host) return undefined;

    void readFloatingPosition(floatingKey).then((position) => {
      if (cancelled || !position) return;
      applyFloatingPosition(host, position);
    });
    void readCollapsedState(floatingKey).then((value) => {
      if (!cancelled) setCollapsed(Boolean(value));
    });

    const handleResize = () => {
      const currentHost = groupRef.current?.parentElement;
      if (!currentHost) return;
      applyFloatingPosition(currentHost, {
        left: currentHost.getBoundingClientRect().left,
        top: currentHost.getBoundingClientRect().top,
      });
    };

    window.addEventListener('resize', handleResize);
    return () => {
      cancelled = true;
      window.removeEventListener('resize', handleResize);
    };
  }, [floatingKey, isFloating]);

  useEffect(() => {
    if (!isFloating) return undefined;

    const handlePointerMove = (event) => {
      const state = dragStateRef.current;
      if (!state?.host) return;

      const width = state.host.offsetWidth || state.host.getBoundingClientRect().width || 0;
      const height = state.host.offsetHeight || state.host.getBoundingClientRect().height || 0;
      const next = clampFloatingPosition(event.clientX - state.offsetX, event.clientY - state.offsetY, width, height);

      state.host.style.left = `${next.left}px`;
      state.host.style.top = `${next.top}px`;
      state.host.style.right = 'auto';
      state.host.style.bottom = 'auto';
    };

    const finishDrag = () => {
      const state = dragStateRef.current;
      if (!state?.host) return;

      dragStateRef.current = null;
      setIsDragging(false);
      void writeFloatingPosition(floatingKey, {
        left: Math.round(state.host.getBoundingClientRect().left),
        top: Math.round(state.host.getBoundingClientRect().top),
      });
    };

    window.addEventListener('pointermove', handlePointerMove);
    window.addEventListener('pointerup', finishDrag);
    window.addEventListener('pointercancel', finishDrag);
    return () => {
      window.removeEventListener('pointermove', handlePointerMove);
      window.removeEventListener('pointerup', finishDrag);
      window.removeEventListener('pointercancel', finishDrag);
    };
  }, [floatingKey, isFloating]);

  const acknowledgeAction = (action) => {
    if (!action) return;
    if (pendingTimerRef.current) clearTimeout(pendingTimerRef.current);
    setPendingAction(action);
    pendingTimerRef.current = setTimeout(() => {
      setPendingAction('');
      pendingTimerRef.current = null;
    }, 900);
  };

  const startFloatingDrag = (event) => {
    if (!isFloating || event.button !== 0) return;

    const host = groupRef.current?.parentElement;
    if (!host) return;

    const rect = host.getBoundingClientRect();
    host.style.left = `${rect.left}px`;
    host.style.top = `${rect.top}px`;
    host.style.right = 'auto';
    host.style.bottom = 'auto';

    dragStateRef.current = {
      host,
      offsetX: event.clientX - rect.left,
      offsetY: event.clientY - rect.top,
    };

    setIsDragging(true);
    event.currentTarget.setPointerCapture?.(event.pointerId);
    event.preventDefault();
  };

  const toggleCollapsed = (event) => {
    event.stopPropagation();
    const next = !collapsed;
    setCollapsed(next);
    void writeCollapsedState(floatingKey, next);
  };

  if (isFloating && collapsed) {
    return (
      <div
        ref={groupRef}
        className={isDy ? 'lgboom-dy-btn-group lgboom-collapsed' : 'lgboom-btn-group lgboom-collapsed'}
        style={{
          ...groupBase,
          padding: '6px 11px',
          gap: '7px',
          flexDirection: 'row',
          alignItems: 'center',
          width: 'auto',
          borderRadius: '999px',
          background: isAc ? '#f2f2f2' : '#ffd74d',
          cursor: isDragging ? 'grabbing' : 'grab',
        }}
        onPointerDown={startFloatingDrag}
      >
        <span data-lgboom-capsule-dot style={{ width: '9px', height: '9px', borderRadius: '999px', background: '#d4cec0', border: '1.5px solid #121212', flex: '0 0 auto' }} />
        <span style={{ fontSize: '12px', fontWeight: 900, whiteSpace: 'nowrap', userSelect: 'none' }}>灵感</span>
        <button
          type="button"
          onClick={toggleCollapsed}
          onPointerDown={(e) => e.stopPropagation()}
          title="展开采集工具条"
          aria-label="展开采集工具条"
          style={{
            appearance: 'none', border: 'none', background: 'transparent', color: '#121212',
            cursor: 'pointer', fontSize: '12px', fontWeight: 900, padding: '0 2px', lineHeight: 1,
          }}
        >
          ＋
        </button>
      </div>
    );
  }

  return (
    <div
      ref={groupRef}
      className={isDy ? 'lgboom-dy-btn-group' : 'lgboom-btn-group'}
      style={{ ...groupBase, ...containerStyle }}
    >
      <div
        onPointerDown={startFloatingDrag}
        style={{
          ...brandBase,
          position: 'relative',
          ...(isFloating
            ? {
                cursor: isDragging ? 'grabbing' : 'grab',
                touchAction: 'none',
                userSelect: 'none',
              }
            : null),
          ...brandStyle,
        }}
      >
        {isFloating && (
          <button
            type="button"
            onClick={toggleCollapsed}
            onPointerDown={(e) => e.stopPropagation()}
            title="收起为边缘胶囊"
            aria-label="收起为边缘胶囊"
            style={{
              position: 'absolute',
              top: '-6px',
              right: '-6px',
              width: '20px',
              height: '20px',
              borderRadius: '999px',
              border: isAc ? '1px solid #ccc' : '1.5px solid #121212',
              background: '#fff',
              color: '#121212',
              fontSize: '11px',
              fontWeight: 900,
              lineHeight: 1,
              cursor: 'pointer',
              display: 'inline-flex',
              alignItems: 'center',
              justifyContent: 'center',
              zIndex: 2,
            }}
          >
            –
          </button>
        )}
        {isAc ? '灵感爆爆爆' : (
          logoFailed ? (
            <span
              style={{
                display: 'inline-block',
                alignItems: 'center',
                justifyContent: 'center',
                color: '#121212',
                fontSize: compact ? '10px' : '11px',
                fontWeight: 900,
                lineHeight: 1,
                textAlign: 'center',
                fontFamily: "'Arial Black','Segoe UI',sans-serif",
                userSelect: 'none',
              }}
            >
              LG BOOM
            </span>
          ) : isBannerBrand ? (
            <span
              style={{
                ...bannerShellStyle,
              }}
            >
              <img
                src={INJECT_BANNER_SRC}
                alt="灵感爆爆爆"
                draggable="false"
                onError={() => setLogoFailed(true)}
                style={{
                  display: 'block',
                  width: 'auto',
                  height: `${logoHeight}px`,
                  userSelect: 'none',
                  pointerEvents: 'none',
                }}
              />
            </span>
          ) : (
            <span
              style={{
                display: 'block',
                borderRadius: compact ? '10px' : '12px',
                overflow: 'hidden',
                boxShadow: '2px 2px 0 #121212',
                lineHeight: 0,
              }}
            >
              <img
                src={INJECT_LOGO_SRC}
                alt="灵感爆爆爆"
                draggable="false"
                onError={() => setLogoFailed(true)}
                style={{
                  display: 'block',
                  width: 'auto',
                  height: `${logoHeight}px`,
                  borderRadius: compact ? '10px' : '12px',
                  userSelect: 'none',
                  pointerEvents: 'none',
                }}
              />
            </span>
          )
        )}
      </div>
      {buttons.map(({ text, action, style = 'secondary', data, icon: iconName, hidden }) => {
        if (hidden) return null;
        const btnClass = `${btnPrefix} ${btnPrefix}-${style}`;
        const isPending = pendingAction === action;

        const cm = AC_COLORS[style] || AC_COLORS.secondary;
        const bg = style === 'primary' ? '#3bb8d8' : style === 'danger' ? '#e03e3e' : '#fff';
        return (
          <button
            key={action}
            type="button"
            className={btnClass}
            data-action={action}
            data-params={data ? JSON.stringify(data) : undefined}
            style={{
              appearance: 'none', display: 'inline-flex', alignItems: 'center', justifyContent: 'center',
              boxSizing: 'border-box', margin: 0, padding: '0 12px', gap: '6px', height: '36px',
              whiteSpace: 'nowrap', fontSize: '13px', fontWeight: 700, lineHeight: 1,
              fontFamily: groupBase.fontFamily, letterSpacing: 'normal',
              border: isAc ? '1px solid ' + cm.border : '2px solid ' + DEFAULT_TOKENS.line,
              borderRadius: isAc ? '5px' : '9px',
              background: isAc ? 'linear-gradient(to right,' + cm.grad + ',white)' : bg,
              color: isAc ? '#343434' : '#121212',
              boxShadow: isAc ? '0 2px 4px rgba(0,0,0,0.06)' : '2px 2px 0 #121212',
              cursor: isPending ? 'progress' : 'pointer',
              opacity: isPending ? 0.75 : 1, transition: 'transform 120ms ease',
              ...buttonStyle,
            }}
            disabled={isPending}
            onClick={() => acknowledgeAction(action)}
            onMouseEnter={e => { e.currentTarget.style.transform = 'translateY(-1px)'; }}
            onMouseDown={e => { e.currentTarget.style.transform = 'translateY(1px)'; }}
            onMouseUp={e => { e.currentTarget.style.transform = ''; }}
            onMouseLeave={e => { e.currentTarget.style.transform = ''; }}
          >
            {iconName && (
              <span aria-hidden="true" style={{ display: 'flex', width: 16, height: 16 }}
                dangerouslySetInnerHTML={{ __html: icon(iconName, { size: 16 }) }} />
            )}
            <span>{text}</span>
          </button>
        );
      })}
      {awarenessKey && (
        <div
          data-lgboom-awareness-slot={awarenessKey}
          style={containerStyle?.flexDirection === 'column'
            ? {
                width: '100%',
                display: 'flex',
                flexDirection: 'column',
                gap: '5px',
              }
            : {
                display: 'inline-flex',
                alignItems: 'center',
                gap: '8px',
                flex: '0 0 auto',
              }}
        />
      )}
    </div>
  );
}

const buttonGroupRoots = new Map();

export function renderButtonGroup(container, props) {
  let root = buttonGroupRoots.get(container);
  if (!root) {
    root = createRoot(container);
    buttonGroupRoots.set(container, root);
  }
  root.render(<ButtonGroup {...props} />);
}

export function unmountButtonGroup(container) {
  const root = buttonGroupRoots.get(container);
  if (root) {
    root.unmount();
    buttonGroupRoots.delete(container);
  }
}
