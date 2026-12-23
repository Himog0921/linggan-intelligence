use super::*;
use linggan_evidence::{collection_run, research_dossier};
use linggan_intelligence::ai_foundation::store::FoundationError;

struct Job {
    id: Uuid,
    domain: Uuid,
    run: Option<Uuid>,
    work: Option<Uuid>,
    command: Uuid,
    request: Option<Uuid>,
    input: Option<Value>,
    intent: Value,
    data: Value,
}
impl Job {
    fn gap(&mut self, code: &str) {
        if !self.data["gaps"].is_array() {
            self.data["gaps"] = json!([])
        }
        self.data["gaps"]
            .as_array_mut()
            .unwrap()
            .push(json!({"code":code}));
    }
    fn finish(&mut self) -> &'static str {
        if self.data["gaps"].as_array().is_some_and(|v| !v.is_empty()) {
            "partial"
        } else {
            self.data["stage"] = json!("done");
            "succeeded"
        }
    }
}
pub(in crate::local_web) async fn advance(db: &Database) -> Result<(), sqlx::Error> {
    let rows=sqlx::query("SELECT j.*,m.state='active' AND d.status='active' AND (
        m.role='admin' OR EXISTS (SELECT FROM linggan_cli_research g
        WHERE g.member_ref=j.actor_ref AND g.domain_ref=j.domain_ref AND g.revoked_at IS NULL)
        ) AS allowed FROM linggan_note_job j JOIN linggan_ops_member m ON m.member_ref=j.actor_ref JOIN observation_domain d USING(domain_ref) WHERE j.status IN ('accepted','waiting') ORDER BY j.updated_at LIMIT 12").fetch_all(db.pool()).await?;
    for row in rows {
        let mut j = Job {
            id: row.get("job_ref"),
            domain: row.get("domain_ref"),
            run: row.get("run_ref"),
            work: row.get("work_ref"),
            command: row.get("command_ref"),
            request: row.get("l1_request"),
            input: row.get("l1_input"),
            intent: row.get("intent"),
            data: row.get("progress"),
        };
        j.data["gaps"] = json!([]);
        let status = if !row.get::<bool, _>("allowed") {
            j.gap("inactive_domain_or_actor");
            "blocked"
        } else {
            match step(db, &mut j).await {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("单篇任务 {} 读取失败 {e}", j.id);
                    j.gap("job_read_unavailable");
                    "waiting"
                }
            }
        };
        sqlx::query("UPDATE linggan_note_job SET run_ref=$2,work_ref=$3,status=$4,intent=CASE WHEN $2::uuid IS NOT NULL OR intent->>'reuse'='true' THEN intent-'locator' ELSE intent END,progress=$5,l1_input=$6,l1_request=$7,updated_at=scope_001_now() WHERE job_ref=$1").bind(j.id).bind(j.run).bind(j.work).bind(status).bind(j.data).bind(j.input).bind(j.request).execute(db.pool()).await?;
    }
    Ok(())
}

async fn capture(db: &Database, j: &mut Job) -> Result<Option<&'static str>, sqlx::Error> {
    if j.intent["reuse"] == true {
        if j.intent["researchOnly"] != true {
            j.data["collection"] = json!({"state":"reused","comments":"not_requested"})
        }
        return Ok(None);
    }
    if j.data["collection"]["state"] == "succeeded" {
        return Ok(None);
    }
    j.data["stage"] = json!("collection");
    if !linggan_evidence::collection_governance_enabled()
        || linggan_evidence::selected_collection_run::configured()
    {
        j.gap("collection_execution_restricted");
        return Ok(Some("blocked"));
    }
    if j.run.is_none() {
        let key = j.intent["attempt"]
            .as_str()
            .and_then(|s| s.parse().ok())
            .unwrap_or(j.id);
        let locator = j.intent["noteId"]
            .as_str()
            .zip(j.intent["locator"].as_str());
        match collection_run::collect_note(db, key, j.domain, j.work, locator).await {
            Ok(r) => j.run = r["runRef"].as_str().and_then(|s| s.parse().ok()),
            Err(collection_run::RunError::Database(e)) => return Err(e),
            Err(e) => {
                j.data["collection"]["state"] = json!("blocked");
                j.gap(&e.to_string());
                return Ok(Some("blocked"));
            }
        }
    }
    let Some(run) = j.run else {
        j.gap("run_unconfirmed");
        return Ok(Some("unknown"));
    };
    match collection_run::note_delivery(db, run).await {
        Ok(v) => j.data["collection"] = v,
        Err(collection_run::RunError::Database(e)) => return Err(e),
        Err(_) => {
            j.gap("delivery_unconfirmed");
            return Ok(Some("unknown"));
        }
    }
    match j.data["collection"]["state"].as_str() {
        Some("waiting") => Ok(Some("waiting")),
        Some("succeeded") => {
            j.work = j.data["collection"]["workRef"]
                .as_str()
                .and_then(|w| w.parse().ok());
            Ok(None)
        }
        _ => {
            j.gap("collection_blocked");
            Ok(Some("blocked"))
        }
    }
}

async fn step(db: &Database, j: &mut Job) -> Result<&'static str, sqlx::Error> {
    if let Some(id) = j.intent["noteId"].as_str()
        && unavailable_note(db, id).await?
    {
        j.gap("research_source_unavailable");
        return Ok("blocked");
    }
    if let Some(status) = capture(db, j).await? {
        return Ok(status);
    }
    let Some(work) = j.work else {
        j.gap("work_unconfirmed");
        return Ok("unknown");
    };
    if !sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT FROM insights_research_usage WHERE domain_ref=$1 AND content_public_ref=$2)")
        .bind(j.domain).bind(work).fetch_one(db.pool()).await? {
        j.gap("research_source_unavailable");
        return Ok("blocked");
    }
    j.data["workRef"] = json!(work);
    if j.intent["addAuthor"] == true && j.data["target"]["state"] != "succeeded" {
        j.data["target"] = targets::author(
            db,
            j.domain,
            work,
            j.id,
            j.data["collection"]["packageRef"]
                .as_str()
                .and_then(|s| s.parse().ok()),
        )
        .await?;
        if j.data["target"]["state"] != "succeeded" {
            j.gap("author_unconfirmed")
        }
    }
    j.data["stage"] = json!("materials");
    let Some(dossier) = research_dossier::read(db, work).await? else {
        j.gap("dossier_missing");
        return Ok("blocked");
    };
    j.data["title"] = dossier.note["displayTitle"].clone();
    j.data["materialRevision"] = json!(dossier.material_revision);
    let images: Vec<_> = dossier
        .media_inventory
        .iter()
        .filter(|s| s["component"] == "image")
        .collect();
    let missing: Vec<_> = images
        .iter()
        .filter(|s| s["localReadable"] != true || !s["originalUrl"].is_string())
        .map(|s| s["slotKey"].clone())
        .collect();
    let pending:i64=sqlx::query_scalar("SELECT count(*) FROM linggan_media_acquisition_work a JOIN linggan_material_media_origin o USING(observation_ref) WHERE o.content_public_ref=$1 AND a.state IN ('pending','leased','retry_wait') AND ($2::uuid IS NULL OR EXISTS(SELECT 1 FROM collection_run_package p WHERE p.run_ref=$2 AND p.package_ref=o.package_ref))").bind(work).bind(j.run).fetch_one(db.pool()).await?;
    j.data["media"] = json!({"observedImages":images.len(),"readableImages":images.len()-missing.len(),"unavailableSlots":missing,"pending":pending});
    if pending > 0 && j.request.is_none() {
        return Ok("waiting");
    }
    if !missing.is_empty() {
        j.gap("image_coverage_partial")
    }
    if j.intent["l1"] != true {
        return Ok(j.finish());
    }
    j.data["stage"] = json!("l1");
    match research(db, j, work).await {
        Ok(status) => Ok(status),
        Err(FoundationError::Database(e)) => Err(e),
        Err(e) => {
            j.data["l1"]["state"] = json!("blocked");
            j.gap(&e.to_string());
            if let FoundationError::AdmissionDenied(reasons) = e {
                j.data["l1"]["reasons"] = json!(reasons)
            }
            Ok("blocked")
        }
    }
}

async fn research(db: &Database, j: &mut Job, w: Uuid) -> Result<&'static str, FoundationError> {
    if j.request.is_none() && j.input.is_none() {
        let latest = l1::latest(db, j.domain, w, None).await?;
        let a = &latest["analysis"];
        if a["state"] == "succeeded"
            && a["sourceChanged"] == false
            && a["result"]["card"]["core"].is_object()
        {
            j.request = a["requestRef"].as_str().and_then(|v| v.parse().ok());
            j.data["l1"]["reused"] = json!(true);
        } else {
            let p = l1::preview(db, j.domain, w).await?;
            j.data["readiness"] = p["materialReadiness"].clone();
            if p["canStart"] != true {
                j.data["l1"]["reasons"] = p["reasons"].clone();
                if p["materialReadiness"]["state"] == "preparing" {
                    j.data["stage"] = json!("transcription");
                    return Ok("waiting");
                }
                j.data["l1"]["state"] = json!("blocked");
                j.gap("l1_not_ready");
                return Ok("blocked");
            }
            let mut start = json!({"commandRef":j.command});
            for k in [
                "workRef",
                "domainRef",
                "knowledgeCutoff",
                "inputHash",
                "taskConfigRef",
                "taskRevision",
            ] {
                start[k] = p[k].clone()
            }
            j.input = Some(start);
            // Persist the exact command before submitting to the existing AI ledger.
            j.data["l1"] = json!({"state":"prepared","methodVersion":p["methodVersion"]});
            return Ok("waiting");
        }
    }
    if j.request.is_none() {
        let input =
            serde_json::from_value::<l1::Start>(j.input.clone().ok_or(FoundationError::Invalid)?)
                .map_err(|_| FoundationError::Invalid)?;
        let r = l1::start(db, &input).await?;
        j.request = Some(r.request_ref);
        j.data["l1"] = json!(r);
    }
    let view = l1::read_request(db, j.domain, w, None, j.request).await?;
    let a = &view["analysis"];
    j.data["l1"]["requestRef"] = json!(j.request);
    j.data["l1"]["state"] = json!("blocked");
    if a.is_null() || a["requestRef"] != json!(j.request) {
        j.gap("l1_request_not_readable");
        return Ok("blocked");
    }
    j.data["readiness"] = view["materialReadiness"].clone();
    for k in [
        "requestRef",
        "batchRef",
        "itemRef",
        "sourceChanged",
        "failureCode",
        "coreRevisionRef",
    ] {
        j.data["l1"][k] = a[k].clone()
    }
    if a["sourceChanged"] != false {
        j.gap("l1_source_changed");
        return Ok("blocked");
    }
    match a["state"].as_str() {
        Some("pending" | "running") => {
            j.data["l1"]["state"] = a["state"].clone();
            Ok("waiting")
        }
        Some("succeeded") if a["result"]["card"]["core"].is_object() => {
            j.data["l1"]["state"] = json!(if j.data["l1"]["reused"] == true {
                "reused"
            } else {
                "succeeded"
            });
            if !j.data["gaps"].as_array().is_none_or(|a| a.is_empty()) {
                j.data["stage"] = json!("supplement")
            }
            Ok(j.finish())
        }
        _ => {
            j.gap("l1_result_unavailable");
            Ok("blocked")
        }
    }
}
