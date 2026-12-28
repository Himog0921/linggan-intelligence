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
            writing_plans,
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
const VIDEO: &str = "xhs:synthetic-source-check:video:1";
const REPEATED: &str = "再停🙂\n一步。";
const TRANSCRIPT: &str = "先再停🙂\n一步。\n再来再停🙂\n一步。结束。";

struct Proof {
    db: Database,
    viewer: Viewer,
    work: Uuid,
    profile: Uuid,
    domain: Uuid,
}

impl Proof {
    async fn new() -> Self {
        Self::with_body(Some(BODY)).await
    }

    async fn with_body(body: Option<&str>) -> Self {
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
        if let Some(body) = body {
            detail(&db, body, "2026-08-28T10:00:00Z").await;
        } else {
            fixture::submit_package_at(&db, "content_detail", json!({"contentExternalId":NOTE}),
                json!({"kind":"content_detail","sourceObject":{"platform":"xhs","type":"content","externalId":NOTE},
                       "payload":{"type":"video","authorId":"known-synthetic-author","likes":42}}),
                "2026-08-28T10:00:00Z").await;
        }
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

async fn publish_transcript(proof: &Proof) -> (Uuid, Uuid, Uuid, Uuid) {
    use linggan_evidence::material_reading::{NewReading, Publication, publish_in};

    let observation = Uuid::new_v4();
    fixture::submit_custom_package(&proof.db, "xhs", &["media_slots"],
        json!({"contentExternalId":NOTE}), "media_slots", "xhs",
        json!({"target":{"contentExternalId":NOTE},"layers":[fixture::coverage_layer("media_slots",1)]}),
        vec![json!({"kind":"media_slot","slotKey":VIDEO,"observationRef":observation,
            "slot":{"role":"video","ordinal":1},
            "observation":{"externalUri":"https://media.example/synthetic.mp4",
              "candidateUris":["https://media.example/synthetic.mp4"],"observedAt":"2026-10-14T00:00:00Z"},
            "sourceObject":{"platform":"xhs","type":"content","externalId":NOTE}})]
    ).await;
    let blob = content_hash("synthetic transcript video");
    let media = linggan_evidence::admit_media_blob(
        &proof.db,
        observation,
        &blob,
        "video/mp4",
        12,
        &format!("blobs/{blob}.mp4"),
    )
    .await
    .unwrap();
    let mut tx = proof.db.pool().begin().await.unwrap();
    let job: Uuid = sqlx::query_scalar(
        "INSERT INTO linggan_media_processing_job(job_ref,blob_sha256,slot_key,processor_kind,processor_version,input_scope)
         VALUES(gen_random_uuid(),$1,$2,'asr','synthetic-asr.v1','full_blob') RETURNING job_ref",
    ).bind(&blob).bind(VIDEO).fetch_one(&mut *tx).await.unwrap();
    let derivative: Uuid = sqlx::query_scalar(
        "INSERT INTO linggan_media_derivative(derivative_ref,job_ref,derivative_kind,content_hash,byte_size,storage_key)
         VALUES(gen_random_uuid(),$1,'asr_text',$2,$3,'synthetic/insights-asr.txt') RETURNING derivative_ref",
    ).bind(job).bind(content_hash(TRANSCRIPT)).bind(TRANSCRIPT.len() as i64).fetch_one(&mut *tx).await.unwrap();
    let reading = publish_in(&mut tx, NewReading {
        content_public_ref: proof.work,
        unit_key: format!("audio:{VIDEO}"),
        kind: "audio".into(),
        slot_key: Some(VIDEO.into()),
        page: None,
        source_version: media.materialization_ref.to_string(),
        source_state: "present".into(),
        derivative_ref: Some(derivative),
        producer_ref: Some(job),
        generated_by: "asr".into(),
        rule_version: "synthetic-asr.v1".into(),
        blocks: vec![
            json!({"kind":"paragraph","text":"这里是开场。","speaker":"unconfirmed",
                   "time":{"startMs":1200,"endMs":3900}}),
            json!({"kind":"paragraph","text":TRANSCRIPT,"speaker":"unconfirmed"}),
        ],
        issues: vec![],
        source_location: json!({"materializationRef":media.materialization_ref,"blobSha256":blob}),
        publication: Publication::Automatic { expected_current: None },
    }).await.unwrap();
    assert!(reading.current);
    tx.commit().await.unwrap();
    (
        reading.reading_ref,
        reading.unit_ref,
        media.materialization_ref,
        derivative,
    )
}

#[tokio::test]
#[ignore = "owned isolated PostgreSQL"]
async fn transcript_without_body_preserves_exact_repeated_unicode_and_source_time() {
    let proof = Proof::with_body(None).await;
    sqlx::query("INSERT INTO insights_research_enabled_scope(domain_ref,policy_revision,enabled) VALUES($1,1,true)")
        .bind(proof.domain).execute(proof.db.pool()).await.unwrap();
    let (reading, unit, media, derivative) = publish_transcript(&proof).await;
    let selection_changes = "SELECT count(*) FROM insights_research_change WHERE profile_ref=$1 AND source_kind='material'";
    assert_eq!(
        sqlx::query_scalar::<_, i64>(selection_changes)
            .bind(proof.profile)
            .fetch_one(proof.db.pool())
            .await
            .unwrap(),
        1
    );
    let unacquired_body: bool = sqlx::query_scalar(
        "SELECT NOT EXISTS(SELECT FROM linggan_material_content_detail WHERE content_public_ref=$1 AND body_state='KNOWN')",
    ).bind(proof.work).fetch_one(proof.db.pool()).await.unwrap();
    assert!(unacquired_body);
    let (first, second, timed, second_spec) =
        verify_transcript_sources(&proof, reading, media).await;
    proof
        .block(
            "construction",
            &[("first", first), ("second", second), ("timed", timed)],
        )
        .await;
    let summary = proof.brief().await;
    let first_location = proof.read(&summary, first).await.unwrap()["text_location"].clone();
    let second_detail = proof.read(&summary, second).await.unwrap();
    assert_eq!(first_location["before"], "先");
    assert_eq!(first_location["quote"], REPEATED);
    assert_eq!(second_detail["kind"], "transcript");
    assert_eq!(second_detail["image_location"], Value::Null);
    assert_eq!(second_detail["context"], Value::Null);
    assert_eq!(second_detail["occurred_at"], Value::Null);
    assert_eq!(
        second_detail["text_location"],
        json!({
            "field":"transcript","start":11,"end":18,"before":format!("先{REPEATED}\n再来"),
            "quote":REPEATED,"after":"结束。","block_position":2,"time_start_ms":null,"time_end_ms":null
        })
    );
    let timed_location = proof.read(&summary, timed).await.unwrap()["text_location"].clone();
    assert_eq!(timed_location["block_position"], 1);
    assert_eq!(timed_location["time_start_ms"], 1200);
    assert_eq!(timed_location["time_end_ms"], 3900);

    verify_transcript_replacement(
        &proof,
        (reading, unit, media, derivative),
        (&summary, second, second_spec),
    )
    .await;
}

async fn verify_transcript_sources(
    proof: &Proof,
    reading: Uuid,
    media: Uuid,
) -> (Uuid, Uuid, Uuid, SourceSpec) {
    let block = format!("{}.{reading}.1", proof.work);
    let make_spec = |start, end| {
        let mut position = locator(start, end, REPEATED);
        position["block_ref"] = json!(block);
        proof.spec(
            "transcript",
            VIDEO,
            reading,
            content_hash(TRANSCRIPT),
            position,
        )
    };
    let first_spec = make_spec(1, 8);
    let second_spec = make_spec(11, 18);
    let first = accepted(proof.evidence(first_spec).await);
    let second = accepted(proof.evidence(second_spec.clone()).await);
    assert_ne!(first, second);
    let timed = accepted(
        proof
            .evidence(proof.spec(
                "transcript",
                VIDEO,
                reading,
                content_hash("这里是开场。"),
                json!({"start":0,"end":6,"quote_digest":content_hash("这里是开场。"),
               "block_ref":format!("{}.{reading}.0", proof.work)}),
            ))
            .await,
    );
    let mut wrong_block = second_spec.clone();
    wrong_block.locator["block_ref"] = json!(format!("{}.{reading}.0", proof.work));
    let mut fake_seconds = second_spec.clone();
    fake_seconds.locator["time_start_ms"] = json!(0);
    let mut wrong_version = second_spec.clone();
    wrong_version.source_version = "stale-transcript-version".into();
    let wrong_media_version = proof.spec(
        "transcript",
        VIDEO,
        media,
        content_hash(TRANSCRIPT),
        second_spec.locator.clone(),
    );
    for invalid in [
        make_spec(12, 18),
        wrong_block,
        fake_seconds,
        wrong_version,
        wrong_media_version,
    ] {
        assert!(matches!(
            proof.evidence(invalid).await,
            WriteOutcome::Rejected(_)
        ));
    }
    (first, second, timed, second_spec)
}

async fn verify_transcript_replacement(
    proof: &Proof,
    (reading, unit, media, derivative): (Uuid, Uuid, Uuid, Uuid),
    (summary, second, second_spec): (&Value, Uuid, SourceSpec),
) {
    let selection_changes = "SELECT count(*) FROM insights_research_change WHERE profile_ref=$1 AND source_kind='material'";
    let updated = linggan_evidence::material_reading::review_reading(
        &proof.db,
        unit,
        &linggan_evidence::material_reading::ReviewReadingRequest {
            command_ref: Uuid::new_v4(),
            expected_current_revision_ref: Some(reading),
            unit_ref: unit.to_string(),
            source_version: media.to_string(),
            action: "edit".into(),
            actor: "synthetic-reviewer".into(),
            reason: "合成转录修订复验".into(),
            verified: true,
            edited_blocks: Some(vec![json!({
                "kind":"paragraph","text":TRANSCRIPT,"speaker":"unconfirmed"
            })]),
            resolved_issue_keys: vec![],
        },
    )
    .await
    .unwrap();
    let replacement: Uuid = serde_json::from_value(updated["currentRevisionRef"].clone()).unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>(selection_changes)
            .bind(proof.profile)
            .fetch_one(proof.db.pool())
            .await
            .unwrap(),
        2
    );
    assert!(matches!(
        proof.read(summary, second).await,
        Err(ReadError::NotVisible)
    ));
    assert!(matches!(
        proof.evidence(second_spec.clone()).await,
        WriteOutcome::Rejected(_)
    ));
    let mut position = second_spec.locator;
    position["block_ref"] = json!(format!("{}.{replacement}.0", proof.work));
    let replacement = proof.spec(
        "transcript",
        VIDEO,
        replacement,
        content_hash(TRANSCRIPT),
        position,
    );
    let new_evidence = accepted(proof.evidence(replacement.clone()).await);
    assert_ne!(new_evidence, second);
    proof
        .block("expression", &[("replacement", new_evidence)])
        .await;
    let reviewed = proof.brief().await;
    assert!(proof.read(&reviewed, new_evidence).await.is_ok());

    sqlx::query(
        "INSERT INTO linggan_material_media_disposition_event(event_ref,derivative_ref,state,authority_ref,reason,effective_at)
         VALUES(gen_random_uuid(),$1,'WITHDRAWN_OR_RESTRICTED','synthetic-test','synthetic withdrawal',scope_001_now())",
    ).bind(derivative).execute(proof.db.pool()).await.unwrap();
    assert!(matches!(
        proof.read(&reviewed, new_evidence).await,
        Err(ReadError::NotVisible)
    ));
    assert!(matches!(
        proof.evidence(replacement).await,
        WriteOutcome::Rejected(_)
    ));
}

#[tokio::test]
#[ignore = "owned isolated PostgreSQL"]
async fn title_comment_image_and_permission_changes_only_recheck_affected_sources() {
    let proof = Proof::new().await;
    let title_spec = proof.source("title", "title", BODY, json!({
        "start":3,"end":5,"quote_digest":content_hash("先停"),"source_table":"discovery_finding"
    })).await;
    let title = accepted(proof.evidence(title_spec).await);

    let original_comment = "我们在饭后趁着还有精神先写了两道题。";
    proof
        .comment(
            "original-reader",
            original_comment,
            Some("known-reader"),
            None,
            false,
        )
        .await;
    let comment_spec = proof
        .source(
            "comment",
            "original-reader",
            original_comment,
            locator(0, original_comment.chars().count(), original_comment),
        )
        .await;
    let comment = accepted(proof.evidence(comment_spec).await);
    let (image_ref, image_hash) = proof
        .image("changing-cover", "cover", 1, true)
        .await
        .unwrap();
    let cover_slot = format!("xhs:{NOTE}:cover:1");
    let image = accepted(
        proof
            .evidence(proof.spec(
                "image",
                &cover_slot,
                image_ref,
                image_hash,
                json!({"region":null}),
            ))
            .await,
    );
    proof
        .block(
            "expression",
            &[("title", title), ("comment", comment), ("image", image)],
        )
        .await;
    let before = proof.brief().await;
    for reference in [title, comment, image] {
        assert!(proof.read(&before, reference).await.is_ok());
    }

    fixture::submit_package_at(&proof.db, "content_detail", json!({"contentExternalId":NOTE}),
        json!({"kind":"content_detail","sourceObject":{"platform":"xhs","type":"content","externalId":NOTE},
               "payload":{"title":"标题已经换过","bodyText":BODY,"authorId":"known-synthetic-author","likes":42}}),
        "2026-08-28T13:00:00Z").await;
    let edited = proof.brief().await;
    assert!(matches!(
        proof.read(&before, title).await,
        Err(ReadError::NotVisible)
    ));
    assert!(proof.read(&edited, comment).await.is_ok());
    assert!(proof.read(&edited, image).await.is_ok());

    proof
        .comment(
            "new-reader",
            "我们在睡觉前只来得及写一题。",
            Some("other-reader"),
            None,
            false,
        )
        .await;
    let supplemented = proof.brief().await;
    assert_eq!(supplemented["brief_revision"], edited["brief_revision"]);
    assert!(proof.read(&supplemented, comment).await.is_ok());
    assert!(proof.read(&supplemented, image).await.is_ok());

    sqlx::query(
        "INSERT INTO linggan_material_media_disposition_event(event_ref,slot_key,state,authority_ref,reason,effective_at)
         VALUES(gen_random_uuid(),$1,'WITHDRAWN_OR_RESTRICTED','synthetic-test','synthetic withdrawal',scope_001_now())",
    ).bind(cover_slot).execute(proof.db.pool()).await.unwrap();
    let image_withdrawn = proof.brief().await;
    assert!(matches!(
        proof.read(&supplemented, image).await,
        Err(ReadError::NotVisible)
    ));
    assert!(proof.read(&image_withdrawn, comment).await.is_ok());

    verify_source_policy_changes(&proof, (title, comment, image), &image_withdrawn).await;
}

async fn verify_source_policy_changes(
    proof: &Proof,
    (title, comment, image): (Uuid, Uuid, Uuid),
    image_withdrawn: &Value,
) {
    let mut policy_ref = sqlx::query_scalar(
        "SELECT policy_ref FROM insights_research_policy_revision WHERE domain_ref=$1 ORDER BY revision DESC LIMIT 1",
    ).bind(proof.domain).fetch_one(proof.db.pool()).await.unwrap();
    for (event, enabled) in [("proof-disable", false), ("proof-restore", true)] {
        policy_ref = accepted(
            write::record_policy(
                &proof.db,
                &PolicyCommand {
                    event_key: event.into(),
                    domain_ref: proof.domain,
                    actor_ref: proof.viewer.member,
                    previous_policy_ref: Some(policy_ref),
                    purpose: "operating".into(),
                    read_enabled: enabled,
                    dispatch_enabled: false,
                    reason: "合成权限变化复验".into(),
                },
            )
            .await
            .unwrap(),
        );
        let current = proof.brief().await;
        if enabled {
            assert!(proof.read(&current, comment).await.is_ok());
            for invalid in [title, image] {
                assert!(matches!(
                    proof.read(&current, invalid).await,
                    Err(ReadError::NotVisible)
                ));
            }
        } else {
            assert_eq!(current["availability"], "disabled");
            assert!(matches!(
                proof.read(image_withdrawn, comment).await,
                Err(ReadError::NotVisible)
            ));
        }
    }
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
async fn discovery_cover_requires_current_verified_bytes() {
    let proof = Proof::new().await;
    let submit_cover = |label: &str, observed: &'static str| {
        fixture::submit_package_at(
            &proof.db,
            "discovery_search",
            json!({"query":"封面发现"}),
            json!({"kind":"discovery_card","resultPosition":1,
                "sourceObject":{"platform":"xhs","type":"content","externalId":NOTE},
                "payload":{"title":BODY,"coverUrl":format!("https://sns-webpic-qc.xhscdn.com/{label}.webp")}}),
            observed,
        )
    };
    let package = submit_cover("first", "2026-08-28T11:00:00Z").await;
    let observation: Uuid = sqlx::query_scalar(
        "SELECT observation_ref FROM linggan_material_media_origin WHERE package_ref=$1 AND purpose='cover'",
    )
    .bind(package)
    .fetch_one(proof.db.pool())
    .await
    .unwrap();
    let digest = content_hash("synthetic discovery cover");
    let original = linggan_evidence::admit_media_blob(
        &proof.db,
        observation,
        &digest,
        "image/webp",
        25,
        "blobs/synthetic-discovery-cover.webp",
    )
    .await
    .unwrap();
    let cover = proof.spec(
        "image",
        &format!("xhs:{NOTE}:cover:1"),
        original.materialization_ref,
        digest,
        json!({"region":null}),
    );
    accepted(proof.evidence(cover.clone()).await);
    submit_cover("next", "2026-08-28T12:00:00Z").await;
    let dossier = linggan_evidence::research_dossier::read(&proof.db, proof.work)
        .await
        .unwrap()
        .unwrap();
    let gap = dossier
        .media_inventory
        .iter()
        .find(|value| value["purpose"] == "cover")
        .unwrap();
    assert_eq!(gap["sourceState"], "not_acquired");
    assert!(gap["page"].is_null());
    assert!(matches!(
        proof.evidence(cover).await,
        WriteOutcome::Rejected(_)
    ));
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
    assert!(cover["image_location"]["position"].is_null());
    assert_eq!(cover["image_location"]["purpose"], "cover");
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

#[path = "insights_research_read_postgres/expressions.rs"]
mod expressions;

async fn publish_writing_expressions(
    proof: &Proof,
    object: Uuid,
    previous: Option<Uuid>,
    parts: &[(&str, &str, &str, Uuid)],
) -> Uuid {
    let fragments: Vec<_> = parts
        .iter()
        .map(|(key, kind, action, _)| {
            json!({
                "fragment_key": key,
                "claim_kind": "editorial_suggestion",
                "text": action,
                "expression_asset": {
                    "asset_kind": kind,
                    "observation": "有可以核对的安排",
                    "operation": action,
                    "steps": [action],
                    "preserve": "保留准备和结果的关系",
                    "replace": "换成自己的材料",
                    "avoid_when": "没有相应材料时不套用。",
                    "when_to_use": "整理自己要写的段落时",
                    "method_ref": format!("method-{key}"),
                    "origin_kind": "local_projection",
                    "basis_findings": [],
                    "extractor_version": "synthetic-v1",
                    "slot_candidates": [if *kind == "title" { "title" } else { "body" }],
                    "use_scope": "expression",
                    "limitations": ["只借用安排。"],
                }
            })
        })
        .collect();
    accepted(
        write::accept_revision(
            &proof.db,
            &RevisionCommand {
                event_key: Uuid::new_v4().to_string(),
                actor_ref: proof.viewer.member,
                profile_ref: proof.profile,
                object_ref: object,
                kind: "block".into(),
                business_key: format!("{}:expression", proof.profile),
                previous_revision_ref: previous,
                method_version: "writing-expressions-fixture".into(),
                schema_version: "insights.research.v1".into(),
                state: "ready".into(),
                reason_code: None,
                payload: json!({"slot": "expression", "fragments": fragments}),
                origin: "imported".into(),
                projection: Some(Projection {
                    slot: "expression".into(),
                    ordinal: 0,
                }),
                dependencies: parts
                    .iter()
                    .map(|(key, _, _, evidence)| Dependency {
                        fragment_key: (*key).into(),
                        group_key: "direct".into(),
                        evidence_ref: Some(*evidence),
                        upstream_revision_ref: None,
                        role: "expression".into(),
                        use_kind: "expression".into(),
                    })
                    .collect(),
            },
        )
        .await
        .unwrap(),
    )
}

async fn create_writing(proof: &Proof, input: Value) -> Result<Value, ReadError> {
    writing_plans::create(&proof.viewer, serde_json::from_value(input).unwrap())
        .await
        .map(|result| serde_json::to_value(result).unwrap())
}

async fn get_writing(proof: &Proof, plan: Uuid) -> Value {
    serde_json::to_value(writing_plans::get(&proof.viewer, plan).await.unwrap()).unwrap()
}

async fn save_writing(proof: &Proof, plan: Uuid, input: Value) -> Result<Value, ReadError> {
    writing_plans::put(&proof.viewer, plan, serde_json::from_value(input).unwrap())
        .await
        .map(|result| serde_json::to_value(result).unwrap())
}

#[tokio::test]
#[ignore = "owned isolated PostgreSQL"]
async fn writing_expressions_keep_exact_history_and_restore_retained_hidden_text() {
    let proof = Proof::new().await;
    let (title, body) = seed_writing_expression_evidence(&proof).await;
    let object = Uuid::new_v4();
    let first = publish_writing_expressions(
        &proof,
        object,
        None,
        &[
            ("heading", "title", "先点明具体动作", title),
            ("structure", "structure", "依次说明准备和结果", body),
        ],
    )
    .await;
    let evaluation = proof.brief().await["evaluation_ref"].clone();
    let plan = Uuid::new_v4();
    let heading = Uuid::new_v4();
    let structure = Uuid::new_v4();
    let linked = Uuid::new_v4();
    let authored = Uuid::new_v4();
    let source =
        json!({"kind": "work", "profile_ref": proof.profile, "evaluation_ref": evaluation});
    let doc = json!({
        "materials": [
            {"id": heading, "source": source, "usage": "candidate",
             "slot": "title", "note": "旧标题备注"},
            {"id": structure, "source": source, "usage": "adopted",
             "slot": "body", "note": "结构备注"}
        ],
        "paragraphs": [
            {"id": linked, "material_id": structure, "text": "自己写的关联内容"},
            {"id": authored, "text": "独立创作"},
        ],
        "layout": {(heading.to_string()): {"x": 200.5, "y": -1}}
    });
    let pins = json!([
        {"material_id": heading, "revision_ref": first, "fragment_key": "heading"},
        {"material_id": structure, "revision_ref": first, "fragment_key": "structure"},
    ]);
    let create = json!({
        "plan_ref": plan, "domain_ref": proof.domain, "title": "原稿",
        "document": doc, "expression_pins": pins,
    });
    let added = create_writing(&proof, create.clone()).await.unwrap();
    assert_eq!(added["expression_pins"], pins);
    assert_eq!(added["sources"][0]["editorial_use"], "先点明具体动作");
    assert_eq!(
        added["sources"][0]["expression_asset"]["asset_kind"],
        "title"
    );
    assert_eq!(
        added["sources"][0]["evidence"][0]["evidence_ref"],
        json!(title)
    );
    assert_eq!(added["sources"][1]["editorial_use"], "依次说明准备和结果");
    assert_eq!(
        added["sources"][1]["evidence"][0]["evidence_ref"],
        json!(body)
    );

    let newer = publish_writing_expressions(
        &proof,
        object,
        Some(first),
        &[
            ("heading", "title", "先写动作发生的时机", title),
            ("structure", "structure", "按行动前后排列", body),
        ],
    )
    .await;
    let new_evaluation =
        verify_writing_expression_update(&proof, plan, doc, &pins, evaluation, newer).await;

    let mut forged = create.clone();
    forged["plan_ref"] = json!(Uuid::new_v4());
    forged["expression_pins"][0]["fragment_key"] = json!("forged-title");
    assert!(matches!(
        create_writing(&proof, forged).await,
        Err(ReadError::InvalidMaterialBinding { material_id, index: 0, field: "expression_pins" })
            if material_id == heading
    ));

    verify_withdrawn_writing_expression(
        &proof,
        plan,
        &pins,
        body,
        structure,
        newer,
        new_evaluation,
    )
    .await;
}

async fn seed_writing_expression_evidence(proof: &Proof) -> (Uuid, Uuid) {
    let title = accepted(
        proof
            .evidence(
                proof
                    .source(
                        "title",
                        "title",
                        BODY,
                        json!({
                            "start": 3, "end": 5, "quote_digest": content_hash("先停"),
                            "source_table": "discovery_finding"
                        }),
                    )
                    .await,
            )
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
    (title, body)
}

async fn verify_writing_expression_update(
    proof: &Proof,
    plan: Uuid,
    doc: Value,
    pins: &Value,
    evaluation: Value,
    newer: Uuid,
) -> Value {
    fixture::submit_package_at(&proof.db, "content_detail", json!({"contentExternalId":NOTE}),
        json!({"kind":"content_detail","sourceObject":{"platform":"xhs","type":"content","externalId":NOTE},
               "payload":{"bodyText":BODY,"authorId":"known-synthetic-author","likes":147}}),
        "2026-08-28T11:10:00Z").await;
    advance(&proof.db, None).await.unwrap();
    let new_evaluation = proof.brief().await["evaluation_ref"].clone();
    assert_ne!(new_evaluation, evaluation);
    let reloaded = get_writing(proof, plan).await;
    assert_eq!(
        reloaded["document"]["materials"][0]["source"]["evaluation_ref"],
        evaluation
    );
    assert_eq!(
        reloaded["sources"][0]["current_evaluation_ref"],
        new_evaluation
    );
    assert_eq!(reloaded["sources"][0]["editorial_use"], "先点明具体动作");
    assert_eq!(
        reloaded["sources"][0]["newer_expression_pin"]["revision_ref"],
        json!(newer)
    );
    assert_eq!(
        reloaded["sources"][0]["newer_editorial_use"],
        "先写动作发生的时机"
    );

    let old_save = save_writing(
        proof,
        plan,
        json!({
            "expected_revision": 1, "document": reloaded["document"], "title": "改过标题",
        }),
    )
    .await
    .unwrap();
    assert_eq!(old_save["expression_pins"], *pins);
    assert_eq!(old_save["revision"], 2);
    assert!(matches!(
        save_writing(
            proof,
            plan,
            json!({
                "expected_revision": 1, "document": doc, "title": "另一窗口",
            })
        )
        .await,
        Err(ReadError::WritingVersionChanged {
            current_revision: 2
        })
    ));
    new_evaluation
}

async fn verify_withdrawn_writing_expression(
    proof: &Proof,
    plan: Uuid,
    pins: &Value,
    body: Uuid,
    structure: Uuid,
    newer: Uuid,
    new_evaluation: Value,
) {
    sqlx::query(
        "INSERT INTO insights_research_event(event_key,event_kind,domain_ref,profile_ref,target_ref,reason_code)
         VALUES($1,'source_withdrawn',$2,$3,$4,'fixture_source_withdrawn')",
    ).bind(format!("writing-withdraw-{body}")).bind(proof.domain).bind(proof.profile).bind(body)
    .execute(proof.db.pool()).await.unwrap();
    let hidden = get_writing(proof, plan).await;
    assert_eq!(hidden["expression_pins"], *pins);
    assert_eq!(hidden["sources"][1]["state"], "unavailable");
    assert!(hidden["sources"][1].get("evidence").is_none());
    assert_eq!(hidden["document"]["materials"][1]["note"], Value::Null);
    assert_eq!(hidden["document"]["paragraphs"][0]["text"], "");
    assert_eq!(hidden["document"]["paragraphs"][1]["text"], "独立创作");

    let mut current_doc = hidden["document"].clone();
    current_doc["paragraphs"][1]["text"] = json!("改过的独立创作");
    let mut changed_pins = pins.clone();
    changed_pins[1]["fragment_key"] = json!("heading");
    changed_pins[1]["revision_ref"] = json!(newer);
    let mut laundering = current_doc.clone();
    laundering["paragraphs"][0]["text"] = json!("自己写的关联内容");
    assert!(matches!(
        save_writing(proof, plan, json!({
            "expected_revision": 2, "document": laundering, "title": "改过标题",
            "expression_pins": changed_pins,
        })).await,
        Err(ReadError::InvalidMaterialBinding { material_id, field: "paragraphs", .. })
            if material_id == structure
    ));
    let saved = save_writing(
        proof,
        plan,
        json!({
            "expected_revision": 2, "document": current_doc, "title": "改过标题",
        }),
    )
    .await
    .unwrap();
    assert_eq!(saved["document"]["paragraphs"][1]["text"], "改过的独立创作");
    assert_eq!(saved["document"]["paragraphs"][0]["text"], "");
    let stored: Value =
        sqlx::query_scalar("SELECT document FROM insights_personal_writing_plan WHERE plan_ref=$1")
            .bind(plan)
            .fetch_one(proof.db.pool())
            .await
            .unwrap();
    assert_eq!(stored["materials"][1]["note"], "结构备注");
    assert_eq!(stored["paragraphs"][0]["text"], "自己写的关联内容");

    let mut switched = saved["document"].clone();
    switched["materials"][0]["source"]["evaluation_ref"] = new_evaluation;
    switched["materials"].as_array_mut().unwrap().pop();
    switched["paragraphs"].as_array_mut().unwrap().remove(0);
    let switched = save_writing(
        proof,
        plan,
        json!({
            "expected_revision": 3, "document": switched, "title": "仅回看原作",
        }),
    )
    .await
    .unwrap();
    assert_eq!(switched["expression_pins"], json!([]));
    assert_eq!(switched["sources"][0]["profile_ref"], json!(proof.profile));
}

#[tokio::test]
#[ignore = "owned isolated PostgreSQL"]
async fn writing_cross_domain_and_own_work_stays_reference_only() {
    let mut proof = Proof::new().await;
    let domain: Uuid = sqlx::query_scalar(
        "INSERT INTO observation_domain(domain_ref,name,status)
         VALUES(gen_random_uuid(),'跨域写案（合成）','active') RETURNING domain_ref",
    )
    .fetch_one(proof.db.pool())
    .await
    .unwrap();
    proof.viewer = Viewer::new(proof.db.clone(), proof.viewer.member, None)
        .await
        .unwrap();

    let evidence = accepted(
        proof
            .evidence(
                proof
                    .source("body", "body", BODY, locator(3, 5, "先停"))
                    .await,
            )
            .await,
    );
    let revision = publish_writing_expressions(
        &proof,
        Uuid::new_v4(),
        None,
        &[("structure", "structure", "按实际经过排列", evidence)],
    )
    .await;
    let evaluation = proof.brief().await["evaluation_ref"].clone();
    let material = Uuid::new_v4();
    let cross_plan = Uuid::new_v4();
    let mut request = json!({
        "plan_ref": cross_plan, "domain_ref": domain, "title": "跨域参考",
        "document": {
            "materials": [{
                "id": material, "source": {
                    "kind": "work", "profile_ref": proof.profile, "evaluation_ref": evaluation
                }, "slot": "body", "usage": "adopted",
            }],
            "paragraphs": [{"id": Uuid::new_v4(), "material_id": material, "text": "试图把参考作为事实"}],
            "layout": {},
        },
        "expression_pins": [{"material_id": material, "revision_ref": revision, "fragment_key": "structure"}],
    });
    assert!(matches!(
        create_writing(&proof, request.clone()).await,
        Err(ReadError::InvalidMaterialBinding { material_id, index: 0, field: "paragraphs" })
            if material_id == material
    ));
    request["document"]["paragraphs"] = json!([]);
    let cross = create_writing(&proof, request.clone()).await.unwrap();
    assert_eq!(cross["document"]["materials"][0]["usage"], "reference_only");
    assert_eq!(cross["document"]["materials"][0]["slot"], "body");
    assert_eq!(cross["sources"][0]["profile_ref"], json!(proof.profile));
    assert_eq!(cross["sources"][0]["editorial_use"], "按实际经过排列");
    assert_eq!(cross["sources"][0]["text"], Value::Null);

    let publication = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO linggan_ops_publication(publication_ref,source_record_id,source_system,platform,publication_url,canonical_url,content_id_state,
         platform_content_id,published_date_state,entry_source,review_status,native_record_state,native_version,native_publisher_member_ref,native_registered_by_member_ref,
         native_business_domain_ref,native_published_on,native_published_precision)
         VALUES($1,$1::uuid::text,'linggan_native','xhs','https://example.invalid','https://example.invalid','parsed_publication_url',
         '000000000000000000000f01','as_recorded','manual','confirmed','active',1,$2,$2,$3,
         (scope_001_now() AT TIME ZONE 'Asia/Shanghai')::date-1,'day')",
    ).bind(publication).bind(proof.viewer.member).bind(domain).execute(proof.db.pool()).await.unwrap();
    sqlx::query(
        "INSERT INTO linggan_ops_native_write_request(request_ref,command_kind,actor_member_ref,payload_sha256,outcome,record_ref,resulting_version,outcome_code)
         VALUES(gen_random_uuid(),'publication_create',$1,sha256('fixture'::bytea),'accepted',$2,1,'accepted')",
    ).bind(proof.viewer.member).bind(publication).execute(proof.db.pool()).await.unwrap();
    advance(&proof.db, None).await.unwrap();
    let (own_profile, own_evaluation): (Uuid, Uuid) = sqlx::query_as(
        "SELECT profile_ref,evaluation_ref FROM insights_note_semantic_profile WHERE subject_ref=$1 AND visible",
    ).bind(publication).fetch_one(proof.db.pool()).await.unwrap();

    request["plan_ref"] = json!(Uuid::new_v4());
    request["title"] = json!("我方原作");
    request["document"]["materials"][0]["source"] = json!({
        "kind": "work", "profile_ref": own_profile, "evaluation_ref": own_evaluation,
    });
    assert!(matches!(
        create_writing(&proof, request.clone()).await,
        Err(ReadError::InvalidMaterialBinding { material_id, field: "expression_pins", .. })
            if material_id == material
    ));
    request.as_object_mut().unwrap().remove("expression_pins");
    request["document"]["paragraphs"] = json!([{
        "id": Uuid::new_v4(), "material_id": material, "text": "试图引用我方原作作为事实",
    }]);
    assert!(matches!(
        create_writing(&proof, request.clone()).await,
        Err(ReadError::InvalidMaterialBinding { material_id, field: "paragraphs", .. })
            if material_id == material
    ));
    request["document"]["paragraphs"] = json!([]);
    let own = create_writing(&proof, request).await.unwrap();
    assert_eq!(own["document"]["materials"][0]["usage"], "reference_only");
    assert_eq!(own["sources"][0]["profile_ref"], json!(own_profile));
    assert_eq!(own["sources"][0]["expression_only"], true);
}
