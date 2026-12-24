import React, { useState, useEffect, useRef } from 'react';
import { mountDialog, unmountDialog, NEO_OVERLAY_STYLE } from './dialogShared.js';

const PANEL_STYLE = {
  width: 'min(440px, calc(100vw - 32px))',
  maxHeight: 'calc(100vh - 32px)', overflowY: 'auto', boxSizing: 'border-box', color: '#121212',
  textAlign: 'left', lineHeight: 1.4,
  background: '#fff8da',
  border: '3px solid #121212',
  boxShadow: '6px 6px 0 #121212',
  borderRadius: '22px',
  padding: '18px 20px 18px',
  fontFamily: "'SF Pro Text','Segoe UI','PingFang SC','Microsoft YaHei',sans-serif",
};

const HEADLINE_FONT = "'Avenir Next Demi Bold','Avenir Next','SF Pro Display','PingFang SC','Hiragino Sans GB','Microsoft YaHei',sans-serif";
const BODY_FONT = "'SF Pro Text','Segoe UI','PingFang SC','Microsoft YaHei',sans-serif";

function getDialogIconText(title = '') {
  if (/评论图片/.test(title)) return '图';
  if (/评论/.test(title)) return '评';
  if (/批量/.test(title)) return '批';
  return '采';
}

function sanitizeFieldValue(field, rawValue) {
  if (field.type === 'checkbox') return Boolean(rawValue);
  if (field.type === 'number') return String(rawValue ?? '').replace(/[^\d]/g, '');
  return String(rawValue ?? '');
}

function buildQuickOptionLabel(field, value) {
  if (field.name === 'maxCommentsPerVideo' && value === 0) return '全部';
  return String(value);
}

function ActionDialog({
  title = '操作',
  description = '',
  confirmText = '开始',
  cancelText = '取消',
  fields = [],
  onResolve,
}) {
  const [values, setValues] = useState(() => {
    const initial = {};
    fields.forEach((field) => {
      initial[field.name] = field.type === 'checkbox'
        ? Boolean(field.defaultValue)
        : sanitizeFieldValue(field, field.defaultValue ?? '');
    });
    return initial;
  });

  const firstRef = useRef(null);
  const focusTimer = useRef(null);
  const iconText = getDialogIconText(title);
  const invalid = fields.some(field => {
    if (field.type !== 'number') return false;
    const n = Number(values[field.name]);
    return !Number.isSafeInteger(n) || n < field.min || n > field.max;
  });

  useEffect(() => {
    focusTimer.current = setTimeout(() => firstRef.current?.focus(), 50);
    const handleKey = (e) => {
      if (e.key === 'Escape') onResolve(null);
    };
    document.addEventListener('keydown', handleKey);
    const candidateFields = fields.filter((field) => field.type === 'checkbox' && field.isCandidate);
  const selectedCandidateCount = candidateFields.filter((field) => Boolean(values[field.name])).length;

  const applyCandidateSelection = (mode) => {
    setValues((prev) => {
      const next = { ...prev };
      for (const field of candidateFields) {
        if (mode === 'all') next[field.name] = true;
        else if (mode === 'none') next[field.name] = false;
        else if (mode === 'invert') next[field.name] = !prev[field.name];
        else if (mode === 'uncollected') next[field.name] = !field.collected || field.seedOnly;
      }
      return next;
    });
  };

  return () => {
      clearTimeout(focusTimer.current);
      document.removeEventListener('keydown', handleKey);
    };
  }, [onResolve]);

  const candidateFields = fields.filter((field) => field.type === 'checkbox' && field.isCandidate);
  const selectedCandidateCount = candidateFields.filter((field) => Boolean(values[field.name])).length;

  const applyCandidateSelection = (mode) => {
    setValues((prev) => {
      const next = { ...prev };
      for (const field of candidateFields) {
        if (mode === 'all') next[field.name] = true;
        else if (mode === 'none') next[field.name] = false;
        else if (mode === 'invert') next[field.name] = !prev[field.name];
        else if (mode === 'uncollected') next[field.name] = !field.collected || field.seedOnly;
      }
      return next;
    });
  };

  return (
    <div
      style={NEO_OVERLAY_STYLE}
      onClick={(e) => { if (e.target === e.currentTarget) onResolve(null); }}
      aria-hidden="false"
    >
      <div style={PANEL_STYLE} role="dialog" aria-modal="true" aria-labelledby="lgboom-action-dialog-title">
        <div style={{ display: 'flex', alignItems: 'center', gap: '12px', marginBottom: '14px' }}>
          <div style={{
            width: '42px',
            height: '42px',
            border: '2px solid #121212',
            borderRadius: '14px',
            background: 'linear-gradient(180deg, #fffef8 0%, #ffe88a 100%)',
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'center',
            fontSize: '22px',
            fontWeight: 900,
            color: '#121212',
            boxShadow: '2px 2px 0 #121212',
            fontFamily: HEADLINE_FONT,
            flex: '0 0 auto',
          }}>
            {iconText}
          </div>

          <div style={{ minWidth: 0, flex: 1 }}>
            <h2
              id="lgboom-action-dialog-title"
              style={{
                fontSize: '24px',
                fontWeight: 900,
                color: '#121212',
                lineHeight: 1.16,
                margin: 0,
                letterSpacing: '0.12px',
                fontFamily: HEADLINE_FONT,
              }}
            >
              {title}
            </h2>

            {description && (
              <p style={{
                fontFamily: BODY_FONT,
                fontSize: '13px',
                fontWeight: 700,
                lineHeight: 1.62,
                margin: 0,
                color: '#55514a',
              }}>
                {description}
              </p>
            )}
          </div>
        </div>

        <div style={{ display: 'flex', flexDirection: 'column', gap: '12px' }}>
          {candidateFields.length >= 2 && (
            <div style={{ display: 'flex', flexWrap: 'wrap', alignItems: 'center', gap: '6px', padding: '8px 10px', border: '2px solid #121212', borderRadius: '10px', background: '#fffef5' }}>
              <span style={{ fontSize: '12px', fontWeight: 800, marginRight: 'auto', fontVariantNumeric: 'tabular-nums' }}>
                已选 {selectedCandidateCount}/{candidateFields.length} 篇
              </span>
              {[
                { id: 'all', label: '全选' },
                { id: 'invert', label: '反选' },
                { id: 'uncollected', label: '跳过已采' },
                { id: 'none', label: '清空' },
              ].map((btn) => (
                <button
                  key={btn.id}
                  type="button"
                  onClick={() => applyCandidateSelection(btn.id)}
                  style={{
                    height: '26px', padding: '0 8px', border: '1.5px solid #121212', borderRadius: '6px',
                    background: '#fff', color: '#121212', fontSize: '11px', fontWeight: 800, cursor: 'pointer',
                  }}
                >
                  {btn.label}
                </button>
              ))}
            </div>
          )}
          {fields.map((field, idx) => {
            const fieldValue = values[field.name];
            if (values.repairRoot && field.name === 'allReplies') return null;
            const fieldLabel = values.repairRoot && field.name === 'maxTotal' ? '本楼回复上限' : field.label;

            if (field.type === 'textarea') {
              return <label key={field.name} style={{ display: 'grid', gap: 6, fontSize: 13, fontWeight: 700 }}>
                {field.label}
                <textarea rows={3} value={fieldValue} placeholder="支持直接粘贴小红书/抖音分享文案，或每行一个完整作品链接"
                  style={{ border: '2px solid #121212', borderRadius: 9, color: '#121212', background: '#fff', padding: 8 }}
                  onChange={event => setValues({ ...values, [field.name]: event.target.value })} />
              </label>;
            }
            if (field.name === 'repairRoot') {
              return <div key={field.name} style={{ display: 'grid', gap: 6, fontSize: 14, fontWeight: 700 }}>
                <label htmlFor="lgboom-repair-root">{field.label}</label>
                <select id="lgboom-repair-root" value={fieldValue}
                  style={{ width: '100%', minWidth: 0, background: '#fff', color: '#121212', padding: 8, border: '2px solid #121212', borderRadius: 9 }}
                  onChange={e => setValues({ ...values, [field.name]: e.target.value })}>
                  {field.options.map(option => <option key={option.value} value={option.value}>{option.label}</option>)}
                </select>
                {fieldValue && <small style={{ overflowWrap: 'anywhere', lineHeight: 1.5 }}>
                  主评 {fieldValue}<br />请先滚动到该楼。只展开本楼，上限只计算新回复。
                </small>}
              </div>;
            }
            if (field.type === 'select') {
              const candidateFields = fields.filter((field) => field.type === 'checkbox' && field.isCandidate);
  const selectedCandidateCount = candidateFields.filter((field) => Boolean(values[field.name])).length;

  const applyCandidateSelection = (mode) => {
    setValues((prev) => {
      const next = { ...prev };
      for (const field of candidateFields) {
        if (mode === 'all') next[field.name] = true;
        else if (mode === 'none') next[field.name] = false;
        else if (mode === 'invert') next[field.name] = !prev[field.name];
        else if (mode === 'uncollected') next[field.name] = !field.collected || field.seedOnly;
      }
      return next;
    });
  };

  return (
                <label key={field.name} style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', fontSize: '14px', fontWeight: 700 }}>
                  {field.label}
                  <select value={fieldValue} style={{ width: '60%', background: '#fff', color: '#121212', padding: '8px', border: '2px solid #121212', borderRadius: '9px' }}
                    onChange={e => setValues({ ...values, [field.name]: e.target.value })}>
                    {field.options.map(option => <option key={option.value} value={option.value}>{option.label}</option>)}
                  </select>
                </label>
              );
            }
            if (field.type === 'checkbox') {
              const checked = Boolean(fieldValue);
              const candidateFields = fields.filter((field) => field.type === 'checkbox' && field.isCandidate);
  const selectedCandidateCount = candidateFields.filter((field) => Boolean(values[field.name])).length;

  const applyCandidateSelection = (mode) => {
    setValues((prev) => {
      const next = { ...prev };
      for (const field of candidateFields) {
        if (mode === 'all') next[field.name] = true;
        else if (mode === 'none') next[field.name] = false;
        else if (mode === 'invert') next[field.name] = !prev[field.name];
        else if (mode === 'uncollected') next[field.name] = !field.collected || field.seedOnly;
      }
      return next;
    });
  };

  return (
                <label
                  key={field.name}
                  style={{
                    display: 'flex',
                    alignItems: 'center',
                    gap: '12px',
                    padding: '10px 14px',
                    border: '2px solid #121212',
                    borderRadius: '12px',
                    background: checked ? '#f2fcff' : '#fff',
                    boxShadow: checked ? '3px 3px 0 #121212' : '2px 2px 0 #121212',
                    fontFamily: BODY_FONT,
                    cursor: 'pointer',
                    transition: 'background 120ms ease, box-shadow 120ms ease, transform 120ms ease',
                  }}
                >
                  <input
                    ref={idx === 0 ? firstRef : null}
                    type="checkbox"
                    checked={checked}
                    onChange={(e) => setValues((prev) => ({ ...prev, [field.name]: e.target.checked }))}
                    style={{
                      position: 'absolute',
                      opacity: 0,
                      pointerEvents: 'none',
                      width: 1,
                      height: 1,
                    }}
                  />
                  <span style={{
                    display: 'inline-flex',
                    width: '24px',
                    height: '24px',
                    border: '2px solid #121212',
                    borderRadius: '7px',
                    alignItems: 'center',
                    justifyContent: 'center',
                    background: checked ? '#3bb8d8' : '#fff',
                    color: '#121212',
                    fontSize: '14px',
                    fontWeight: 900,
                    lineHeight: 1,
                    flex: '0 0 auto',
                    marginTop: '1px',
                  }}>
                    {checked ? '✓' : ''}
                  </span>
                  {field.thumbnail && (
                    <img
                      src={field.thumbnail}
                      alt=""
                      style={{
                        width: '38px',
                        height: '48px',
                        objectFit: 'cover',
                        borderRadius: '6px',
                        border: '1.5px solid #121212',
                        flex: '0 0 auto',
                      }}
                    />
                  )}
                  <div style={{ display: 'flex', flexDirection: 'column', gap: '5px', minWidth: 0, flex: 1 }}>
                    <span style={{
                      display: 'block',
                      fontSize: '14px',
                      fontWeight: 900,
                      color: '#121212',
                      lineHeight: 1.35,
                      fontFamily: HEADLINE_FONT,
                    }}>
                      {field.label || field.name}
                    </span>
                    {field.helpText && (
                      <small style={{
                        display: 'block',
                        color: '#585858',
                        lineHeight: 1.6,
                        fontSize: '12px',
                        fontFamily: BODY_FONT,
                        fontWeight: 700,
                      }}>
                        {field.helpText}
                      </small>
                    )}
                  </div>
                </label>
              );
            }

            const currentString = String(fieldValue ?? '');

            const candidateFields = fields.filter((field) => field.type === 'checkbox' && field.isCandidate);
  const selectedCandidateCount = candidateFields.filter((field) => Boolean(values[field.name])).length;

  const applyCandidateSelection = (mode) => {
    setValues((prev) => {
      const next = { ...prev };
      for (const field of candidateFields) {
        if (mode === 'all') next[field.name] = true;
        else if (mode === 'none') next[field.name] = false;
        else if (mode === 'invert') next[field.name] = !prev[field.name];
        else if (mode === 'uncollected') next[field.name] = !field.collected || field.seedOnly;
      }
      return next;
    });
  };

  return (
              <div
                key={field.name}
                style={{
                  display: 'flex',
                  flexDirection: 'column',
                  gap: '8px',
                  padding: '10px 14px',
                  border: '2px solid #121212',
                  borderRadius: '12px',
                  background: '#fff',
                  boxShadow: '2px 2px 0 #121212',
                }}
              >
                <div style={{ display: 'flex', alignItems: 'center', gap: '10px' }}>
                  <span style={{
                    fontSize: '14px',
                    fontWeight: 900,
                    color: '#121212',
                    fontFamily: HEADLINE_FONT,
                    lineHeight: 1.3,
                  }}>
                    {fieldLabel || field.name}
                  </span>
                </div>

                <input
                  ref={idx === 0 ? firstRef : null}
                  type={field.type === 'number' ? 'text' : (field.type || 'text')}
                  inputMode={field.type === 'number' ? 'numeric' : undefined}
                  pattern={field.type === 'number' ? '[0-9]*' : undefined}
                  value={currentString}
                  onChange={(e) => {
                    const nextValue = sanitizeFieldValue(field, e.target.value);
                    setValues((prev) => ({ ...prev, [field.name]: nextValue }));
                  }}
                  aria-label={fieldLabel}
                  placeholder={field.placeholder || ''}
                  min={field.min}
                  max={field.max}
                  style={{
                    height: '42px', width: '100%', boxSizing: 'border-box',
                    border: '2px solid #121212',
                    borderRadius: '9px',
                    padding: '0 16px',
                    fontSize: '17px',
                    fontFamily: HEADLINE_FONT,
                    fontVariantNumeric: 'tabular-nums',
                    letterSpacing: '0.12px',
                    background: '#fffef8',
                    color: '#121212',
                    boxShadow: 'inset 0 0 0 1px rgba(255, 255, 255, 0.65)',
                    outline: 'none',
                  }}
                  onFocus={(e) => { e.target.style.boxShadow = '0 0 0 3px rgba(59, 184, 216, 0.22), inset 0 0 0 1px rgba(255, 255, 255, 0.65)'; }}
                  onBlur={(e) => { e.target.style.boxShadow = 'inset 0 0 0 1px rgba(255, 255, 255, 0.65)'; }}
                />

                {Array.isArray(field.quickOptions) && field.quickOptions.length > 0 && (
                  <div style={{ display: 'flex', flexWrap: 'wrap', gap: '8px' }}>
                    {field.quickOptions.map((value) => {
                      const optionValue = value === 0 ? '0' : String(value);
                      const isActive = currentString === optionValue;
                      const candidateFields = fields.filter((field) => field.type === 'checkbox' && field.isCandidate);
  const selectedCandidateCount = candidateFields.filter((field) => Boolean(values[field.name])).length;

  const applyCandidateSelection = (mode) => {
    setValues((prev) => {
      const next = { ...prev };
      for (const field of candidateFields) {
        if (mode === 'all') next[field.name] = true;
        else if (mode === 'none') next[field.name] = false;
        else if (mode === 'invert') next[field.name] = !prev[field.name];
        else if (mode === 'uncollected') next[field.name] = !field.collected || field.seedOnly;
      }
      return next;
    });
  };

  return (
                        <button
                          key={value}
                          type="button"
                          onClick={() => setValues((prev) => ({ ...prev, [field.name]: optionValue }))}
                          style={{
                            minWidth: '54px',
                            height: '36px',
                            padding: '0 13px',
                            border: '2px solid #121212',
                            borderRadius: '999px',
                            background: isActive ? '#121212' : '#fffdf0',
                            color: isActive ? '#fff8da' : '#121212',
                            boxShadow: isActive ? '2px 2px 0 #121212' : '1px 1px 0 #121212',
                            fontSize: '12px',
                            fontWeight: 900,
                            fontFamily: BODY_FONT,
                            cursor: 'pointer',
                            transition: 'background 120ms ease, color 120ms ease, box-shadow 120ms ease',
                          }}
                        >
                          {buildQuickOptionLabel(field, value)}
                        </button>
                      );
                    })}
                  </div>
                )}

                {field.helpText && (
                  <small style={{
                    color: '#5b5b5b',
                    lineHeight: 1.55,
                    fontSize: '12px',
                    fontFamily: BODY_FONT,
                    fontWeight: 700,
                  }}>
                    {field.helpText}
                  </small>
                )}
              </div>
            );
          })}
        </div>

        <div style={{ display: 'flex', justifyContent: 'flex-end', gap: '10px', marginTop: '14px' }}>
          <button
            type="button"
            onClick={() => onResolve(null)}
            style={{
              flex: 1,
              height: '42px',
              background: '#fff',
              color: '#121212',
              border: '2px solid #121212',
              borderRadius: '12px',
              padding: '0 20px',
              fontSize: '15px',
              fontWeight: 900,
              fontFamily: HEADLINE_FONT,
              cursor: 'pointer',
              boxShadow: '2px 2px 0 #121212',
            }}
          >
            {cancelText}
          </button>
          <button
            type="button"
            disabled={invalid}
            onClick={() => onResolve(values)}
            style={{
              flex: 1,
              height: '42px',
              background: invalid ? '#ddd' : '#3bb8d8',
              color: '#121212',
              border: '2px solid #121212',
              borderRadius: '12px',
              padding: '0 22px',
              fontSize: '15px',
              fontWeight: 900,
              fontFamily: HEADLINE_FONT,
              cursor: 'pointer',
              boxShadow: '2px 2px 0 #121212',
            }}
          >
            {confirmText}
          </button>
        </div>
      </div>
    </div>
  );
}

export function showActionDialog(options = {}) {
  return new Promise((resolve) => {
    const handleResolve = (result) => {
      unmountDialog(container);
      resolve(result);
    };

    const { container } = mountDialog('lgboom-dy-dialog-overlay', <ActionDialog {...options} onResolve={handleResolve} />);
  });
}
