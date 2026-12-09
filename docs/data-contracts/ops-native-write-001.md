# 运营原生写入数据合同（OPS-NATIVE-WRITE-001）

> 状态: 权威当前
> 最后核对: 2026-12-06
> 适用范围: OPS-LAUNCH-001 阶段 2 的原生账号、发布、手工阅读量、封面点击率与日报；请求幂等、并发版本与历史来源边界
> 事实来源: `01_IMPLEMENTATION_MANUAL.md` §4–§6、验收 D01–D11；迁移 `0154_ops_native_write_model.sql`、`0155_ops_native_publication_date_precision.sql`、`0255_ops_manual_cover_click_rate.sql`、`0256_ops_publication_operator_edit.sql`；既有 `OPS-LEDGER-001`
> 冲突时以谁为准: Mog 最新确认、OPS-LAUNCH-001、真实 schema/API、[OPS-LEDGER-001](ops-ledger-001.md)

## 1. 统一账本，不伪造迁入

`linggan_ops_account`、`linggan_ops_publication`、`linggan_ops_view_report`、`linggan_ops_cover_click_rate_report` 和 `linggan_ops_daily_report` 分别承载账号、发布登记、阅读量填报、封面点击率填报和日报。每行只有一种来源：

| 来源 | `source_system` / `source_kind` | 能表达什么 | 禁止事项 |
| --- | --- | --- | --- |
| 历史迁入 | `content_workbench` / `workbench_import` | 旧工作台在导出时记录的值 | 不能让原生写入生成批次、来源记录或迁入操作者 |
| 原生运营 | `linggan_native` / `linggan_ops_manual` | 已认证成员在 Linggan 中明确提交的当前运营事实 | 不能回填或改写历史导入语义 |

原生主记录的 `source_record_id` 必须等于自身 UUID 文本；它不是外部系统 ID。原生行的导入批次、旧来源时间和旧回流字段必须为 `NULL`。迁入行不能带任何 `native_*` 字段。数据库约束负责阻止两种来源混写。

## 2. 对象、历史与空值

- 账号：稳定 `account_ref`；`native_record_state` 为 `active` 或 `archived`。改名、负责人、业务或健康不会更换 ID。归档不删除历史发布。
- 发布：稳定 `publication_ref`；记录发布人、实际登记人和发布当时的业务 `native_business_domain_ref`。`active` / `revoked` 是可恢复的生命周期，不等于从平台删除。账号平台与发布平台必须一致。只知道日期时，`native_published_on` + `native_published_precision=day` 记录该事实，`published_at` 必须为 `NULL`；不得伪造零点或当前时刻。已知具体时刻才使用 `precision=instant`。
- 手工阅读量：每一次保存向 `linggan_ops_view_report` 追加一行；`value=0` 合法，`cleared` 表示未知。当前值由最新追加报告决定。小红书最新有效值 `>=5000` 才判爆款；抖音不判爆款。
- 封面点击率：每次保存向 `linggan_ops_cover_click_rate_report` 追加记录，并关联实际填报成员和成功回执。最新手填值优先用于发布列表、详情和导出。无手填记录时沿用历史迁入值。手填 `0%` 是确定值，清除后显示为未填。
- 日报：原生唯一性是稳定 `native_member_ref + business_date`。`links_opened_count` 和 `followers_gained` 中 `NULL` 表示未填，`0` 表示明确填零；不能由 GET 补写。每次成功保存另追加 `linggan_ops_daily_report_revision`，使实际保存人和版本可追溯。
- 已迁入日报保留旧的必填 `0`，因为无法倒推出它当时是未填还是零。

## 3. 写入请求、重试与并发

每个原生写命令有调用方生成的 UUID `request_ref`、经服务端规范化后计算的 `payload_sha256`、服务器认证的 `actor_member_ref` 和一次不可变 `linggan_ops_native_write_request` 回执。

| 情况 | 结果 |
| --- | --- |
| 同一请求号、同一载荷 | 返回首次回执；不重复创建或追加 |
| 同一请求号、不同载荷 | 拒绝为请求冲突；不写新事实 |
| 版本不匹配 | `stale` 回执，返回最新版本；不静默覆盖 |
| 校验或权限失败 | `rejected` 回执，不产生目标记录/修订；同号同载荷可重放该回执 |

业务代码必须在同一事务内：锁定/比较当前版本 → 写主记录或追加报告 → 写请求回执和必要修订 → 提交。浏览器提交的人员、岗位、业务或账号归属均不是授权依据；服务端按当时会话、角色和当前责任重新判断。

### 手填封面点击率

`POST /api/local/ops/native/publications/{publication_ref}/cover-click-rate-reports` 沿用手工阅读量的会话和发布记录写入权限。`reportKind=value` 接受整数 `rateBps`，范围 0 至 10000，1234 表示 12.34%。`reportKind=cleared` 使用 `rateBps=null`。发布读接口的 `coverClickRate` 使用百分数单位，1234 个基点返回 12.34。`coverClickRateSource` 为 `manual`、`imported` 或 `null`。手工清除后仍返回 `manual` 来源，保留清除事实。

### 编辑、撤销和恢复发布登记

`POST /api/local/ops/native/publications/{publication_ref}/operator-changes` 接收 `requestId`、`expectedVersion` 与 `action`。编辑传 `action=edit` 和明确改动的 `changes`。原生登记支持改账号、业务日、标题、阅读量、封面点击率、点赞、收藏和评论。阅读量使用 `views: { value, asOf }`。阅读量、点击率和互动量中的 `null` 表示清除为未填。账号须匹配发布平台和登记业务。修改现有发布须具备原账号的写权限，更换账号的目标须由当前登录成员负责。日期改为仅知业务日时，当前登记的精确时刻移入审计历史。更换账号会递增采集版本。

`action=delete` 撤销原生发布登记，默认列表、导出和按发布登记计算的统计排除该记录。`GET /api/local/ops/publications?deleted=true` 按原有人员和业务范围展示已撤销原生登记，`action=restore` 恢复登记。两项命令采用同一会话、写权限和版本检查。历史迁入登记保留来源，只开放阅读量和封面点击率追加报告。

每次接受的操作追加唯一版本并连接请求回执。必需的登记变动、版本、指标报告和回执在同一事务提交。最新手填更正优先于对应的采集或历史显示值，并保留原采集事实。读接口返回操作版本供下一次编辑或撤销使用。

### 从稿件登记发布

`POST /api/local/ops/native/publications` 可带 `creation: { workId, expectedRevision }`。服务端核对会话、稿件创建人、保存版本、业务域、版本中的小红书账号和账号当前负责人。普通写手与组长从本人稿件登记，管理员可登记历史稿件。发布记录、稿件版本关联、登记人和回执在同一事务提交。沿用同一请求会重放首次结果。同一稿件、账号和规范链接已有有效的原生发布关联时，返回该记录及版本。阅读量仍以 `publication_ref` 追加到运营台账。

## 4. 当前切片的明确边界

`0154` 与 `0155` 建立来源边界、审计容器和发布日期精度；`0155` 会把已按 `0154` 登记的原生时刻行按上海业务日回填为 `instant`，再收紧约束。当前已有受 active session 与同源守卫保护的单事实命令：创建原生账号、创建原生发布、追加手工阅读量、创建或以期望版本更新本人日报。服务端从会话确定 actor；发布/阅读量再按当前账号责任、组长同组或管理员权限判定。请求号先被事务锁定；重复同载荷返回原回执，验证失败、权限失败和版本陈旧也会留回执。账号平台身份检查另以事务 advisory lock 串行化，不能由并发窗口绕过。

这不是批量、编辑、撤销/恢复、归档/交接、管理员代填、统一读投影或 UI 的完成声明；更不是旧工作台停写、正式 schema 迁移、真实团队数据、邮件或平台采集。采集同步仍必须接入既有 Request → Admission → WorkOrder → Lease → Task/Attempt → Package/Receipt 链，不能把此表当作第二个任务队列。

## 5. 验收覆盖映射

| 验收 | 本合同/迁移现在提供 | 后续仍需证明 |
| --- | --- | --- |
| D01 | 原生稳定 ID、来源隔离、账号状态和版本字段；单账号创建及平台身份冲突检查 | 编辑/归档/交接和 UI |
| D02 / D09 | 请求回执、载荷指纹、版本字段；单事实 HTTP 重放、校验/权限拒绝与日报版本冲突 | 多行逐项批量回执、超时恢复 UI |
| D04 / D10 / D11 | 发布时业务、日期/时刻精度、撤销/归档状态、审计字段；单发布登记 | 编辑、撤销/恢复、管理员更正、统计和概览联动 |
| D05 / D06 / D07 | 阅读量追加模型、日报原生空值和修订；单条阅读量与本人日报命令 | 批量填报、月累计/待填投影和页面 |
| D08 | 来源互斥与旧语义保留 | 原生和历史共同的正式读模型与切换对账 |

因此本合同不是“数据模块已交付”声明；任何真实上线、旧入口停写或业务验收仍需独立授权与回执。

### PR #495 发布前修正（2026-10-26）

日报修正须同时提交 `dailyRef` 与 `expectedVersion`；服务器只允许修改当前会话成员/日期对应的精确记录，错绑记录返回拒绝回执。签名执行链接必须与登记链接、规范链接及已知平台内容身份一致，冲突不创建 locator。原生人日唯一性以稳定成员身份约束；历史导入的人名/日唯一索引只约束导入行。发布单条/批量的未确认响应均保留原 payload/requestId，锁定字段并沿同一请求重试；选中但未填写的阅读量不得转为零。


## 第一批运营使用补充

- `POST /api/local/ops/native/accounts/{accountRef}/device-code` 仅维护仍在台账中的迁入账号设备编号，参数为 `requestId`、`expectedVersion` 和 `deviceCode`。已有账号私有字段、来源、平台身份与历史负责人不由此命令编辑。管理员、当前负责人和同组组长沿用现有账号写权限。
- 账号设备编号编辑版本初始为 1。每次有效变更将上一值、新值（`null` 表示明确清除）和写入回执追加到设备变更记录。列表和导出取最新有效版本，原迁入值保留。
- `POST /api/local/ops/native/accounts/{accountRef}/operating-status` 允许管理员、当前负责人及符合已有账号写权限的组长手动设置台账内迁入账号的运营状态。参数为 `requestId`、`expectedVersion`、`status`，状态支持 `active`、`warming`、`paused`。独立的 `statusVersion` 初始为 1，每次有效更改追加上一值、新值和写入回执。账号列表、导出、运营汇总及按运营状态筛选的创作账号使用最新手填值，首次填写前沿用原迁入值。
- `POST /api/local/ops/native/daily-reports` 可提交 `pushCardsCount`。服务端按当前会话成员的推卡填报配置校验。助理必填非负整数推卡数，打开和加微必须为空。其他成员继续用原有日报字段。0 是已报告零张，历史日报不会推断推卡数。本人补填推卡时保留此前已保存的打开和加微值，实际结果一并进入日报修订。
