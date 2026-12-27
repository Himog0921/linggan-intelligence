//! Accepted synthetic capture observations read through the production research projection.
#[allow(dead_code)]
#[path = "../../evidence/tests/support/material_fixture.rs"]
mod fixture;

use linggan_intelligence::{
    insights::{
        advance,
        discovery::Viewer,
        research::{
            read::{self, ReadError},
            write::{
                self, Dependency, EvidenceCommand, PolicyCommand, Projection, RevisionCommand,
                SourceChange, SourceChangeKind, SourceSpec, WriteOutcome,
            },
        },
    },
    research_text::content_hash,
};
use linggan_storage_postgres::Database;
use serde_json::{Value, json};
use uuid::Uuid;

const NOTE: &str = "synthetic-source-check";
const BODY: &str = "前🙂他先停了。\n后来他先停了。";
const SLOT: &str = "xhs:synthetic-source-check:image:1";

struct Proof {
    db: Database,
    viewer: Viewer,
    work: Uuid,
    profile: Uuid,
    domain: Uuid,
}

impl Proof {
    async fn new() -> Self {
        let db =
            fixture::proof_database(&format!("research_read_{}", Uuid::new_v4().simple())).await;
        let actor: Uuid = sqlx::query_scalar("INSERT INTO linggan_ops_member(member_ref,email_normalized,display_name,role,state,password_hash,activated_at)
            VALUES(gen_random_uuid(),'reader@example.invalid','验证成员','admin','active','fixture',scope_001_now()) RETURNING member_ref")
            .fetch_one(db.pool()).await.unwrap();
        let domain: Uuid = sqlx::query_scalar(
            "INSERT INTO observation_domain(domain_ref,name,status)
            VALUES(gen_random_uuid(),'来源复验（合成）','active') RETURNING domain_ref",
        )
        .fetch_one(db.pool())
        .await
        .unwrap();
        advance(&db, None).await.unwrap();
        fixture::submit_package_at(&db,"discovery_search",json!({"query":"合成发现"}),
            json!({"kind":"discovery_card","resultPosition":1,"sourceObject":{"platform":"xhs","type":"content","externalId":NOTE},
                   "payload":{"title":BODY,"likes":40}}),"2026-08-28T09:00:00Z").await;
        detail(&db, BODY, "2026-08-28T10:00:00Z").await;
        let work = sqlx::query_scalar("INSERT INTO linggan_material_domain_usage(usage_ref,content_public_ref,domain_ref,role,use_kind,basis_kind,package_ref)
            SELECT gen_random_uuid(),public_ref,$1,'primary','domain_research','legacy_domain_migration',first_package_ref
            FROM linggan_material_content WHERE content_external_id=$2 RETURNING content_public_ref")
            .bind(domain).bind(NOTE).fetch_one(db.pool()).await.unwrap();
        accepted(
            write::record_policy(
                &db,
                &PolicyCommand {
                    event_key: "source-test-policy".into(),
                    domain_ref: domain,
                    actor_ref: actor,
                    previous_policy_ref: None,
                    purpose: "operating".into(),
                    read_enabled: true,
                    dispatch_enabled: false,
                    reason: "合成来源复验".into(),
                },
            )
            .await
            .unwrap(),
        );
        advance(&db, None).await.unwrap();
        let profile = sqlx::query_scalar(
            "SELECT profile_ref FROM insights_note_semantic_profile
            WHERE domain_ref=$1 AND subject_ref=$2 AND visible",
        )
        .bind(domain)
        .bind(work)
        .fetch_one(db.pool())
        .await
        .unwrap();
        let viewer = Viewer::new(db.clone(), actor, None).await.unwrap();
        Self {
            db,
            viewer,
            work,
            profile,
            domain,
        }
    }

    async fn source(&self, kind: &str, key: &str, raw: &str, locator: Value) -> SourceSpec {
        let query = match kind {
            "title" => {
                "SELECT material_ref FROM linggan_material_discovery_finding WHERE content_public_ref=$1 AND $2='title' ORDER BY created_at LIMIT 1"
            }
            "body" => {
                "SELECT material_ref FROM linggan_material_content_detail WHERE content_public_ref=$1 AND $2='body' ORDER BY created_at LIMIT 1"
            }
            "comment" => {
                "SELECT material_ref FROM linggan_material_comment WHERE content_public_ref=$1 AND comment_external_id=$2 ORDER BY created_at LIMIT 1"
            }
            _ => panic!("unsupported text source"),
        };
        let reference = sqlx::query_scalar(query)
            .bind(self.work)
            .bind(key)
            .fetch_one(self.db.pool())
            .await
            .unwrap();
        self.spec(kind, key, reference, content_hash(raw), locator)
    }

    fn spec(
        &self,
        kind: &str,
        key: &str,
        source_ref: Uuid,
        raw_digest: String,
        locator: Value,
    ) -> SourceSpec {
        SourceSpec {
            source_domain_ref: self.domain,
            content_public_ref: self.work,
            kind: kind.into(),
            stable_key: key.into(),
            source_ref,
            source_version: write::observation_version(kind, source_ref, &raw_digest),
            raw_digest,
            locator,
        }
    }

    async fn evidence(&self, source: SourceSpec) -> WriteOutcome {
        write::register_evidence(
            &self.db,
            &EvidenceCommand {
                source,
                actor_ref: self.viewer.member,
                event_key: Uuid::new_v4().to_string(),
                semantic_digest: None,
                occurred_at: None,
            },
        )
        .await
        .unwrap()
    }

    async fn block(&self, slot: &str, evidence: &[(&str, Uuid)]) {
        let fragments: Vec<_> = evidence.iter().map(|(key, _)| json!({
            "fragment_key":key,"claim_kind":"observed_fact","text":format!("可核准的合成陈述 {key}"),
        })).collect();
        accepted(
            write::accept_revision(
                &self.db,
                &RevisionCommand {
                    event_key: format!("block:{slot}"),
                    actor_ref: self.viewer.member,
                    profile_ref: self.profile,
                    object_ref: Uuid::new_v4(),
                    kind: "block".into(),
                    business_key: format!("{}:{slot}", self.profile),
                    previous_revision_ref: None,
                    method_version: "r2.1".into(),
                    schema_version: "insights.research.v1".into(),
                    state: "ready".into(),
                    reason_code: None,
                    payload: json!({"slot":slot,"fragments":fragments}),
                    origin: "imported".into(),
                    projection: Some(Projection {
                        slot: slot.into(),
                        ordinal: 0,
                    }),
                    dependencies: evidence
                        .iter()
                        .map(|(key, id)| Dependency {
                            fragment_key: (*key).into(),
                            group_key: "required".into(),
                            evidence_ref: Some(*id),
                            upstream_revision_ref: None,
                            role: "support".into(),
                            use_kind: "fact".into(),
                        })
                        .collect(),
                },
            )
            .await
            .unwrap(),
        );
    }

    async fn brief(&self) -> Value {
        read::brief(&self.viewer, self.profile, None).await.unwrap()
    }

    async fn read(&self, summary: &Value, evidence: Uuid) -> Result<Value, ReadError> {
        read::evidence(
            &self.viewer,
            self.profile,
            evidence,
            summary["brief_revision"].as_str().unwrap(),
        )
        .await
    }

    async fn comment(
        &self,
        id: &str,
        raw: &str,
        speaker: Option<&str>,
        root: Option<&str>,
        explicit: bool,
    ) {
        let mut payload = json!({"noteId":NOTE,"commentId":id,"text":raw,"authorName":"同名家长"});
        if let Some(speaker) = speaker {
            payload["authorId"] = json!(speaker);
        }
        if let Some(root) = root {
            payload["rootCommentId"] = json!(root);
            if explicit {
                payload["replyToCommentId"] = json!(root);
                payload["replyTargetSource"] = json!("platform_comment_id");
            } else {
                payload["parentCommentId"] = json!(root);
            }
        }
        fixture::submit_package_at(&self.db, if root.is_some() {"replies"} else {"comments"},json!({"contentExternalId":NOTE}),
            json!({"kind":if root.is_some(){"reply"}else{"comment"},"sourceObject":{"platform":"xhs","type":"content","externalId":NOTE},"payload":payload}),
            "2026-08-28T11:00:00Z").await;
    }

    async fn image(
        &self,
        tag: &str,
        role: &str,
        position: i32,
        admitted: bool,
    ) -> Option<(Uuid, String)> {
        let observation = Uuid::new_v4();
        let uri = format!("https://media.example/{tag}.jpg");
        let slot_key = format!("xhs:{NOTE}:{role}:{position}");
        let mut slot = json!({"role":role,"ordinal":position});
        if role == "image" {
            slot["displayOrdinal"] = json!(position);
            slot["displayOrderBasis"] = json!("platform_explicit");
        }
        let target = json!({"contentExternalId":NOTE});
        fixture::submit_custom_package(&self.db, "xhs", &["media_slots"], target.clone(), "media_slots", "xhs",
            json!({"target":{"contentExternalId":NOTE,"imageInventory":{"state":"complete","source":"platform_image_list","expectedPages":position}},
              "layers":[fixture::coverage_layer("media_slots",1)]}),
            vec![json!({"kind":"media_slot","slotKey":slot_key,"observationRef":observation,"slot":slot,
             "observation":{"externalUri":uri,"candidateUris":[uri],"observedAt":"2026-10-14T00:00:00Z"},
             "sourceObject":{"platform":"xhs","type":"content","externalId":NOTE}})]).await;
        if !admitted {
            return None;
        }
        let sha = content_hash(tag);
        linggan_evidence::admit_media_blob(
            &self.db,
            observation,
            &sha,
            "image/jpeg",
            12,
            &format!("blobs/{sha}.jpg"),
        )
        .await
        .unwrap();
        let image: Uuid = sqlx::query_scalar("SELECT m.materialization_ref FROM linggan_media_download_attempt a
            JOIN linggan_media_materialization m USING(download_attempt_ref) WHERE a.media_observation_ref=$1")
            .bind(observation).fetch_one(self.db.pool()).await.unwrap();
        Some((image, sha))
    }
}

fn accepted(outcome: WriteOutcome) -> Uuid {
    match outcome {
        WriteOutcome::Accepted(reference) => reference,
        other => panic!("synthetic outcome {other:?}"),
    }
}

fn locator(start: usize, end: usize, exact: &str) -> Value {
    json!({"start":start,"end":end,"quote_digest":content_hash(exact)})
}

async fn detail(db: &Database, body: &str, time: &str) {
    fixture::submit_package_at(db, "content_detail", json!({"contentExternalId":NOTE}),
        json!({"kind":"content_detail","sourceObject":{"platform":"xhs","type":"content","externalId":NOTE},
               "payload":{"bodyText":body,"authorId":"known-synthetic-author","likes":42}}),time).await;
}

#[tokio::test]
#[ignore = "owned isolated PostgreSQL"]
async fn fallback_title_and_body_verify_exact_unicode_occurrence_and_observation() {
    let proof = Proof::new().await;
    let title_loc = json!({"start":3,"end":5,"quote_digest":content_hash("先停"),"source_table":"discovery_finding"});
    let title_source = proof.source("title", "title", BODY, title_loc).await;
    let title = accepted(proof.evidence(title_source.clone()).await);
    let body_source = proof
        .source("body", "body", BODY, locator(11, 13, "先停"))
        .await;
    let body = accepted(proof.evidence(body_source.clone()).await);
    for incorrect in [locator(11, 99, "先停"), locator(11, 13, "先走")] {
        let invalid = SourceSpec {
            locator: incorrect,
            ..body_source.clone()
        };
        assert!(matches!(
            proof.evidence(invalid).await,
            WriteOutcome::Rejected(_)
        ));
    }
    let wrong_kind = proof.spec(
        "body",
        "body",
        title_source.source_ref,
        title_source.raw_digest,
        locator(3, 5, "先停"),
    );
    assert!(matches!(
        proof.evidence(wrong_kind).await,
        WriteOutcome::Rejected(_)
    ));
    proof
        .block("construction", &[("title", title), ("body", body)])
        .await;
    let summary = proof.brief().await;
    let quoted_title = proof.read(&summary, title).await.unwrap();
    let quoted_body = proof.read(&summary, body).await.unwrap();
    assert_eq!(quoted_title["text_location"]["start"], 3);
    assert_eq!(quoted_title["text_location"]["before"], "前🙂他");
    assert_eq!(quoted_body["text_location"]["start"], 11);
    assert_eq!(quoted_body["text_location"]["quote"], "先停");
    assert!(
        quoted_body["text_location"]["before"]
            .as_str()
            .unwrap()
            .contains('\n')
    );
    assert!(
        quoted_title["observed_at"]
            .as_str()
            .unwrap()
            .starts_with("2026-08-28T09:00:00")
    );
    detail(&proof.db, BODY, "2026-08-28T12:00:00Z").await;
    assert_eq!(
        proof.brief().await["brief_revision"],
        summary["brief_revision"]
    );
    detail(
        &proof.db,
        "正文已经改过，不是原观测的发言。",
        "2026-08-28T13:00:00Z",
    )
    .await;
    let changed = proof.brief().await;
    assert_ne!(changed["brief_revision"], summary["brief_revision"]);
    assert!(matches!(
        proof.read(&summary, body).await,
        Err(ReadError::NotVisible)
    ));
    assert!(matches!(
        proof.read(&summary, title).await,
        Err(ReadError::VersionChanged)
    ));
    assert!(proof.read(&changed, title).await.is_ok());

    let recheck = write::recheck_source(
        &proof.db,
        &SourceChange {
            event_key: "verify-changed-body".into(),
            actor_ref: proof.viewer.member,
            domain_ref: proof.domain,
            content_public_ref: proof.work,
            stable_key: Some("body".into()),
            evidence_ref: Some(body),
            source_version: Some(body_source.source_version),
            kind: SourceChangeKind::Inspect,
        },
    )
    .await
    .unwrap();
    assert_eq!(recheck.pending.len(), 1);
    let rechecked = proof.brief().await;
    let delta = &rechecked["changes"][0];
    assert_eq!(delta["kind"], "withdraw");
    assert_eq!(delta["before"], Value::Null);
    assert_eq!(delta["affected_fragment_keys"], json!([]));
    assert_eq!(delta["kept"], json!(["可核准的合成陈述 title"]));
    assert!(!delta.to_string().contains("可核准的合成陈述 body"));
    assert!(proof.read(&rechecked, title).await.is_ok());
}

#[tokio::test]
#[ignore = "owned isolated PostgreSQL"]
async fn confirmed_target_name_collision_anonymous_and_thread_restriction() {
    let proof = Proof::new().await;
    let base = "我留了两份原作业，从错字看出具体卡点。";
    let direct_text = "我重新看了另一份堂上作业，列了三个例子。";
    let thread_text = "我给孩子保存了这周的草稿用来对照。";
    let anonymous_text = "我找到了第二天记录逗号用法的练习。";
    proof
        .comment("root", base, Some("reader-a"), None, false)
        .await;
    proof
        .comment("direct", direct_text, Some("reader-b"), Some("root"), true)
        .await;
    proof
        .comment("thread", thread_text, Some("reader-a"), Some("root"), false)
        .await;
    proof
        .comment("anonymous", anonymous_text, None, None, false)
        .await;
    let mut ids = Vec::new();
    for (name, raw) in [
        ("direct", direct_text),
        ("thread", thread_text),
        ("anonymous", anonymous_text),
    ] {
        let s = proof
            .source("comment", name, raw, locator(0, raw.chars().count(), raw))
            .await;
        ids.push((name, accepted(proof.evidence(s).await)));
    }
    proof.block("readers", &ids).await;
    let summary = proof.brief().await;
    assert_eq!(
        proof.read(&summary, ids[0].1).await.unwrap()["context"],
        json!({"state":"direct","speaker_relation":"different","event_relation":"unknown"})
    );
    assert_eq!(
        proof.read(&summary, ids[1].1).await.unwrap()["context"]["state"],
        "thread_only"
    );
    assert_eq!(
        proof.read(&summary, ids[2].1).await.unwrap()["context"]["speaker_relation"],
        "unknown"
    );
    sqlx::query("INSERT INTO linggan_material_comment_restriction(content_public_ref,comment_external_id,reason)
        VALUES($1,'root','合成父评撤证')")
        .bind(proof.work).execute(proof.db.pool()).await.unwrap();
    let changed = proof.brief().await;
    assert_eq!(changed["blocks"][2]["state"], "partial");
    assert!(matches!(
        proof.read(&summary, ids[0].1).await,
        Err(ReadError::NotVisible)
    ));
    assert!(matches!(
        proof.read(&summary, ids[1].1).await,
        Err(ReadError::NotVisible)
    ));
    assert!(proof.read(&changed, ids[2].1).await.is_ok());
}

#[tokio::test]
#[ignore = "owned isolated PostgreSQL"]
async fn image_replacement_and_missing_replica_keep_body_available() {
    let proof = Proof::new().await;
    let (first_ref, first_digest) = proof.image("first", "image", 1, true).await.unwrap();
    let (cover_ref, cover_digest) = proof.image("cover", "cover", 1, true).await.unwrap();
    let cover = accepted(
        proof
            .evidence(proof.spec(
                "image",
                &format!("xhs:{NOTE}:cover:1"),
                cover_ref,
                cover_digest,
                json!({"region":null}),
            ))
            .await,
    );
    let bad = proof.spec(
        "image",
        SLOT,
        first_ref,
        first_digest.clone(),
        json!({"region":{"x":0.9,"y":0.1,"width":0.5,"height":0.2}}),
    );
    assert!(matches!(
        proof.evidence(bad).await,
        WriteOutcome::Rejected(_)
    ));
    let region = json!({"x":0.25,"y":0.25,"width":0.5,"height":0.5});
    let first = accepted(
        proof
            .evidence(proof.spec(
                "image",
                SLOT,
                first_ref,
                first_digest.clone(),
                json!({"region":region}),
            ))
            .await,
    );
    let body = accepted(
        proof
            .evidence(
                proof
                    .source("body", "body", BODY, locator(3, 5, "先停"))
                    .await,
            )
            .await,
    );
    proof
        .block(
            "expression",
            &[("image", first), ("body", body), ("cover", cover)],
        )
        .await;
    let summary = proof.brief().await;
    let image = proof.read(&summary, first).await.unwrap();
    assert_eq!(
        image["image_location"]["materialization_ref"],
        json!(first_ref)
    );
    assert_eq!(image["image_location"]["position"], 1);
    assert_eq!(image["image_location"]["region"], region);
    let cover = proof.read(&summary, cover).await.unwrap();
    assert_eq!(
        cover["image_location"]["materialization_ref"],
        json!(cover_ref)
    );
    assert_eq!(cover["image_location"]["position"], 1);
    proof.image("replacement-pending", "image", 1, false).await;
    let changed = proof.brief().await;
    assert_eq!(changed["blocks"][3]["state"], "partial");
    assert!(matches!(
        proof.read(&summary, first).await,
        Err(ReadError::NotVisible)
    ));
    assert!(proof.read(&changed, body).await.is_ok());
    let (latest_ref, latest_digest) = proof
        .image("replacement-ready", "image", 1, true)
        .await
        .unwrap();
    let latest = accepted(
        proof
            .evidence(proof.spec(
                "image",
                SLOT,
                latest_ref,
                latest_digest,
                json!({"region":null}),
            ))
            .await,
    );
    assert_ne!(latest, first);
    assert!(matches!(
        proof.read(&changed, latest).await,
        Err(ReadError::NotVisible)
    ));
    assert_reordered_image_uses_its_own_slot(&proof, &summary, first, first_digest, region).await;
}

async fn assert_reordered_image_uses_its_own_slot(
    proof: &Proof,
    summary: &Value,
    first: Uuid,
    first_digest: String,
    region: Value,
) {
    let (moved_ref, moved_digest) = proof.image("first", "image", 2, true).await.unwrap();
    assert_eq!(moved_digest, first_digest);
    let wrong_slot = proof.spec(
        "image",
        SLOT,
        moved_ref,
        moved_digest.clone(),
        json!({"region":null}),
    );
    assert!(matches!(
        proof.evidence(wrong_slot).await,
        WriteOutcome::Rejected(_)
    ));
    let moved = accepted(
        proof
            .evidence(proof.spec(
                "image",
                &format!("xhs:{NOTE}:image:2"),
                moved_ref,
                moved_digest,
                json!({"region":region}),
            ))
            .await,
    );
    assert_ne!(moved, first);
    assert!(matches!(
        proof.read(summary, first).await,
        Err(ReadError::NotVisible)
    ));
}

fn grounded_revision(
    proof: &Proof,
    kind: &str,
    object: Uuid,
    payload: Value,
    projection: Option<Projection>,
    dependencies: Vec<Dependency>,
) -> RevisionCommand {
    RevisionCommand {
        event_key: kind.into(),
        actor_ref: proof.viewer.member,
        profile_ref: proof.profile,
        object_ref: object,
        kind: kind.into(),
        business_key: format!("synthetic:{kind}:{object}"),
        previous_revision_ref: None,
        method_version: "r2.1".into(),
        schema_version: "insights.research.v1".into(),
        state: "ready".into(),
        reason_code: None,
        payload,
        origin: if kind == "judgment" {
            "reviewed"
        } else {
            "imported"
        }
        .into(),
        projection,
        dependencies,
    }
}

async fn seed_grounded_proposal_and_judgment(proof: &Proof, title: Uuid, body: Uuid) {
    let task = Uuid::new_v4();
    let pointer = |slot: &str| {
        Some(Projection {
            slot: slot.into(),
            ordinal: 0,
        })
    };
    let edge = |fragment: &str, reference| Dependency {
        fragment_key: fragment.into(),
        group_key: "required".into(),
        evidence_ref: Some(reference),
        upstream_revision_ref: None,
        role: "support".into(),
        use_kind: "fact".into(),
    };
    let fragment =
        |key, text| json!({"fragment_key":key,"claim_kind":"editorial_suggestion","text":text});
    let command = grounded_revision(
        proof,
        "task",
        task,
        json!({
            "origin":"independent","reader":"家长","scene":"复查作业","decision":"先核对哪一步？",
            "answer_scope":"复查这一次","disposition":"propose","reason":"两个位置都能找到停顿。",
            "fragments":[]
        }),
        pointer("task"),
        vec![edge("task", title)],
    );
    accepted(write::accept_revision(&proof.db, &command).await.unwrap());
    let material = grounded_revision(
        proof,
        "material",
        Uuid::new_v4(),
        json!({
            "material_kind":"quote","statement":"标题中的合成例","relation_state":"unknown",
            "fragments":[fragment("material-example","标题中的合成例")]
        }),
        None,
        vec![
            edge("material-example", title),
            Dependency {
                role: "counter".into(),
                ..edge("material-example", body)
            },
        ],
    );
    let material = accepted(write::accept_revision(&proof.db, &material).await.unwrap());
    let command = grounded_revision(
        proof,
        "proposal",
        Uuid::new_v4(),
        json!({
            "task_ref":task,"angle":"核对停顿","title":"未核对的标题不能呈现","title_fragment_key":"headline",
            "fragment_keys":["point"],"method_version":"r2.1","fragments":[fragment("headline","从哪里停下来？"),fragment("point","留好第二次停下来的作业。")]
        }),
        None,
        vec![
            edge("headline", title),
            edge("point", body),
            Dependency {
                group_key: "material".into(),
                upstream_revision_ref: Some(material),
                evidence_ref: None,
                ..edge("headline", title)
            },
        ],
    );
    accepted(write::accept_revision(&proof.db, &command).await.unwrap());
    let command = grounded_revision(
        proof,
        "judgment",
        Uuid::new_v4(),
        json!({
            "question":"观察停顿时刻是否能明确下一步？","claim":"留两次停顿的材料。","scope":{"conditions":"同一篇原文","sample_range":"合成例"},
            "unit":"一篇","as_of":"2026-08-28T13:00:00Z","reason":"合成复核","next_check":"比较下次的条件",
            "alternative":"只有一次停顿","counter_refs":[],"change_kind":"initial","affected_fragments":["finding"],
            "review_state":"confirmed","fragments":[fragment("finding","应该保留第二次的材料。")]
        }),
        pointer("judgment"),
        vec![edge("finding", body)],
    );
    accepted(write::accept_revision(&proof.db, &command).await.unwrap());
}

#[tokio::test]
#[ignore = "owned isolated PostgreSQL"]
async fn proposal_fields_and_standalone_judgment_use_only_grounded_fragments() {
    let proof = Proof::new().await;
    let title_source = proof
        .source("title","title",BODY,json!({"start":3,"end":5,"quote_digest":content_hash("先停"),"source_table":"discovery_finding"})).await;
    let title = accepted(proof.evidence(title_source).await);
    let body_source = proof
        .source("body", "body", BODY, locator(11, 13, "先停"))
        .await;
    let body = accepted(proof.evidence(body_source).await);
    seed_grounded_proposal_and_judgment(&proof, title, body).await;
    let initial = proof.brief().await;
    assert_eq!(initial["blocks"][0]["state"], "ready");
    assert_eq!(
        initial["blocks"][0]["fragments"][0]["text"],
        "应该保留第二次的材料。"
    );
    let proposal = &initial["independent_tasks"][0]["proposal"];
    assert_eq!(proposal["title"], "从哪里停下来？");
    assert_eq!(proposal["points"], json!(["留好第二次停下来的作业。"]));
    assert!(!initial.to_string().contains("未核对的标题"));
    let evidence = proof.read(&initial, body).await.unwrap();
    let headline_uses: Vec<_> = evidence["contribution"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["fragment_key"] == "headline")
        .collect();
    assert_eq!(
        headline_uses,
        vec![&json!({"fragment_key":"headline","role":"counter","use_label":"反例"})]
    );
    detail(
        &proof.db,
        "替换正文使这个点和判断不可核对。",
        "2026-08-28T13:00:00Z",
    )
    .await;
    let changed = proof.brief().await;
    assert_eq!(
        changed["independent_tasks"][0]["proposal"]["title"],
        "从哪里停下来？"
    );
    assert_eq!(
        changed["independent_tasks"][0]["proposal"]["points"],
        json!([])
    );
    assert!(
        changed["blocks"][0]["fragments"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(matches!(
        proof.read(&initial, body).await,
        Err(ReadError::NotVisible)
    ));
}
