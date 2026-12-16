import { Fragment, useState } from 'react';
import { useNavigate } from 'react-router';
import { ActionButton } from '../../../shared/ActionButton';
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
  const emptyMessage = () => {
    if (rules === null) return '巡查规则暂时读不到，请稍后刷新。';
    if (t.kind === 'keyword') {
      if (data.keywordPatrolReady === false) return '先完成关键词搜索建档，补齐已发现作品的详情后，再开启巡查。';
      if (data.keywordPatrolReady === null) return '暂时无法核对关键词建档状态，请刷新后再设置巡查。';
    }
    return '还没有巡查规则，点右上角「管理巡查」添加。';
  };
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
        {rules === null || rules.length === 0 ? (
          <>
            <div className={styles.sectionHead}><h3 id="patrol-rules-title">巡查规则</h3></div>
            <p className={styles.empty}>{emptyMessage()}</p>
          </>
        ) : (
          <div className={`${styles.card} ${styles.ruleCard}`}>
            <div className={styles.cardHead}>
              <span className={styles.identifier} aria-hidden="true">{String(rules.length).padStart(2, '0')}</span>
              <h3 id="patrol-rules-title" className={styles.cardTitle}>巡查规则</h3>
              {t.kind === 'keyword' && (
                <ActionButton className={styles.cardHeadEnd} onClick={() => navigate(listHref(params, { rule: t.targetRef, rule_slot: 'new' }))}>添加规则</ActionButton>
              )}
            </div>
            <div className={styles.tableScroll}>
              <table className={`${styles.table} ${styles.ruleTable}`}>
                <colgroup><col className={styles.ruleColName} /><col className={styles.ruleColShort} /><col /><col className={styles.ruleColTime} /><col className={styles.ruleColTime} /><col className={styles.ruleColActions} /></colgroup>
                <thead><tr><th scope="col">规则</th><th scope="col">频率</th><th scope="col">采集范围</th><th scope="col">下次巡查</th><th scope="col">上次成功</th><th scope="col"><span className="v7-sr-only">操作</span></th></tr></thead>
                <tbody>
                  {rules.map((r) => (
                    <Fragment key={r.ruleRef}>
                      <tr data-muted={!r.enabled}>
                        <th scope="row">
                          <span className={styles.ruleName}>{ruleTitle(r.slot)}</span>
                          <span className={styles.ruleState} data-on={r.enabled}>{r.enabled ? '已启用' : '已暂停'}</span>
                        </th>
                        <td>{frequency(r.interval)}</td>
                        <td className={styles.ruleScope} title={scope(r)}>{scope(r)}</td>
                        <td className={styles.moment}>{r.enabled ? r.next ?? '未排定' : '—'}</td>
                        <td className={styles.moment}>{r.last ?? '暂无'}</td>
                        <td>
                          <div className={styles.ruleActions}>
                            <ActionButton variant="quiet" onClick={() => navigate(listHref(params, { rule: t.targetRef, rule_slot: r.slot }))}>编辑</ActionButton>
                            <ActionButton variant="quiet" disabled={commands.busy} onClick={() => send(r, r.enabled ? 'pause' : 'resume')}>{r.enabled ? '暂停' : '启用'}</ActionButton>
                            {rules.length > 1 && <ActionButton variant="quiet" disabled={commands.busy || retiring === r.ruleRef} onClick={() => setRetiring(r.ruleRef)}>移除</ActionButton>}
                          </div>
                        </td>
                      </tr>
                      {retiring === r.ruleRef && (
                        <tr className={styles.ruleConfirm}>
                          <td colSpan={6}>
                            <div className={styles.ruleActions} role="group" aria-label="确认移除规则">
                              <span className={styles.confirmCopy}>移除「{ruleTitle(r.slot)}」后不再按它巡查</span>
                              <ActionButton variant="quiet" onClick={() => setRetiring(null)}>取消</ActionButton>
                              <ActionButton variant="danger" disabled={commands.busy} onClick={() => retire(r)}>确认移除</ActionButton>
                            </div>
                          </td>
                        </tr>
                      )}
                    </Fragment>
                  ))}
                </tbody>
              </table>
            </div>
          </div>
        )}
      </section>
    </>
  );
}
