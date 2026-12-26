//! Import one Codex session expression study from its authorized local originals.
use linggan_intelligence::{
    insights::{
        discovery::Viewer,
        research::{
            read,
            write::{self, Dependency, EvidenceCommand, Projection, RevisionCommand, SourceSpec},
        },
    },
    research_text::content_hash,
};
use linggan_storage_postgres::Database;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, path::Path};
use uuid::{Uuid, uuid};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const DOMAIN: Uuid = uuid!("00000000-0000-4000-8000-000000000002");
const PROFILE: Uuid = uuid!("dcfbd4a1-0a7e-46c4-8b2a-5abd7dc09aa2");
const WORK: Uuid = uuid!("4a568176-6b74-4914-ac6c-1e02a64e746e");
const DETAIL: Uuid = uuid!("1a299910-c279-4542-af8a-6cdc7083c484");
const OBJECT: Uuid = uuid!("82879c88-8575-4541-9a29-c81672af61f1");
const METHOD: &str = "codex-session.original-source-review.v1";
const LEGACY_METHOD: &str = "onsite-image-sequence.v1";
const TAG: &str = "P16:onsite-study-expression:v1";

const IMAGES: [(&str, &str, &str); 5] = [
    (
        "cover",
        "cover:1",
        "adbfd298fef354726a72473f7306c9584dab73629e168a955e07da82c48491a9",
    ),
    (
        "desk",
        "image:3",
        "eba75c04ad12c756dcbf8fba1b5c361d29acdf09e66ffd3a602fb3803058e447",
    ),
    (
        "notice",
        "image:4",
        "5ba9784ba2f77a615c111770f651b07043bf4f3f8655f7eb69d6be2d13f3767b",
    ),
    (
        "seats",
        "image:14",
        "183bd71fb7b86ea8319730fe05e941eacadadc65b6989a9b0e4c80480a7d7988",
    ),
    (
        "power",
        "image:16",
        "35a22e721051e58050aa70519e2b4a5582cde845c1d376d79c6d471937e50704",
    ),
];

const FRAGMENTS: [(&str, &str, &str, &[&str]); 4] = [
    (
        "reveal",
        "research_interpretation",
        "标题用附近、免费引出找自习地点的问题，封面随即给出可识别的门头。读者翻开就知道这篇说的是哪一类地方。",
        &["title", "cover"],
    ),
    (
        "show",
        "observed_fact",
        "第 3 张拍桌面、座位和插座，第 4 张拍门上的开放时间，第 14 张从远处交代桌位的布置，第 16 张补拍窗边的插排。几张照片各自回答一个到场前想核对的问题。",
        &["desk", "notice", "seats", "power"],
    ),
    (
        "transfer",
        "editorial_suggestion",
        "可以把图序借给作业通知稿。第一张让孩子认出自己从哪里打开清单，第二张让他找到今天要做的第一项，第三张展示老师发更正后在同一处怎么查最新版。",
        &["cover", "notice"],
    ),
    (
        "limits",
        "research_interpretation",
        "正文把开放时间限定在作者家附近这一处。照片能核对拍摄时的桌位、插排和告示。当天有没有空位、通常安不安静、其他地点是否同样开放，仍要分别查。",
        &["notice", "seats", "body"],
    ),
];

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let mode = std::env::args()
        .nth(1)
        .ok_or("expected --proof or --apply-local")?;
    let target = match mode.as_str() {
        "--proof" => "/proof",
        "--apply-local" => "/linggan_intelligence_dev",
        _ => return Err("expected --proof or --apply-local".into()),
    };
    let url = std::env::var("LINGGAN_LOCAL_DATABASE_URL")?;
    let local = url::Url::parse(&url).map_err(|_| "invalid local database")?;
    if local.scheme() != "postgresql"
        || local.host_str() != Some("127.0.0.1")
        || local.path() != target
        || local.query().is_some()
        || local.fragment().is_some()
    {
        return Err("database is outside the chosen local scope".into());
    }
    let actor = Uuid::parse_str(&std::env::var("P16_AUTHORIZING_ADMIN")?)?;
    let db = Database::connect(&url).await?;
    let viewer = Viewer {
        db: db.clone(),
        member: actor,
        members: None,
        domains: vec![DOMAIN],
        options: Vec::new(),
    };
    if read::brief(&viewer, PROFILE, None).await?["purpose"] != "expression" {
        return Err("the source profile is not readable in its expression domain".into());
    }

    let sources = checked_sources(&db).await?;
    let mut refs = BTreeMap::new();
    for (key, source) in sources {
        let action = write::register_evidence(
            &db,
            &EvidenceCommand {
                event_key: format!("{TAG}:source:{key}"),
                actor_ref: actor,
                source,
                semantic_digest: None,
                occurred_at: None,
            },
        )
        .await?;
        refs.insert(key, accepted(action)?);
    }

    let mut fragments = Vec::new();
    let mut dependencies = Vec::new();
    for (key, kind, text, sources) in FRAGMENTS {
        fragments.push(json!({"fragment_key":key,"claim_kind":kind,"text":text}));
        for source in sources {
            dependencies.push(Dependency {
                fragment_key: key.to_owned(),
                group_key: key.to_owned(),
                evidence_ref: Some(refs[source]),
                upstream_revision_ref: None,
                role: "expression".into(),
                use_kind: "expression".into(),
            });
        }
    }
    let revision = publish_projection(
        &db,
        actor,
        json!({"slot":"expression","fragments":fragments}),
        dependencies,
    )
    .await?;

    let brief = read::brief(&viewer, PROFILE, None).await?;
    let blocks = brief["blocks"]
        .as_array()
        .ok_or("expression blocks missing")?;
    let expression = blocks
        .iter()
        .find(|block| block["slot"] == "expression")
        .ok_or("expression block missing")?;
    if brief["purpose"] != "expression"
        || expression["revision_ref"] != json!(revision)
        || expression["state"] != "ready"
        || expression["fragments"].as_array().map(Vec::len) != Some(FRAGMENTS.len())
        || !brief["original_task"].is_null()
        || !brief["independent_tasks"].is_null()
        || blocks
            .iter()
            .any(|block| block["slot"] != "expression" && block["state"] != "not_run")
    {
        return Err("unexpected research projection".into());
    }
    let version = brief["brief_revision"]
        .as_str()
        .ok_or("missing brief revision")?;
    for evidence in refs.values() {
        let item = read::evidence(&viewer, PROFILE, *evidence, version).await?;
        if item["source_profile_ref"] != json!(PROFILE)
            || item["contribution"].as_array().is_none_or(|uses| {
                uses.is_empty() || uses.iter().any(|use_edge| use_edge["role"] != "expression")
            })
            || (item["image_location"].is_null() && item["text_location"].is_null())
        {
            return Err("expression evidence is not readable in the source profile".into());
        }
    }

    println!(
        "{}",
        json!({"profile":PROFILE,"revision":revision,"fragments":expression["fragments"],"verified_sources":refs.len()})
    );
    Ok(())
}

async fn publish_projection(
    db: &Database,
    actor: Uuid,
    payload: Value,
    mut dependencies: Vec<Dependency>,
) -> Result<Uuid> {
    let current: Option<(Uuid, String, String, String, Value)> = sqlx::query_as(
        "SELECT revision_ref,origin,method_version,state,payload FROM insights_research_revision
         WHERE object_ref=$1 ORDER BY revision DESC LIMIT 1",
    )
    .bind(OBJECT)
    .fetch_optional(db.pool())
    .await?;
    let previous_revision_ref =
        if let Some((revision, origin, method, state, saved_payload)) = current {
            let saved: sqlx::types::Json<Vec<Dependency>> = sqlx::query_scalar(
                "SELECT coalesce(jsonb_agg(jsonb_build_object(
                 'fragment_key',fragment_key,'group_key',group_key,'evidence_ref',evidence_ref,
                 'upstream_revision_ref',upstream_revision_ref,'role',role,'use_kind',use_kind
             )), '[]'::jsonb) FROM insights_research_dependency WHERE revision_ref=$1",
            )
            .bind(revision)
            .fetch_one(db.pool())
            .await?;
            let mut saved = saved.0;
            saved.sort();
            dependencies.sort();
            if state != "ready" || saved_payload != payload || saved != dependencies {
                return Err(
                    "the current expression study differs from the pinned source material".into(),
                );
            }
            match (origin.as_str(), method.as_str()) {
                ("imported", METHOD) => return Ok(revision),
                ("reviewed", LEGACY_METHOD) => Some(revision),
                _ => {
                    return Err(
                        "the current expression study has an unexpected origin or method".into(),
                    );
                }
            }
        } else {
            None
        };
    accepted(
        write::accept_revision(
            db,
            &RevisionCommand {
                event_key: format!("{TAG}:revision:codex-session"),
                actor_ref: actor,
                profile_ref: PROFILE,
                object_ref: OBJECT,
                kind: "block".into(),
                business_key: format!("{PROFILE}:expression"),
                previous_revision_ref,
                method_version: METHOD.into(),
                schema_version: "insights-research.block.v1".into(),
                state: "ready".into(),
                reason_code: None,
                payload,
                origin: "imported".into(),
                projection: Some(Projection {
                    slot: "expression".into(),
                    ordinal: 0,
                }),
                dependencies,
            },
        )
        .await?,
    )
}

async fn checked_sources(db: &Database) -> Result<BTreeMap<&'static str, SourceSpec>> {
    let (title, body): (String, String) = sqlx::query_as(
        "SELECT d.title,d.body_text FROM linggan_material_content_detail d
         JOIN insights_accepted_record a USING(package_ref,record_ordinal)
         WHERE d.content_public_ref=$1 AND d.material_ref=$2 AND d.title_state='KNOWN' AND d.body_state='KNOWN'",
    )
    .bind(WORK)
    .bind(DETAIL)
    .fetch_one(db.pool())
    .await?;

    let mut sources = BTreeMap::from([
        (
            "title",
            text_source(
                "title",
                &title,
                "最好的免费自习室其实就在你家楼下",
                "cb616ed56a491ec71f83a78a06f7a65d090acd7bfcadfd6d9f2fc97e1a145884",
            )?,
        ),
        (
            "body",
            text_source(
                "body",
                &body,
                "以我家附近的党群服务中心为例",
                "99d2c622589d0b0e1d1a25c7db7af4dc57c00d29308d1a363fec1cebd32396c7",
            )?,
        ),
    ]);
    let media_root = std::env::var("LINGGAN_LOCAL_MEDIA_ROOT")?;
    for (key, suffix, expected_hash) in IMAGES {
        let slot = format!("xhs:69315886000000001b02108a:{suffix}");
        let (materialization, storage_key): (Uuid, String) = sqlx::query_as(
            "SELECT i.materialization_ref,b.storage_key FROM insights_image i
             JOIN linggan_media_blob b ON b.sha256=i.blob_sha256
             WHERE i.content_public_ref=$1 AND i.slot_key=$2 AND i.blob_sha256=$3",
        )
        .bind(WORK)
        .bind(&slot)
        .bind(expected_hash)
        .fetch_one(db.pool())
        .await?;
        let bytes = std::fs::read(Path::new(&media_root).join(storage_key))?;
        let digest: String = Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        if digest != expected_hash {
            return Err(format!("local original does not match the reviewed image: {key}").into());
        }
        sources.insert(
            key,
            SourceSpec {
                source_domain_ref: DOMAIN,
                content_public_ref: WORK,
                kind: "image".into(),
                stable_key: slot,
                source_ref: materialization,
                source_version: write::observation_version("image", materialization, expected_hash),
                raw_digest: expected_hash.to_owned(),
                locator: json!({"region":null,"require_readable":true}),
            },
        );
    }
    Ok(sources)
}

fn text_source(kind: &str, text: &str, exact: &str, expected_hash: &str) -> Result<SourceSpec> {
    if content_hash(text) != expected_hash {
        return Err(format!("reviewed original text changed: {kind}").into());
    }
    let [(start, _)] = text.match_indices(exact).collect::<Vec<_>>()[..] else {
        return Err(format!("original text has no unique locator: {kind}").into());
    };
    let start = text[..start].chars().count();
    Ok(SourceSpec {
        source_domain_ref: DOMAIN,
        content_public_ref: WORK,
        kind: kind.into(),
        stable_key: kind.into(),
        source_ref: DETAIL,
        source_version: write::observation_version(kind, DETAIL, expected_hash),
        raw_digest: expected_hash.to_owned(),
        locator: json!({"start":start,"end":start+exact.chars().count(),"quote_digest":content_hash(exact)}),
    })
}

fn accepted(outcome: write::WriteOutcome) -> Result<Uuid> {
    match outcome {
        write::WriteOutcome::Accepted(id)
        | write::WriteOutcome::Unchanged(id)
        | write::WriteOutcome::Duplicate(Some(id)) => Ok(id),
        other => Err(format!("expression ledger refused a write: {other:?}").into()),
    }
}
