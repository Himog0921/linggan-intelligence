import React, { useState, useEffect, useRef } from 'react';
import { mountDialog, unmountDialog, NEO_OVERLAY_STYLE } from './dialogShared.js';
import NeoSelect from '../../shared/NeoSelect.jsx';

const PANEL_STYLE = {
  width: 'min(436px, calc(100vw - 32px))',
  maxHeight: 'calc(100vh - 32px)',
  overflowY: 'auto',
  boxSizing: 'border-box',
  color: '#121212',
  textAlign: 'left',
  lineHeight: 1.4,
  background: '#fff8da',
  border: '3px solid #121212',
  boxShadow: '6px 6px 0 #121212',
  borderRadius: '20px',
  padding: '18px 20px',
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
  const invalid = fields.some((field) => {
    if (field.type !== 'number') return false;
    const n = Number(values[field.name]);
    return !Number.isSafeInteger(n) || n < field.min || n > field.max;
  });

  useEffect(() => {
    focusTimer.current = setTimeout(() => {
      const input = firstRef.current;
      if (input && !input.closest('[role="dialog"]')?.contains(document.activeElement)) input.focus();
    }, 50);
    const handleKey = (e) => {
      if (e.key === 'Escape') onResolve(null);
    };
    document.addEventListener('keydown', handleKey);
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
            borderRadius: '13px',
            background: 'linear-gradient(180deg, #fffef8 0%, #ffe88a 100%)',
            display: 'flex',
            alignItems: 'center',
            justifyContent: 'center',
            fontSize: '20px',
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
                lineHeight: 1.15,
                margin: 0,
                letterSpacing: '0.1px',
                fontFamily: HEADLINE_FONT,
              }}
            >
              {title}
            </h2>

            {description && (
              <p style={{
                fontFamily: BODY_FONT,
                fontSize: '12px',
                fontWeight: 700,
                lineHeight: 1.5,
                margin: '3px 0 0',
                color: '#5a554c',
              }}>
                {description}
              </p>
            )}
          </div>
        </div>

        <div style={{ display: 'flex', flexDirection: 'column', gap: '11px' }}>
          {candidateFields.length >= 2 && (
            <div style={{
              display: 'flex',
              flexWrap: 'wrap',
              alignItems: 'center',
              gap: '6px',
              padding: '7px 10px',
              borderRadius: '10px',
              background: '#fff3bf',
              border: '1px solid rgba(18, 18, 18, 0.2)',
            }}>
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
                    height: '26px',
                    padding: '0 8px',
                    border: '1.5px solid #121212',
                    borderRadius: '7px',
                    background: '#fffdf7',
                    color: '#121212',
                    fontSize: '11px',
                    fontWeight: 800,
                    cursor: 'pointer',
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
            const prevField = idx > 0 ? fields[idx - 1] : null;
            const showSelectDivider = field.type === 'select' && field.name !== 'repairRoot'
              && prevField && prevField.type !== 'select';

            if (field.type === 'textarea') {
              return (
                <label key={field.name} style={{ display: 'grid', gap: 6, fontSize: 13, fontWeight: 800 }}>
                  {field.label}
                  <textarea
                    rows={3}
                    value={fieldValue}
                    placeholder="支持粘贴小红书/抖音分享文案，或每行一个完整作品链接"
                    style={{
                      border: '2px solid #121212',
                      borderRadius: 10,
                      color: '#121212',
                      background: '#fffdf7',
                      padding: '8px 10px',
                      fontSize: '13px',
                      fontFamily: BODY_FONT,
                      resize: 'vertical',
                    }}
                    onChange={(event) => setValues({ ...values, [field.name]: event.target.value })}
                  />
                </label>
              );
            }

            if (field.name === 'repairRoot') {
              return (
                <div key={field.name} style={{ display: 'grid', gap: 6, fontSize: 13, fontWeight: 800 }}>
                  <label htmlFor="lgboom-repair-root">{field.label}</label>
                  <NeoSelect
                    id="lgboom-repair-root"
                    ariaLabel={field.label}
                    value={fieldValue}
                    options={field.options || []}
                    style={{ width: '100%' }}
                    onChange={(nextVal) => setValues((prev) => ({ ...prev, [field.name]: nextVal }))}
                  />
                  {fieldValue && (
                    <small style={{ overflowWrap: 'anywhere', lineHeight: 1.45, color: '#5a554c', fontWeight: 700 }}>
                      主评 {fieldValue} · 请先滚动到该楼，上限仅计算新回复。
                    </small>
                  )}
                </div>
              );
            }

            if (field.type === 'select') {
              return (
                <div
                  key={field.name}
                  style={{
                    display: 'flex',
                    alignItems: 'center',
                    gap: '12px',
                    paddingTop: showSelectDivider ? '10px' : 0,
                    borderTop: showSelectDivider ? '1px solid rgba(18, 18, 18, 0.14)' : 'none',
                  }}
                >
                  <span style={{
                    width: '76px',
                    flex: '0 0 76px',
                    fontSize: '13px',
                    fontWeight: 800,
                    color: '#121212',
                    fontFamily: HEADLINE_FONT,
                  }}>
                    {field.label}
                  </span>
                  <NeoSelect
                    ariaLabel={field.label}
                    value={fieldValue}
                    options={field.options || []}
                    style={{ flex: 1, minWidth: 0 }}
                    onChange={(nextVal) => setValues((prev) => ({ ...prev, [field.name]: nextVal }))}
                  />
                </div>
              );
            }

            if (field.type === 'checkbox') {
              const checked = Boolean(fieldValue);
              const isCandidate = Boolean(field.isCandidate);
              return (
                <label
                  key={field.name}
                  style={{
                    display: 'flex',
                    alignItems: 'center',
                    gap: '10px',
                    padding: isCandidate ? '8px 10px' : '5px 4px',
                    borderRadius: isCandidate ? '10px' : '8px',
                    border: isCandidate ? '1.5px solid rgba(18, 18, 18, 0.28)' : 'none',
                    background: isCandidate
                      ? (checked ? '#e8f9fd' : '#fffdf7')
                      : 'transparent',
                    fontFamily: BODY_FONT,
                    cursor: 'pointer',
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
                    width: '22px',
                    height: '22px',
                    border: '2px solid #121212',
                    borderRadius: '6px',
                    alignItems: 'center',
                    justifyContent: 'center',
                    background: checked ? '#3bb8d8' : '#fffdf7',
                    color: '#121212',
                    fontSize: '13px',
                    fontWeight: 900,
                    lineHeight: 1,
                    flex: '0 0 auto',
                  }}>
                    {checked ? '✓' : ''}
                  </span>
                  {field.thumbnail && (
                    <img
                      src={field.thumbnail}
                      alt=""
                      style={{
                        width: '36px',
                        height: '46px',
                        objectFit: 'cover',
                        borderRadius: '6px',
                        border: '1.5px solid #121212',
                        flex: '0 0 auto',
                      }}
                    />
                  )}
                  <div style={{ display: 'flex', flexDirection: 'column', gap: '2px', minWidth: 0, flex: 1 }}>
                    <span style={{
                      display: 'block',
                      fontSize: '13px',
                      fontWeight: 800,
                      color: '#121212',
                      lineHeight: 1.3,
                      fontFamily: HEADLINE_FONT,
                    }}>
                      {field.label || field.name}
                    </span>
                    {field.helpText && (
                      <small style={{
                        display: 'block',
                        color: '#5a554c',
                        lineHeight: 1.45,
                        fontSize: '11px',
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
            const hasQuickOptions = Array.isArray(field.quickOptions) && field.quickOptions.length > 0;

            return (
              <div
                key={field.name}
                style={{
                  display: 'flex',
                  flexDirection: 'column',
                  gap: '6px',
                }}
              >
                <span style={{
                  fontSize: '13px',
                  fontWeight: 900,
                  color: '#121212',
                  fontFamily: HEADLINE_FONT,
                  lineHeight: 1.25,
                }}>
                  {fieldLabel || field.name}
                </span>

                <div style={{
                  display: 'flex',
                  alignItems: 'center',
                  gap: '6px',
                  flexWrap: 'nowrap',
                }}>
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
                    placeholder={hasQuickOptions && field.name === 'maxCommentsPerVideo' ? '不限' : (field.placeholder || '')}
                    min={field.min}
                    max={field.max}
                    style={{
                      height: '36px',
                      width: hasQuickOptions ? '88px' : '100%',
                      flex: hasQuickOptions ? '0 0 88px' : '1 1 auto',
                      boxSizing: 'border-box',
                      border: '2px solid #121212',
                      borderRadius: '9px',
                      padding: '0 10px',
                      fontSize: '15px',
                      fontWeight: 800,
                      fontFamily: HEADLINE_FONT,
                      fontVariantNumeric: 'tabular-nums',
                      background: '#fffdf7',
                      color: '#121212',
                      outline: 'none',
                    }}
                    onFocus={(e) => { e.target.style.boxShadow = '0 0 0 3px rgba(59, 184, 216, 0.25)'; }}
                    onBlur={(e) => { e.target.style.boxShadow = 'none'; }}
                  />

                  {hasQuickOptions && (
                    <div style={{
                      display: 'flex',
                      alignItems: 'center',
                      gap: '5px',
                      flex: '1 1 auto',
                      flexWrap: 'nowrap',
                      minWidth: 0,
                    }}>
                      {field.quickOptions.map((value) => {
                        const optionValue = value === 0 ? '0' : String(value);
                        const isActive = currentString === optionValue || (value === 0 && currentString === '' && field.name === 'maxCommentsPerVideo');
                        return (
                          <button
                            key={value}
                            type="button"
                            onClick={() => setValues((prev) => ({ ...prev, [field.name]: optionValue }))}
                            style={{
                              flex: '1 1 0',
                              minWidth: 0,
                              height: '36px',
                              padding: '0 6px',
                              border: '2px solid #121212',
                              borderRadius: '9px',
                              background: isActive ? '#121212' : '#fffdf7',
                              color: isActive ? '#fff8da' : '#121212',
                              fontSize: '12px',
                              fontWeight: 900,
                              fontVariantNumeric: 'tabular-nums',
                              fontFamily: BODY_FONT,
                              whiteSpace: 'nowrap',
                              cursor: 'pointer',
                              transition: 'background 120ms ease, color 120ms ease',
                            }}
                          >
                            {buildQuickOptionLabel(field, value)}
                          </button>
                        );
                      })}
                    </div>
                  )}
                </div>

                {field.helpText && (
                  <small style={{
                    color: '#5a554c',
                    lineHeight: 1.45,
                    fontSize: '11px',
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

        <div style={{ display: 'flex', justifyContent: 'flex-end', gap: '10px', marginTop: '16px' }}>
          <button
            type="button"
            onClick={() => onResolve(null)}
            style={{
              flex: 1,
              height: '40px',
              background: '#fffdf7',
              color: '#121212',
              border: '2px solid #121212',
              borderRadius: '11px',
              padding: '0 18px',
              fontSize: '14px',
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
              height: '40px',
              background: invalid ? '#ddd' : '#3bb8d8',
              color: '#121212',
              border: '2px solid #121212',
              borderRadius: '11px',
              padding: '0 20px',
              fontSize: '14px',
              fontWeight: 900,
              fontFamily: HEADLINE_FONT,
              cursor: invalid ? 'not-allowed' : 'pointer',
              boxShadow: invalid ? 'none' : '2px 2px 0 #121212',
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
