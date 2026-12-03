import React, { useState } from 'react';
import { LINGGAN_ORIGIN, PUBLIC_BROWSER_ORIGIN } from '../../linggan/browserConfig.js';

function PublicConnection({ station, onPair, onExport, onTest, testing }) {
  const [code, setCode] = useState('');
  const [pairing, setPairing] = useState(false);
  const [message, setMessage] = useState('');
  const paired = station?.registered && station?.stationState !== 'credential_invalid';

  async function submit(event) {
    event.preventDefault();
    if (pairing) return;
    setPairing(true);
    try {
      const result = await onPair(code.trim());
      setMessage(result?.message || '已连接到 Intelligence 工位。');
      if (result?.success) setCode('');
    } catch {
      setMessage('未收到服务端答复。可用同一连接码重试。');
    } finally {
      setPairing(false);
    }
  }

  function time(timestamp) {
    return timestamp ? new Date(timestamp).toLocaleString() : '暂无';
  }

  return (
    <div className="flywheel-section">
      <div className="context-section flywheel-card">
        <div className="section-heading"><h2>Linggan Intelligence</h2></div>
        <div className="flywheel-url-row">
          <output className="flywheel-input" aria-label="Intelligence 正式地址">{LINGGAN_ORIGIN}</output>
          {paired && <button type="button" className="popup-btn outline small" onClick={onTest} disabled={testing}>立即检查</button>}
        </div>
      </div>
      <div className="station-panel">
        <h3>执行工位</h3>
        {!paired && (
          <form onSubmit={submit}>
            <label htmlFor="lingganBrowserPairingCode">连接码</label>
            <div className="flywheel-url-row">
              <input className="flywheel-input" id="lingganBrowserPairingCode" value={code} onChange={(event) => setCode(event.target.value)} type="password" autoComplete="off" required />
              <button className="popup-btn outline small" disabled={pairing} type="submit">{pairing ? '连接中…' : '连接'}</button>
            </div>
          </form>
        )}
        <button type="button" className="popup-btn outline small" onClick={async () => {
          try {
            setMessage(await onExport() ? '已导出本机待交付材料。' : '本机没有待交付材料。');
          } catch {
            setMessage('本机待交付材料暂时无法读取。');
          }
        }}>导出待交付材料</button>
        {(message || station?.authorizationMessage) && <p role="status">{message || station.authorizationMessage}</p>}
        {paired && <dl className="station-diagnostic-grid">
          <div className="station-diagnostic-item"><dt>工位</dt><dd>{station.stationName}</dd></div>
          <div className="station-diagnostic-item"><dt>接活</dt><dd>{station.stationAccepting ? '自动接活' : '已暂停'}</dd></div>
          <div className="station-diagnostic-item"><dt>最近签到</dt><dd>{time(station.lastPollAt)}</dd></div>
          <div className="station-diagnostic-item"><dt>最近领单</dt><dd>{time(station.lastClaimAt)}</dd></div>
          <div className="station-diagnostic-item"><dt>最近交付回执</dt><dd>{time(station.lastReceipt?.at)}</dd></div>
        </dl>}
      </div>
    </div>
  );
}

export default function FlywheelSection({
  flywheelStatus,
  executionStation,
  testing = false,
  onTest,
  onPair,
  onExport,
}) {
  if (PUBLIC_BROWSER_ORIGIN) return <PublicConnection station={executionStation} onPair={onPair} onExport={onExport} onTest={onTest} testing={testing} />;
  const statusText = {
    unconfigured: '未检查',
    configured: '本机地址已保存',
    testing: '检查中…',
    connected: '本机可访问',
    producer_not_ready: '本机可访问 / 未升级',
    disconnected: '本机不可访问',
  }[flywheelStatus] || '待检查';
  const stationName = String(executionStation?.stationName || '').trim();
  const stationMatched = executionStation?.registered === true && Boolean(stationName);
  const stationState = String(executionStation?.stationState || 'unknown');
  const stationBadge = stationMatched
    ? (executionStation?.stationAccepting === true ? '自动接活' : '已暂停')
    : (stationState === 'awaiting_claim' ? '待认领' : '未确认');
  const stationHint = stationMatched
    ? `这台插件已匹配 Intelligence 工位「${stationName}」。名称由服务端确认；插件只回显，不用本地名称建立身份。`
    : String(executionStation?.authorizationMessage || 'Linggan 工位状态当前未读取。');

  return (
    <div className="flywheel-section">
      <div className="context-section flywheel-card">
        <div className="section-heading">
          <h2>Linggan Intelligence</h2>
          <div className="flywheel-heading-side">
            <div className="flywheel-preset-row"><span className="flywheel-preset-chip active">本机 3001</span></div>
            <span id="flywheelStatus" className={`flywheel-status ${flywheelStatus}`}>{statusText}</span>
          </div>
        </div>
        <div className="flywheel-url-row">
          <output id="flywheelUrl" className="flywheel-input" aria-label="Linggan 本机地址">{LINGGAN_ORIGIN}</output>
          <button
            id="btnFlywheelTest"
            className={`popup-btn outline small${testing ? ' is-busy' : ''}`}
            onClick={onTest}
            disabled={testing}
          >
            {testing ? '检查中…' : '检查连接'}
          </button>
        </div>
        <p className="station-hint">旧插件的完整操作界面已迁入 Linggan；这里仅连接本机 Linggan，不会再连接内容工作台。</p>
      </div>

      <div className="station-panel">
        <div className="station-title-row">
          <span style={{ fontSize: '12px', fontWeight: 900 }}>Linggan 执行工位</span>
          <span id="pluginAuthorizationStatus" className={`flywheel-status ${stationMatched ? 'configured' : 'unconfigured'}`}>{stationBadge}</span>
        </div>
        <p id="pluginAuthorizationHint" className="station-hint">{stationHint}</p>
        <div className="station-diagnostics" aria-label="Linggan adapter status">
          <div className="station-diagnostic-grid">
            <div className="station-diagnostic-item"><span>匹配工位名</span><strong data-linggan-station-name>{stationMatched ? stationName : '尚未匹配'}</strong></div>
            <div className="station-diagnostic-item"><span>接活模式</span><strong>{executionStation?.stationAccepting === true ? '认领后自动接活' : executionStation?.stationAccepting === false ? '人工暂停' : '未知'}</strong></div>
            <div className="station-diagnostic-item"><span>旧工作台连接</span><strong>已切断</strong></div>
            <div className="station-diagnostic-item"><span>名称真源</span><strong>Intelligence 工位</strong></div>
          </div>
        </div>
      </div>

      <div className="station-panel">
        <div className="station-title-row">
          <span style={{ fontSize: '12px', fontWeight: 900 }}>本机暂存与恢复</span>
          <span id="stationStatus" className="flywheel-status unconfigured">浏览器本地</span>
        </div>
        <p id="stationHint" className="station-hint">
          原插件的本地暂存、恢复、Dashboard 与页面控件仍随包保留；待交付不等于 Linggan 已接纳，交付回执才决定最终状态。
        </p>
      </div>
    </div>
  );
}
