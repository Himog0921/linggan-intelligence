use super::*;
pub fn target(api: &Api, d: Uuid, t: Uuid) -> Result<Value> {
    let v = api.get(&format!(
        "/api/collection/workspace/target/{t}?domain={d}&dtab=patrol"
    ))?;
    if v["target"]["targetRef"] != t.to_string() || v["relationRole"].is_null() {
        return Err(bad("未核实目标与领域关系，请检查服务版本"));
    }
    Ok(v)
}
pub fn run(api: &Api, d: Uuid, p: &Patrol) -> Result<Value> {
    let (t, mode, rule, action) = match p {
        Patrol::List { target: t } => return Ok(result("succeeded", target(api, d, *t)?)),
        Patrol::Enable { target, mode, .. } => (*target, mode, None, "save_rule"),
        Patrol::Pause { target, mode, rule } => (*target, mode, Some(rule), "pause"),
        Patrol::Resume { target, mode, rule } => (*target, mode, Some(rule), "resume"),
    };
    let v = target(api, d, t)?;
    let rules = v["rules"]
        .as_array()
        .ok_or((8, "无法核实已有规则".into()))?;
    if v["target"]["kind"] == "keyword" && action != "pause" && v["keywordPatrolReady"] != true {
        let cause = if v["keywordPatrolReady"] == false {
            "该关键词须先完成搜索建档及待补详情，未开启巡检。"
        } else {
            "无法核验关键词建档状态，未开启巡检。"
        };
        let mut reply = result(
            if mode.apply { "blocked" } else { "preview" },
            json!({"ready":v["keywordPatrolReady"],"target":v["target"],"message":cause}),
        );
        reply["gaps"] = json!([{"code":if v["keywordPatrolReady"]==false{"baseline_not_ready"}else{"baseline_unknown"}}]);
        return Ok(reply);
    }
    let mut fields = if let Patrol::Enable { every, ranking, .. } = p {
        let is_keyword = v["target"]["kind"] == "keyword";
        if is_keyword != ranking.is_some() {
            return Err(bad("关键词必须指定 --ranking，作者不支持排序"));
        }
        let slot = ranking.as_deref().unwrap_or("primary");
        if let Some(r) = rules.iter().find(|r| r["slot"] == slot) {
            return Err((4, format!("已有同口径规则，请查看或恢复原规则 {r}")));
        }
        let panel = api.get(&format!(
            "/api/collection/workspace/target/{t}/rules?rule_slot=new"
        ))?;
        let mut form = panel["form"].clone();
        if !form.is_object() {
            return Err((8, "未取得规则参数".into()));
        }
        if is_keyword {
            if !panel["rankings"]
                .as_array()
                .is_some_and(|a| a.iter().any(|s| s == slot))
            {
                return Err(bad("排序不可用"));
            }
            form["ranking_key"] = json!(slot)
        }
        form["rule_slot"] = json!("new");
        form["automatic_enabled"] = json!(true);
        form["creator_follow_details"] = json!(false);
        form["fixed_interval_seconds"] = json!(input::seconds(every)?.to_string());
        form
    } else {
        let r = rules
            .iter()
            .find(|r| r["ruleRef"] == json!(rule))
            .ok_or_else(|| bad("该目标没有对应巡检规则"))?;
        json!({"rule_slot":r["slot"],"expected_revision":r["revision"]})
    };
    fields["target_ref"] = json!(t);
    fields["return_domain"] = json!(d);
    fields["command_kind"] = json!(action);
    fields.as_object_mut().unwrap().remove("idempotency_key");
    if !mode.apply {
        return Ok(result(
            "preview",
            json!({"fields":fields,"domains":v["relatedDomains"],"rules":rules}),
        ));
    }
    submit_rule(api, d, t, mode, action, fields)
}
fn submit_rule(
    api: &Api,
    d: Uuid,
    t: Uuid,
    mode: &Apply,
    action: &str,
    fields: Value,
) -> Result<Value> {
    let key = mode.request_id.unwrap_or_else(Uuid::new_v4);
    eprintln!("请求编号  {key}");
    let epoch = api.get("/api/collection/commands/context")?;
    let slot = if action == "save_rule" {
        fields["ranking_key"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or("primary")
    } else {
        fields["rule_slot"]
            .as_str()
            .ok_or_else(|| bad("无法识别规则"))?
    }
    .to_owned();
    let receipt = api.post(
        "/api/collection/commands/rules",
        json!({"epoch":epoch["epoch"],"requestRef":key,"fields":fields}),
    )?;
    if receipt["outcome"] != "applied" {
        return Ok(result("blocked", receipt));
    }
    match target(api, d, t) {
        Ok(current) => Ok(result(
            if current["rules"].as_array().is_some_and(|rows| {
                rows.iter()
                    .any(|r| r["slot"] == slot && r["enabled"] == (action != "pause"))
            }) {
                "succeeded"
            } else {
                "partial"
            },
            json!({"receipt":receipt,"rules":current["rules"],"target":current["target"]}),
        )),
        Err(_) => Ok(result(
            "partial",
            json!({"receipt":receipt,"message":"已提交，回读失败，请使用 patrol list"}),
        )),
    }
}
