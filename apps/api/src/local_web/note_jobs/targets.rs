use super::*;
use linggan_contracts::{TargetIdentity, TargetSource};
use linggan_evidence::{StoreOutcome, read_target, store_pending_target};
#[derive(Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Add {
    domain_ref: Uuid,
    creator: Option<String>,
    keyword: Option<String>,
    request_id: Uuid,
}
pub(super) async fn preview(
    State(s): State<LocalWebState>,
    h: HeaderMap,
    Json(i): Json<Add>,
) -> Reply {
    let (db, _) = access(&s, &h, Scope::Domain(i.domain_ref)).await?;
    apply(db, i, false).await
}
pub(super) async fn add(State(s): State<LocalWebState>, h: HeaderMap, Json(i): Json<Add>) -> Reply {
    let (db, actor) = access(&s, &h, Scope::Domain(i.domain_ref)).await?;
    let fingerprint = hex::encode(Sha256::digest(json!(i).to_string()));
    let key = i.request_id;
    if let Some((old,result))=sqlx::query_as::<_,(String,Value)>("SELECT fingerprint,result FROM linggan_target_add_receipt WHERE actor_ref=$1 AND request_id=$2").bind(actor).bind(key).fetch_optional(db.pool()).await.map_err(db_error)?{
        if old!=fingerprint{return Err(error("request_conflict"))}
        return Ok(Json(result))
    }
    let result = apply(db, i, true).await?;
    sqlx::query("INSERT INTO linggan_target_add_receipt(actor_ref,request_id,fingerprint,result) VALUES ($1,$2,$3,$4)")
    .bind(actor).bind(key).bind(fingerprint).bind(&result.0).execute(db.pool()).await.map_err(db_error)?;
    Ok(result)
}
pub(super) async fn author(
    db: &Database,
    d: Uuid,
    w: Uuid,
    key: Uuid,
    package: Option<Uuid>,
) -> Result<Value, sqlx::Error> {
    let author: Option<String> = sqlx::query_scalar(
        "SELECT a.author_external_id FROM linggan_material_content_author_at($1,scope_001_now()) a
         WHERE a.author_external_id IS NOT NULL AND ($2::uuid IS NULL OR EXISTS(
         SELECT 1 FROM linggan_material_content_detail d WHERE d.content_public_ref=$1
          AND d.package_ref=$2 AND d.author_external_id=a.author_external_id))",
    )
    .bind(w)
    .bind(package)
    .fetch_optional(db.pool())
    .await?;
    let Some(creator) = author else {
        return Ok(json!({"state":"blocked","code":"author_unconfirmed"}));
    };
    Ok(
        match apply(
            db,
            Add {
                domain_ref: d,
                creator: Some(creator),
                keyword: None,
                request_id: key,
            },
            true,
        )
        .await
        {
            Ok(v) => v.0,
            Err(_) => json!({"state":"blocked","code":"author_registration_unconfirmed"}),
        },
    )
}
async fn apply(db: &Database, i: Add, save: bool) -> Reply {
    let d = i.domain_ref;
    active(db, d).await?;
    let identity = match (&i.creator, &i.keyword) {
        (Some(raw), None) => {
            let id = if raw.starts_with("http") {
                let Some(url) = resolve(raw, save).await? else {
                    return Ok(Json(json!({"resolved":false,"kind":"creator"})));
                };
                xhs_profile_id(url.as_str())
            } else {
                super::super::creator_id_from(raw)
            };
            TargetIdentity::creator("xhs", &id.ok_or_else(|| error("creator_id_required"))?)
        }
        (None, Some(k)) if !k.contains("://") => TargetIdentity::keyword("xhs", k),
        _ => return Err(error("expected_creator_or_keyword")),
    }
    .map_err(|_| error("invalid_identity"))?;
    let current:Option<(Uuid,String,String,Option<String>)>=sqlx::query_as("SELECT t.target_ref,t.lifecycle_state,t.purpose_kind,a.role FROM collection_observation_target t LEFT JOIN observation_domain_target a ON a.target_ref=t.target_ref AND a.domain_ref=$3 WHERE t.platform='xhs' AND t.target_kind=$1 AND t.identity_key=$2").bind(identity.kind().as_str()).bind(identity.key()).bind(d).fetch_optional(db.pool()).await.map_err(db_error)?;
    let role = current.as_ref().and_then(|v| v.3.as_deref());
    let mut v = json!({"requestId":i.request_id,"domainRef":d,"kind":identity.kind().as_str(),"identity":identity.key(),"targetRef":current.as_ref().map(|r|r.0),"role":role.unwrap_or("primary"),"relationOutcome":if role.is_none(){"new"}else{"existing"},"monitoringChanged":false});
    if let Some((_, life, purpose, _)) = &current {
        v["lifecycle"] = json!(life);
        v["purpose"] = json!(purpose);
        if save && (life == "dismissed" || purpose != "long_term") {
            return Err(error("target_requires_review"));
        }
    }
    if !save {
        return Ok(Json(v));
    }
    let (t, outcome) = store_pending_target(
        db,
        &identity,
        TargetSource::Manual,
        i.keyword.as_deref(),
        None,
        if role.is_none() { Some(d) } else { None },
    )
    .await
    .map_err(|_| error("target_save_unconfirmed"))?;
    let stored = read_target(db, t.target_ref)
        .await
        .map_err(|_| error("target_read_failed"))?
        .ok_or_else(|| error("target_read_failed"))?;
    let actual: String = sqlx::query_scalar(
        "SELECT role FROM observation_domain_target WHERE target_ref=$1 AND domain_ref=$2",
    )
    .bind(t.target_ref)
    .bind(d)
    .fetch_one(db.pool())
    .await
    .map_err(db_error)?;
    v["targetRef"] = json!(t.target_ref);
    v["role"] = json!(actual);
    v["lifecycle"] = json!(stored.lifecycle_state);
    v["state"] = json!("succeeded");
    v["monitoring"] = json!(stored.monitoring_enabled);
    v["targetOutcome"] = json!(if matches!(outcome, StoreOutcome::Stored) {
        "created"
    } else {
        "existing"
    });
    if role.is_none() {
        v["relationOutcome"] = json!("assigned")
    }
    Ok(Json(v))
}
