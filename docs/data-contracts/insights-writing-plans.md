# 写案的表达片段关联

> 状态: 代码事实优先
> 最后核对: 2026-12-28
> 适用范围: G3 与 G4 的本地作品判定、选题取材、个人写案和来源回查
> 事实来源: [写案服务](../../crates/intelligence/src/insights/research/writing_plans.rs)、[作品判定](../../crates/intelligence/src/insights/work_summary.rs)、[写案迁移](../../database/migrations/0309_insights_writing_expression_pins.sql)
> 冲突时以谁为准: 对应版本的数据库约束、服务端代码和可重放的契约测试

## 精确关联

`POST /api/insights/writing-plans` 和 `PUT /api/insights/writing-plans/{id}` 可在 `document` 同级提交 `expression_pins`。每项含 `material_id`、`revision_ref` 和 `fragment_key`，只关联对应的 `work` 材料。一个材料 ID 最多关联一个片段。同一作品的不同片段使用不同的材料 ID。写案详情和保存回包返回当前关联数组。列表回包只包含写案摘要。

省略 `expression_pins` 时，服务端保留材料 ID、作品和评价引用均未改变的关联。删除材料或更换来源会清除对应关联。提交空数组会清除全部关联。关联和文档在同一个事务提交，共用 `expected_revision`。过期保存返回 409、`version_changed` 和 `details.current_revision`。非法关联返回 422、`invalid_material_binding` 及 `details.material_id`、`details.index`、`details.field`。索引从零起，有所属材料时指向材料序号，孤立关联指向提交的关联序号。

写案每次读取或保存均按当前可见范围验证作品及证据，按保存的研究修订取对应片段。合法的历史片段仍可查看。存在可核验的同一片段新版时，来源投影提供 `newer_expression_pin` 和 `newer_editorial_use`，由成员选择是否替换。若仅表达片段不可用且原作当前仍可查看，投影只提供原作入口所需的 `profile_ref` 和 `current_evaluation_ref`。原作也失去访问权时，这两个字段为空。旧关联和文本在存储层保留，已隐藏的片段、备注和关联段落不进入回包。写案中的未关联原创仍可查看和编辑。

跨领域、参考来源、表达专用领域和我方发布材料均以 `reference_only` 保存，可在写案保留位置。服务端拒绝将这些材料绑定到新的正文段落。写案读取、创建和保存仅使用已有资料。

## 作品判定与取材

三个作品入口、选题和写案沿用 `POST /api/insights/work-summaries`。这是无副作用的批量读取，一组不超过 100 个请求键。列表按当前可见范围及业务域分批。缺失的项保持未知，部分读取失败只重试失败批次。

- 写案传入 `source_kind=plan_material`、本人 `plan_ref` 和材料实例 `subject_ref`。当前判定仍在顶层，保存的评价编号在 `my_state.pinned_evaluation_ref`。仅当原评价与现行评价不同且可见时才附带 `pinned_summary`，使用相同的指标字段白名单，不返回原始事实表或现行表达建议。只读比较不会改写写案。
- 选题详情及证据接口可在单条 `evidence` 中返回 `material_ref` 与 `material_revision_ref`。须与该条 `evidence_ref` 一同使用。只在同作品、同条证据、已获授权的当前读者材料中查得时提供。缺少引用时仍可查看来源。表达参考不参与独立支持来源计数。
- 发布列表的 `semanticDomainRef` 表示用于读取作品评价的业务域。可选参数 `diagnosis` 只接受 `read_hit_weak_cover`、`excellent_cover_retest`、`dual_benchmark`。服务端以可见的小红书已投影记录在分页前过滤。保存后最新读数与评价采用值不同的时段，前端保留读数、标记更新中，可重试查看。原有台账编辑、同步和非小红书口径保持独立。
