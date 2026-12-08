# 机会卡 v2 GA 计划（阶段 A 门槛）

> 状态: 活跃计划
> 最后核对: 2026-12-08
> 适用范围: 机会卡 v2 阶段 A（A1–A8）合并后的本机上线、观察期统计与 GA 门槛判定。
> 事实来源: playbook-v2「GA 阶段 A 门槛」、DECISIONS.md D-073/D-075/D-076、QUESTIONS.md Q-52–Q-64、main@88612b6c 的代码与迁移。
> 冲突时以谁为准: 负责人最新裁定；规格冲突以 playbook-v2 和 DECISIONS.md 为准，并回到 QUESTIONS.md。

## 1. 范围与授权

- 阶段 A 的代码在 main 已全部合并（A1–A8，最后一笔为 #736，`88612b6c`）。
- 负责人 2026-12-08 授权：本机运行库迁移到 main 最新迁移、部署 main、打开 `LINGGAN_OPPORTUNITY_CARD=enabled` 和 `LINGGAN_OPPORTUNITY_V2=enabled`。
- 授权不包括以下事项，遇到时停下请示：
  - 新的模型外发；
  - 真实采集；
  - 对外发布；
  - 删表；
  - 改 v1 页面和数据。
- 迁移只做前向，不能回滚表结构。出问题时的退路见第 6 节。

## 2. 上线时间与试运行周

- A3 在本周还没有名单时会在本周内补跑（Q-52）。周中上线时，部署后会立刻为当周选出一批，同时因为已过周一中午，A2 快照验证前会先有一条逾期告警。
- 周中上线的那一周记为**第 0 周（试运行周）**，名单照常生效，但不计入下面“前 4 个完整选择周”的统计。
- 第一个完整选择周，是上线后的第一个上海周一（例如 2026-12-08 上线，第一个完整周为 2026-12-14）。

## 3. 上线前检查

1. 运行库的当前迁移版本已记录：`SELECT max(migration_id) FROM linggan_local_schema_migration`。
2. 迁移前已备份运行库，备份放在 Git 之外（例如 `artifacts/private/`，该目录已被 .gitignore 排除）。
3. 现有本机部署流程已确认（docs/current-state.md 与最近一次部署回执）：
   - `scripts/local-runtime.sh` 对已安装运行时提供 `migrate-external`，对开发库提供 `migrate`；迁移前运行时必须停止，脚本会检查；
   - 两个开关写入 API 和 AI 执行器共用的运行环境。
4. **AI 执行器的现状已确认。** A2 快照刷新和 A3 每周选择都运行在 AI 执行器里，执行器不运行就不会出名单。执行器同时承担评论研究等模型任务：如果它当前是关闭的，打开它会带来模型外发，必须先请示负责人。
5. 评论研究已有 ADHD 领域的已核验问题（V0.2 时 37 个）。
6. 至少一个运营账号能登录（领取和纠正的操作人取自登录会话）。
7. 就绪告警的本机通知渠道可用（名单逾期和自动保护触发靠它提醒）。

## 4. 上线当天核对

1. 迁移记录包含 0257、0258、0260、0261、0272，对应的表和视图存在。
2. `GET /api/local/opportunity/v2/status` 返回 `{"enabled": true}`；首页显示 v2，v1 路由仍可访问。
3. A2 首次刷新成功：`linggan_opportunity_v2_snapshot_validation` 有 ADHD 领域的行，`projection_pending = false`，快照表有行。
4. 当周名单生成：`linggan_opportunity_v2_selection_week` 出现当周回执；入选不超过 8 个，创作工作台出现同样数量的创作备选；候补和不合格都有原因。
5. 就绪账本里 `opportunity_v2_weekly_selection` 最终为 `ok`。名单生成前会有一条 `warn` 或 `alert`，属于预期。
6. 上线核对只读，不代运营执行领取、纠正或撤销：决策账本只能追加，测试操作会计入 GA 统计。

## 5. 观察期

### 5.1 期限与门槛

- 观察期至少 2 个完整选择周。纠正率按前 4 个完整选择周统计（D-073）。
- GA 通过条件（playbook-v2「GA 阶段 A 门槛」）：
  1. 无人介入，每个完整周的周一按时产出名单和创作备选；
  2. 决策表能回答每张卡为什么入选、谁领取了、有没有被纠正；
  3. 前 4 个完整选择周的纠正率不超过 30%。超过时退回建议模式，进入 B 阶段前由负责人重新确认；
  4. 每周记录合格问题数和候补数。近 30 天新增普遍为 0、排名区分度很低时，按 D-075 提前复核配额。

### 5.2 纠正率口径

- 本计划按以下口径统计，负责人可以调整：
  - 分子：本周入选和递补卡片上**未撤销**的纠正条数，「标记选错」和「记为选错」都算；
  - 分母：本周回执中的首批入选数。
- 第 0 周（试运行周）不计入。

### 5.3 每周只读统计

每周一名单生成后，在运行库执行一次，结果只记聚合数字，写进 PROGRESS.md。

```sql
-- 只读。ADHD 领域；最近 8 个选择周。
SELECT to_char(w.week, 'YYYY-MM-DD') AS week,
       to_char(w.picked_at AT TIME ZONE 'Asia/Shanghai', 'YYYY-MM-DD HH24:MI') AS picked_at_shanghai,
       w.policy_version, w.quota,
       (w.report->>'eligible')::int AS eligible,
       (w.report->>'picked')::int AS picked,
       (w.report->>'queued')::int AS queued,
       (w.report->>'ineligible')::int AS ineligible,
       (w.report->>'unknownReadouts')::int AS unknown_readouts,
       w.report->'protection'->>'state' AS protection,
       (SELECT count(*) FROM linggan_opportunity_v2_pick_state p
         WHERE p.domain_ref = w.domain_ref AND p.week = w.week AND p.owner_ref IS NOT NULL) AS claimed,
       (SELECT count(*) FROM linggan_opportunity_v2_correction_state c
         WHERE c.domain_ref = w.domain_ref AND c.week = w.week AND c.active) AS active_corrections,
       (SELECT count(*) FROM linggan_opportunity_v2_decision d
         WHERE d.domain_ref = w.domain_ref AND d.week = w.week AND d.result = 'backfilled') AS backfills,
       (SELECT count(*) FROM linggan_opportunity_v2_decision d
         WHERE d.domain_ref = w.domain_ref AND d.week = w.week
           AND d.matched_rule = 'marked_wrong_shortfall') AS shortfalls
FROM linggan_opportunity_v2_selection_week w
WHERE w.domain_ref = '00000000-0000-4000-8000-000000000001'
ORDER BY w.week DESC
LIMIT 8;

-- 只读。本周名单生成前后的推迟与告警记录。
SELECT signal_revision, from_state, to_state, observed_at,
       evidence->>'week' AS week, evidence #>> '{attempt,reason}' AS reason
FROM linggan_automation_readiness_transition
WHERE signal_key IN ('opportunity_v2_weekly_selection', 'opportunity_v2_auto_protection')
ORDER BY observed_at DESC
LIMIT 20;
```

### 5.4 每周记录模板（写进 PROGRESS.md）

- 周次；是否第 0 周
- 名单生成时间（上海）；生成前有没有逾期告警，推迟原因
- 合格、入选、候补、不合格、读数未知各多少
- 领取、有效纠正、递补、短缺各多少；本周纠正率
- 自动保护状态
- 异常与处理

## 6. 退路

- 需要停用 v2 时，把 `LINGGAN_OPPORTUNITY_V2` 改为非 `enabled` 并重启 API 和 AI 执行器：v2 路由返回 404，页面回到 v1，A2、A3 不再运行。
- 迁移不回滚。v2 的表和账本保留，重新打开开关后继续使用。
- 已创建的创作备选不删除。

## 7. 观察期内可以处理的小问题

- 本周名单生成前，周页的推迟原因可能显示过时的内容（就绪账本只在状态变化时写入）。
- 详情页的更新时间写成“数据截至 具体时间”，规格要求是“x 小时前更新”。

## 8. GA 判定之后

- GA 通过并经负责人确认，进入 B 阶段：B0 外部回答匹配需要模型外发授权；B2 我方供给、B4 建议角度可以先开工。
- 纠正率超线时，先退回建议模式，由负责人重新确认后再进入 B 阶段。
