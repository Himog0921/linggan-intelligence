import { useState, type ReactNode } from 'react';
import { ActionButton } from '../../../shared/ActionButton';
import { CommandForm } from './CommandForm';
import { formatCountBoundary, humanMoment } from '../../../shared/formatting';
import type { StationSection } from './stationDispatch';
import { createBrowserPairingCode, type StationEntry } from './managementApi';
import styles from './Management.module.css';

function capabilityLabel(capability: string, label: string) {
  const labels: Record<string,string> = {'collection.single_run.v1':'单次采集','collection.all_public.v1':'深度评论采集',batch_checkpoint:'批次进度记录'};
  return labels[capability] ?? (label === capability && !/[\u3400-\u9fff]/.test(label) ? '其他能力' : label);
}

function BrowserPairing({ stationRef }: { stationRef: string }) {
  const [code, setCode] = useState('');
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState('');

  async function issueCode() {
    if (busy) return;
    setBusy(true);
    setCode('');
    setMessage('');
    try {
      setCode(await createBrowserPairingCode(stationRef));
      setMessage('请把连接码输入正式插件。15 分钟内可连接一台设备。');
    } catch {
      setMessage('未能取得连接码。请确认已用管理员账号登录。');
    } finally {
      setBusy(false);
    }
  }

  async function copyCode() {
    try {
      await navigator.clipboard.writeText(code);
      setMessage('连接码已复制。');
    } catch {
      setMessage('请手动选择并复制连接码。');
    }
  }

  return (
    <section className={styles.pairing}>
      <h4>连接远程浏览器</h4>
      <div className={styles.form}>
        <ActionButton type="button" onClick={issueCode} disabled={busy}>
          {busy ? '生成中…' : '生成连接码'}
        </ActionButton>
        {code && <><input aria-label="浏览器连接码" readOnly value={code} /><ActionButton type="button" onClick={copyCode}>复制</ActionButton></>}
      </div>
      {message && <p role="status">{message}</p>}
    </section>
  );
}

const stationSectionOrder = ['dispatch', 'connection', 'account', 'capabilities', 'settings'] as const;

export function StationSettings({ station, accountAvailable, reload, entrySection, dispatch }: {
  station: StationEntry;
  accountAvailable: boolean;
  reload: () => void;
  entrySection: StationSection | null;
  dispatch: ReactNode;
}) {
  const account = station.account;
  const sections: Record<typeof stationSectionOrder[number], ReactNode> = {
    dispatch,
    connection: <section key="connection" data-runtime-section="connection" tabIndex={-1}>
      <h4>连接插件</h4>
      <dl className={styles.facts}>
        <div><dt>连接</dt><dd>{station.stateLabel}</dd></div>
        <div><dt>最近报到</dt><dd>{humanMoment(station.lastSeen)}</dd></div>
        <div><dt>插件版本</dt><dd>{station.pluginVersion ?? '未知'}</dd></div>
      </dl>
      {entrySection === 'connection' && <p>在工位浏览器中打开插件配置，点击「立即检查」，再刷新最近报到。</p>}
      <CommandForm action={station.claimWindowOpen ? 'runtime-close-window' : 'runtime-claim-window'} className={styles.form} fields={{ station_ref: station.stationRef }} onWritten={reload}>
        {station.claimWindowOpen ? <ActionButton type="submit">关闭认领窗口</ActionButton> : <>
          <label htmlFor={`claim-hours-${station.stationRef}`}>有效期</label>
          <select id={`claim-hours-${station.stationRef}`} name="valid_for_hours" defaultValue="24"><option value="24">24 小时</option><option value="8">8 小时</option><option value="1">1 小时</option></select>
          <ActionButton type="submit">开启认领窗口</ActionButton>
        </>}
      </CommandForm>
      <BrowserPairing stationRef={station.stationRef} />
    </section>,
    account: <section key="account" data-runtime-section="account" tabIndex={-1}>
      <h4>接活与账号</h4>
      {account ? <>
        <dl className={styles.facts}>
          <div><dt>自动接活</dt><dd>{account.accepting ? '已开启' : '已暂停'}</dd></div>
          <div><dt>插件安装</dt><dd>{account.installationLabel}</dd></div>
          <div><dt>连接凭据</dt><dd>{account.credentialValid ? '有效' : '缺失或已失效'}</dd></div>
          <div><dt>账号绑定</dt><dd>{account.bindingLabel}</dd></div>
          <div><dt>最近观察</dt><dd>{humanMoment(account.observed)}</dd></div>
          {account.hasLiveLease && <div><dt>账号任务</dt><dd>正在执行</dd></div>}
        </dl>
        {!accountAvailable && <p>账号身份摘要未配置。</p>}
        {entrySection === 'account' && account.accepting && <p>在工位浏览器中核对平台登录账号，再刷新读数。</p>}
        <div className={styles.form}>
          <CommandForm action="runtime-accepting" fields={{ station_ref: station.stationRef, accepting: !account.accepting }} onWritten={reload}>
            <ActionButton type="submit">{account.accepting ? '暂停接活' : '恢复自动接活'}</ActionButton>
          </CommandForm>
          {account.installationRef && account.accountRef && ['unconfirmed', 'changed'].includes(account.bindingState) &&
            <CommandForm action="runtime-account-bindings" fields={{ installation_ref: account.installationRef, account_ref: account.accountRef }} onWritten={reload}>
              <ActionButton type="submit">确认这个观察账号</ActionButton>
            </CommandForm>}
        </div>
      </> : <p>接活设置与账号绑定未能读取。</p>}
    </section>,
    capabilities: <section key="capabilities" data-runtime-section="capabilities" tabIndex={-1}>
      <h4>工位能力 <small>近 7 天</small></h4>
      {entrySection === 'capabilities' && <p>核对插件版本与所需能力，在工位插件中重新自检后刷新。</p>}
      {station.selectorHealth.length > 0 && <ul className={styles.selectorHealth}>{station.selectorHealth.map((health, index) =>
        <li key={index}><span className={`c-tg-truth ${styles.truth} ${health.tone}`} title={health.detail}>{health.label}</span></li>
      )}</ul>}
      {station.capabilities === null ? <p>能力记录未能读取。</p> : station.capabilities.length === 0 ? <p>尚无能力记录。</p> :
        <div className={styles.capabilities}>{station.capabilities.map(cap => <div className={styles.capability} key={cap.capability}>
          <b>{capabilityLabel(cap.capability, cap.label)}</b>
          <span className={`c-tg-truth ${styles.truth} ${cap.className}`}>{cap.stateWord}</span>
          <p>{cap.detail}{cap.executionFailures > 0 && <> · 另有 {cap.executionFailures} 次执行失败</>}</p>
        </div>)}</div>}
    </section>,
    settings: <section key="settings">
      <h4>工位设置</h4>
      <dl className={styles.facts}><div><dt>今日额度</dt><dd>{formatCountBoundary(station.dailyUsed).display} / {formatCountBoundary(station.dailyQuota).display}</dd></div></dl>
      <CommandForm action="runtime-rename" className={styles.form} fields={{ station_ref: station.stationRef }} onWritten={reload}>
        <label htmlFor={`station-name-${station.stationRef}`}>名称</label>
        <input id={`station-name-${station.stationRef}`} name="display_name" required maxLength={60} defaultValue={station.name} />
        <ActionButton type="submit">保存名称</ActionButton>
      </CommandForm>
      <p>停用后不再自动领取新任务。</p>
      <CommandForm action="runtime-retire" fields={{ station_ref: station.stationRef }} onWritten={reload}>
        <ActionButton variant="danger" type="submit">停用这台工位</ActionButton>
      </CommandForm>
    </section>,
  };
  const order = entrySection ? [entrySection, ...stationSectionOrder.filter(section => section !== entrySection)] : stationSectionOrder;
  return <div className={styles.settings}>{order.map(section => sections[section])}</div>;
}

export function RegisterStation({ reload, onApplied }: { reload: () => void; onApplied: () => void }) {
  return <section className={styles.register} aria-labelledby="station-register-title"><h3 id="station-register-title">新增工位</h3><p>先为执行设备命名，再在这台工位中开启认领窗口，连接浏览器插件。</p><CommandForm action="runtime-register" className={styles.form} onWritten={reload} onApplied={onApplied} resetOnApplied><label htmlFor="station-name">工位名称</label><input id="station-name" name="display_name" required maxLength={60} defaultValue="本机 Chrome"/><ActionButton variant="primary" type="submit">登记工位</ActionButton></CommandForm><p>登记只保存本地工位信息，不会启动采集。</p></section>;
}
