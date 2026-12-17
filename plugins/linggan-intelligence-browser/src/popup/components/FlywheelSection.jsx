import React, { useState } from 'react';
import { LINGGAN_ORIGIN, PUBLIC_BROWSER_ORIGIN } from '../../linggan/browserConfig.js';

function XhsCooldown({ station }) {
  const until = station?.xhsCooldownUntilMs;
  if (!Number.isSafeInteger(until) || until <= Date.now()) return null;
  return <p role="status" className="station-hint">
    小红书接单冷却至 {new Date(until).toLocaleString('zh-CN', { month: '2-digit', day: '2-digit', hour: '2-digit', minute: '2-digit', hour12: false })}，抖音不受影响。
  </p>;
}

function PublicConnection({ station, onPair, onExport, onTest, testing }) {
  const [code, setCode] = useState('');
  const [pairing, setPairing] = useState(false);
  const [message, setMessage] = useState('');
  const queue = station?.deliverySummary;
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
        {paired && <button type="button" className="popup-btn outline small" onClick={async () => {
          try {
            setMessage(await onExport() ? '已导出本机待交付材料。' : '本机没有待交付材料。');
          } catch {
            setMessage('本机待交付材料暂时无法读取。');
          }
        }}>导出待交付材料</button>}
        {(message || station?.authorizationMessage) && <p role="status">{message || station.authorizationMessage}</p>}
        {paired && <XhsCooldown station={station} />}
        {paired && <dl className="station-diagnostic-grid">
          <div className="station-diagnostic-item"><dt>工位</dt><dd>{station.stationName}</dd></div>
          <div className="station-diagnostic-item"><dt>接单开关</dt><dd>{station.stationAccepting === true ? '已开启' : station.stationAccepting === false ? '已暂停' : '未知'}</dd></div>
          <div className="station-diagnostic-item"><dt>最近签到</dt><dd>{time(station.lastPollAt)}</dd></div>
          <div className="station-diagnostic-item"><dt>最近领单</dt><dd>{time(station.lastClaimAt)}</dd></div>
          <div className="station-diagnostic-item"><dt>最近交付回执</dt><dd>{time(station.lastReceipt?.at)}</dd></div>
          <div className="station-diagnostic-item"><dt>本工位待交付</dt>
            <dd>{queue ? queue.pending + ' 个采集包' : '待确认'}</dd></div>
        </dl>}
        {paired && (queue?.comments > 0 || queue?.replies > 0) && <p className="station-hint">
          待交付中含主评 {queue.comments} 包、回复 {queue.replies} 包。
        </p>}
        {paired && queue?.terminal > 0 && <p className="station-hint">
          另有 {queue.terminal} 个采集包已停止重试，可导出核对。
        </p>}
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
    ? '派发任务使用下方工位。'
    : String(executionStation?.authorizationMessage || 'Linggan 工位状态当前未读取。');

  return (
    <div className="flywheel-section">
      <div className="context-section flywheel-card">
        <div className="section-heading">
          <h2>Linggan Intelligence</h2>
          <div className="flywheel-heading-side">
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
      </div>

      <div className="station-panel">
        <div className="station-title-row">
          <span style={{ fontSize: '12px', fontWeight: 900 }}>Linggan 执行工位</span>
          <span id="pluginAuthorizationStatus" className={`flywheel-status ${stationMatched ? 'configured' : 'unconfigured'}`}>{stationBadge}</span>
        </div>
        <p id="pluginAuthorizationHint" className="station-hint">{stationHint}</p>
        {stationMatched && <XhsCooldown station={executionStation} />}
        <div className="station-diagnostics" aria-label="Linggan adapter status">
          <div className="station-diagnostic-grid">
            <div className="station-diagnostic-item"><span>匹配工位名</span><strong data-linggan-station-name>{stationMatched ? stationName : '尚未匹配'}</strong></div>
            <div className="station-diagnostic-item"><span>接活模式</span><strong>{executionStation?.stationAccepting === true ? '认领后自动接活' : executionStation?.stationAccepting === false ? '人工暂停' : '未知'}</strong></div>
          </div>
        </div>
      </div>

    </div>
  );
}
