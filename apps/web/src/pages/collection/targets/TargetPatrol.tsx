import { useState } from 'react';
import { useNavigate } from 'react-router';
import { ActionButton } from '../../../shared/ActionButton';
import { IntelligenceIcon } from '../../../shared/IntelligenceIcon';
import type { Drawer } from './api';
import { listHref, returnFields, type Commands } from './useWorkspace';
import { TargetStatus } from './inspection/TargetStatus';
import { ruleLabels } from './inspection/inspectionPresent';
import styles from './inspection/TargetResearch.module.css';

type Rule = NonNullable<Drawer['rules']>[number];

function frequency(seconds: number | null) {
  if (seconds === null) return '—';
  const hours = Math.max(1, Math.round(seconds / 3600));
  if (hours % 24 === 0) return hours === 24 ? '每天' : `每 ${hours / 24} 天`;
  return `每 ${hours} 小时`;
}
function scope(rule: Rule) {
  return [
    rule.scroll === null ? '' : `下滑 ${rule.scroll} 屏`,
    rule.top === null ? '' : `点赞前 ${rule.top} 篇`,
    rule.days === null ? '' : `近 ${rule.days} 天发布`,
  ].filter(Boolean).join(' · ') || '不限';
}

export function Patrol({ data, params, commands }: { data: Drawer; params: URLSearchParams; commands: Commands }) {
  const navigate = useNavigate();
  const [retiring, setRetiring] = useState<string | null>(null);
  const rules = data.rules,
    t = data.target;
  const ruleTitle = (slot: string) => slot === 'primary' ? (t.kind === 'creator' ? '作者主页' : '默认规则') : ruleLabels[slot] ?? '其他规则';
  const send = (rule: Rule, kind: 'pause' | 'resume') => void commands.run('rules', {
    ...returnFields(params), target_ref: t.targetRef, rule_slot: rule.slot, expected_revision: rule.revision,
    idempotency_key: crypto.randomUUID(), command_kind: kind, return_drawer: t.targetRef, return_dtab: 'patrol',
  });
  const retire = (rule: Rule) => {
    setRetiring(null);
    void commands.run('monitor-rules-retire', {
      ...returnFields(params), row_target_ref: t.targetRef, rule_ref: rule.ruleRef, return_drawer: t.targetRef, return_dtab: 'patrol',
    });
  };
  return (
    <>
      <TargetStatus data={data} params={params} />
      <section className={`c-dw-section ${styles.patrol}`} aria-labelledby="patrol-rules-title">
        <div className={styles.sectionHead}>
          <h3 id="patrol-rules-title">巡查规则{rules?.length ? <span className={styles.count}>{rules.length}</span> : null}</h3>
          {t.kind === 'keyword'
            ? <ActionButton onClick={() => navigate(listHref(params, { rule: t.targetRef, rule_slot: 'new' }))}><IntelligenceIcon name="add" size={16} />添加规则</ActionButton>
            : <ActionButton onClick={() => navigate(listHref(params, { rule: t.targetRef }))}><IntelligenceIcon name="adjust" size={16} />管理巡查</ActionButton>}
        </div>
        {rules === null ? (
          <p className={styles.empty}>巡查规则暂时读不到，请稍后刷新。</p>
        ) : rules.length === 0 ? (
          <p className={styles.empty}>还没有巡查规则。</p>
        ) : (
          <div className={styles.tableScroll}>
            <table className={styles.table}>
              <caption className="v7-sr-only">这个目标的巡查规则</caption>
              <colgroup><col className={styles.colRule} /><col className={styles.colRuleState} /><col className={styles.colFrequency} /><col /><col className={styles.colTime} /><col className={styles.colTime} /><col className={styles.colRuleActions} /></colgroup>
              <thead>
                <tr>{['规则', '状态', '频率', '采集范围', '下次巡查', '上次成功'].map((h) => <th scope="col" key={h}>{h}</th>)}<th scope="col" className={styles.alignEnd}>操作</th></tr>
              </thead>
              <tbody>
                {rules.map((r) => (
                  <tr key={r.ruleRef}>
                    <th scope="row">{ruleTitle(r.slot)}</th>
                    <td><span className={styles.ruleState} data-on={r.enabled}>{r.enabled ? '巡查中' : '已暂停'}</span></td>
                    <td>{frequency(r.interval)}</td>
                    <td className={styles.cellWrap}>{scope(r)}</td>
                    <td className={styles.moment}>{r.enabled ? r.next ?? '未排定' : '—'}</td>
                    <td className={styles.moment}>{r.last ?? '暂无'}</td>
                    <td className={styles.alignEnd}>
                      {retiring === r.ruleRef ? (
                        <span className={styles.rowActions} role="group" aria-label="确认移除规则">
                          <span className={styles.meta}>移除后不再巡查</span>
                          <ActionButton variant="quiet" onClick={() => setRetiring(null)}>取消</ActionButton>
                          <ActionButton variant="danger" disabled={commands.busy} onClick={() => retire(r)}>确认移除</ActionButton>
                        </span>
                      ) : (
                        <span className={styles.rowActions}>
                          <ActionButton variant="quiet" onClick={() => navigate(listHref(params, { rule: t.targetRef, rule_slot: r.slot }))}>编辑</ActionButton>
                          <ActionButton variant="quiet" disabled={commands.busy} onClick={() => send(r, r.enabled ? 'pause' : 'resume')}>{r.enabled ? '暂停' : '启用'}</ActionButton>
                          {rules.length > 1 && <ActionButton variant="quiet" disabled={commands.busy} onClick={() => setRetiring(r.ruleRef)}>移除</ActionButton>}
                        </span>
                      )}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </section>
    </>
  );
}
