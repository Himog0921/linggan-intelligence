import { useState, type FormEvent } from 'react';
import { Link, useSearchParams } from 'react-router';
import { command } from './aiSettingsApi';
import { budgetText, budgetUnit, controlReason, controlStatus, count, INSIGHTS_RESEARCH_TASKS, TASK_STATE, THINKING, type AiSettings, type Control, type ModelLimits, type Task } from './aiSettingsModel';
import { Field, Impact, Reference, SaveBar } from './AiSettingsFields';
import type { AiAction } from './useAiAction';
import styles from './AiSettings.module.css';
import { readLimits } from './aiSettingsForms';

export function ControlAction({ control, action, label }: { control: Control; action: AiAction; label: string }) {
  const [reason, setReason] = useState('');
  const enabled = !control.enabled;
  function change() {
    const payload = { scope: control.taskKey ? { kind: 'task', task: control.taskKey } : { kind: control.scope }, expectedRevision: control.revision, enabled, reason };
    void action.run(`control:${control.scope}`, payload, commandRef => command('control', { ...payload, commandRef }), enabled ? `${label}已启用，实际执行仍需通过所有准入条件。` : `${label}已暂停，已经发出的请求会保留最小用量回执。`);
  }
  return <Impact title={`${label} · ${controlStatus(control)}`} label={enabled ? `启用${label}` : `暂停${label}`} action={change}
    disabled={action.busy !== null || !reason.trim() || (enabled && control.lifecycle !== null && control.lifecycle !== 'active')}>
    <p>{controlReason(control) || '尚无操作原因'}。{control.taskKey ? TASK_STATE[control.lifecycle ?? ''] ?? '接入状态未知' : '仅改变本层开关，不改变其他层开关。'}</p>
    <Field label={`${label}操作原因`}><input value={reason} maxLength={300} onChange={e => setReason(e.target.value)} /></Field>
    <small>启用后允许领取已有的合格队列；暂停不取消已完成结果，也不重新启动终态批次。</small>
  </Impact>;
}
export function LimitsFields({ limits, max, levels, singleAttempt = false }: { limits: ModelLimits | null; max: { contextTokens: number; maxOutputTokens: number; maxTimeoutSeconds: number; maxAttempts: number }; levels: string[]; singleAttempt?: boolean }) {
  const canTurnOff = levels.includes('off');
  const enabledLevels = levels.filter(level => level !== 'off');
  const canTurnOn = enabledLevels.length > 0;
  const [mode, setMode] = useState(() => {
    if (limits?.thinkingLevel === 'off') return canTurnOff ? 'off' : '';
    if (limits?.thinkingLevel) return canTurnOn ? 'on' : '';
    if (canTurnOn && !canTurnOff) return 'on';
    if (canTurnOff && !canTurnOn) return 'off';
    return '';
  });
  const [level, setLevel] = useState(limits?.thinkingLevel ?? '');
  return <>
    <div className={styles.grid}>
      <Field label="输入 token 上限"><input type="number" name="inputTokens" min={1024} max={max.contextTokens} required defaultValue={limits?.inputTokens} /></Field>
      <Field label="输出 token 上限"><input type="number" name="outputTokens" min={16} max={max.maxOutputTokens} required defaultValue={limits?.outputTokens} /></Field>
      <Field label="单次等待秒数"><input type="number" name="timeoutSeconds" min={1} max={max.maxTimeoutSeconds} required defaultValue={limits?.timeoutSeconds} /></Field>
      <Field label="最多尝试次数" hint={singleAttempt ? '每个任务项仅发送一次，失败不自动重试。' : undefined}><input type="number" name="attempts" min={1} max={singleAttempt ? 1 : max.maxAttempts} readOnly={singleAttempt} required defaultValue={singleAttempt ? 1 : limits?.attempts ?? 1} /></Field>
    </div>
    <div className={styles.grid}>
      <Field label="思考开关" hint={!canTurnOn ? '此模型的能力声明仅支持关闭思考。' : !canTurnOff ? '此模型的能力声明仅支持开启思考。' : undefined}>
        <select value={mode} onChange={event => setMode(event.target.value)} required>
          <option value="" disabled>请选择</option>
          {canTurnOff ? <option value="off">关闭</option> : null}
          {canTurnOn ? <option value="on">开启</option> : null}
        </select>
      </Field>
      <Field label="思考等级">
        <select name="thinkingLevel" value={mode === 'on' && enabledLevels.includes(level) ? level : ''} onChange={event => setLevel(event.target.value)} disabled={mode !== 'on'} required>
          <option value="" disabled>{canTurnOn ? '请选择' : '无可选等级'}</option>
          {enabledLevels.map(level => <option key={level} value={level}>{THINKING[level] ?? level}</option>)}
        </select>
      </Field>
    </div>
    {mode === 'off' ? <input type="hidden" name="thinkingLevel" value="off" /> : null}
    <p><small>输入与输出之和必须在已声明的上下文容量内；保存时由服务端核对。</small></p>
  </>;
}
const COLUMNS: Record<string, string> = { title: '标题', body: '正文', tags: '标签', ocr: '图片文字', transcript: '音频转录' };
export function AiTaskForm({ data, task, action }: { data: AiSettings; task: Task; action: AiAction }) {
  const current = task.configuration;
  const [identity, setIdentity] = useState(current.model?.identityRef ?? '');
  const [budgetMode, setBudgetMode] = useState(current.budget.mode);
  const selected = data.models.find(m => m.identityRef === identity);
  const connection = data.connections.find(c => c.connectionRef === selected?.connectionRef);
  const unit = budgetUnit(task);
  const localRuntime = unit === 'character';
  const modelRequired = task.taskKey !== 'model_probe' && !localRuntime;
  const isOcr = task.taskKey === 'ocr_recognition';
  const isWorkResearch = task.taskKey === 'content_understanding_deep';
  const usesInsightsMethod = INSIGHTS_RESEARCH_TASKS.has(task.taskKey);
  async function save(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = new FormData(event.currentTarget);
    try {
      const model = modelRequired ? selected?.capability && selected.selectionModelRef ? { modelRef: selected.selectionModelRef, capabilityRef: selected.capability.capabilityRef, limits: readLimits(form) } : undefined : null;
      if (model === undefined) throw new Error('请先在模型区为当前地址登记模型能力。');
      const budget = budgetMode === 'capped' ? { mode: budgetMode, tokens: String(form.get('budgetTokens')) } : { mode: budgetMode };
      const skillVersionRef = usesInsightsMethod ? current.skillVersionRef : String(form.get('skillVersionRef') ?? '') || null;
      const payload = { taskKey: task.taskKey, expectedRevision: task.revision, model, skillVersionRef, materialColumns: form.getAll('materialColumns'), budget };
      await action.run(`config:${task.taskKey}`, payload, commandRef => command('task-configs', { ...payload, commandRef }), receipt => receipt.applied ? '配置已保存，用于后续批次；开关保持当前状态。' : '候选配置已保存，当前做法保持原版本。请到做法区试跑比较后启用。');
    } catch (error) { action.setNotice({ tone: 'error', text: error instanceof Error ? error.message : '请核对配置。' }); }
  }
  return <form className={styles.form} onSubmit={event => void save(event)}>
    <h3>{isOcr ? 'OCR 模型' : task.label + '配置'}</h3><p>{TASK_STATE[task.lifecycle] ?? '接入状态未知'} · {budgetText(current.budget, unit)}</p>
    {isOcr ? <p>手动选择图片，识别结果按来源顺序写入研究底稿，可逐张对照原图修正。保存模型配置不会开始识读。</p> : null}
    {usesInsightsMethod ? <p>洞察研究使用服务端固定的研究方法。具体派发需通过当前领域的研究审批。{isWorkResearch ? '原作成题要求高思考等级与单次尝试。' : ''} <Link to={'?view=advanced&area=skills&task=' + encodeURIComponent(task.taskKey)}>查看既往提示词</Link></p> : null}
    {modelRequired ? <><Field label={isOcr ? '选择 OCR 模型' : '选择模型'} hint={isOcr ? '复用已有连接和能力；可更换统一运输层支持的模型。文本测试成功不代表图片效果已验证。' : undefined}><select value={identity} onChange={event => setIdentity(event.target.value)} required><option value="">请选择</option>{data.models.map(model => <option key={model.identityRef} value={model.identityRef} disabled={isOcr && (!model.capability || !model.selectionModelRef)}>{data.connections.find(c => c.connectionRef === model.connectionRef)?.name} · {model.modelId}{model.capability ? '' : '（能力待配置）'}</option>)}</select></Field>
      {selected?.capability ? <LimitsFields key={`${identity}:${selected.capability.capabilityRef}`} singleAttempt={isOcr || isWorkResearch || task.taskKey.startsWith('topic_research') || task.taskKey === 'topic_work_research_points' || task.taskKey === 'work_comparison' || task.taskKey === 'creator_research' || task.taskKey === 'creator_account_research' || task.taskKey === 'comment_understanding' || task.taskKey.startsWith('comment_problem_')} limits={current.model?.identityRef === identity ? current.model.limits : null} max={{ ...selected.capability, maxAttempts: data.resources.maxAttempts }} levels={selected.capability.thinkingLevels} /> : <p>当前地址没有已声明能力，请先到模型区补齐。</p>}
      {selected && connection && data.protocol.apis[connection.api] ? <small>思考等级来自模型的能力声明。 <Link to={`?view=models&tab=technical&connection=${encodeURIComponent(connection.connectionRef)}&model=${encodeURIComponent(selected.identityRef)}`}>编辑模型能力声明</Link></small> : null}</> : localRuntime ? <p>使用本机固定的 WeMM 向量模型，不选择外部模型，材料不离开本机。</p> : <p>模型测试在模型区逐次选择连接与模型；此处仅配置测试任务的额度。</p>}
    {task.skillAllowed && !usesInsightsMethod ? <Field label="固定做法版本" hint="选择新版本并启用后替换当前版本；旧版本仍可切换回退。"><select name="skillVersionRef" defaultValue={current.skillVersionRef ?? ''} required={task.requiresSkill}><option value="">暂不绑定</option>{data.skills.flatMap(skill => skill.versions.map(version => <option key={version.versionRef} value={version.versionRef}>{skill.name} · v{version.versionNo}{version.disableModelInvocation ? '（不供模型自动发现，可人工绑定）' : ''}</option>))}</select></Field> : null}
    {['direction_list_draft', 'direction_proposal'].includes(task.taskKey) ? <fieldset><legend>允许输入的材料列</legend><div className={styles.checklist}>{Object.entries(COLUMNS).map(([key, label]) => <label key={key}><input type="checkbox" name="materialColumns" value={key} defaultChecked={current.materialColumns.includes(key)} />{label}</label>)}</div></fieldset> : null}
    <div className={styles.grid}><Field label="每日额度"><select value={budgetMode} onChange={event => { const value = event.target.value; if (value === 'unconfigured' || value === 'unlimited' || value === 'capped') setBudgetMode(value); }}><option value="unconfigured">待配置</option><option value="unlimited">当前不设每日上限</option><option value="capped">{localRuntime ? '指定每日字符上限' : '指定每日 token 上限'}</option></select></Field>
      {budgetMode === 'capped' ? <Field label={localRuntime ? '每日字符上限' : '每日 token 上限'} hint={localRuntime ? '按每次本机编码的文本字符数累计；失败的编码也计入。' : '预留额度包含每次输入与输出；未知用量仍占预留。'}><input name="budgetTokens" inputMode="numeric" pattern="[1-9][0-9]*" required defaultValue={current.budget.mode === 'capped' ? current.budget.tokens : ''} /></Field> : null}</div>
    <details><summary>当前版本与配置依据</summary><p>配置 <Reference value={current.taskConfigRef} />；修订 {count(task.revision)}</p><p>已启用做法 <Reference value={task.activeSkillVersionRef} />；{task.approvalReason ?? '尚未启用做法'}</p></details>
    <SaveBar busy={action.busy !== null} />
  </form>;
}
export function AiTaskSection({ data, action, linkBase = '?section=automation&task=' }: { data: AiSettings; action: AiAction; linkBase?: string }) {
  const [query] = useSearchParams();
  const tasks = data.tasks.filter(t => t.taskKey !== 'note_interpretation');
  const task = tasks.find(t => t.taskKey === query.get('task')) ?? tasks[0];
  return <section className={styles.section} aria-labelledby="tasks-title"><h2 id="tasks-title">自动化与额度</h2><p>全局、执行器、工作三层开关分别记录。所有开关开启后，仍需通过当前配置、材料许可和额度检查。</p>
    <div className={styles.grid}>{data.controls.filter(c => c.taskKey === null).map(control => <ControlAction key={`${control.scope}:${control.revision}`} control={control} action={action} label={control.scope === 'global' ? '全局 AI' : '执行器'} />)}</div>
    <nav className={styles.selector} aria-label="工作清单">{tasks.map(t => <Link key={t.taskKey} to={linkBase + encodeURIComponent(t.taskKey)} aria-current={task?.taskKey === t.taskKey ? 'page' : undefined}><span>{t.label}</span><small>{TASK_STATE[t.lifecycle] ?? '状态未知'}</small></Link>)}</nav>
    {task ? <>{['active', 'pending'].includes(task.lifecycle) ? <AiTaskForm key={`${task.taskKey}:${task.revision}`} task={task} data={data} action={action} /> : <section className={styles.group}><h3>{task.label} · 历史配置</h3><p>{TASK_STATE[task.lifecycle] ?? '接入状态未识别'}；保留历史版本，当前不提供配置或启用入口。</p><Reference value={task.configuration.taskConfigRef} /></section>}{data.controls.filter(c => task.lifecycle !== 'retired' && c.taskKey === task.taskKey).map(control => <ControlAction key={`${control.scope}:${control.revision}`} control={control} action={action} label={task.label} />)}</> : <p>尚未取得工作注册表。</p>}
  </section>;
}
