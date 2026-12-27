use super::*;
use crate::{
    ai_foundation::comment_understanding::comment_fixture as fixture,
    insights::{
        advance,
        discovery::Viewer,
        research::{read::ReadError, schedule, topics, write::*},
    },
    research_text::content_hash,
};
use linggan_storage_postgres::Database;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

const AT: &str = "2026-10-01T00:00:00Z";

#[test]
fn expression_and_cover_evidence_map_to_their_actual_position() {
    use super::plans::asset_position;
    assert_eq!(
        asset_position(
            "construction",
            "deep:content_design:cover_title:F1",
            true,
            true
        ),
        Some("visual")
    );
    assert_eq!(
        asset_position(
            "construction",
            "deep:content_design:cover_title:F1",
            false,
            true
        ),
        None
    );
    assert_eq!(
        asset_position("construction", "deep:content_design:Q2:F1", false, false),
        Some("step")
    );
    assert_eq!(
        asset_position("expression", "deep:creation_method:Q1:F1", false, true),
        Some("title")
    );
    assert_eq!(
        asset_position("expression", "deep:creation_method:Q1:F1", false, false),
        Some("alternative")
    );
}

struct Test {
    db: Database,
    member: Uuid,
    other: Uuid,
}

impl Test {
    async fn setup() -> Self {
        let db = fixture::fixture::proof_database(&format!(
            "p14_composition_{}",
            Uuid::new_v4().simple()
        ))
        .await;
        advance(&db, None).await.unwrap();
        let member = seed_member(&db, "editor-a@example.invalid").await;
        let other = seed_member(&db, "editor-b@example.invalid").await;
        accepted(
            record_policy(
                &db,
                &PolicyCommand {
                    event_key: "p14-composition-policy".into(),
                    domain_ref: fixture::D,
                    actor_ref: member,
                    previous_policy_ref: None,
                    purpose: "operating".into(),
                    read_enabled: true,
                    dispatch_enabled: false,
                    reason: "隔离验收".into(),
                },
            )
            .await
            .unwrap(),
        );
        sqlx::query("INSERT INTO insights_research_enabled_scope(domain_ref,policy_revision,enabled) VALUES($1,1,true)")
            .bind(fixture::D).execute(db.pool()).await.unwrap();
        Self { db, member, other }
    }

    fn viewer(&self, member: Uuid) -> Viewer {
        Viewer {
            db: self.db.clone(),
            member,
            members: None,
            domains: vec![fixture::D],
            options: vec![],
        }
    }

    async fn work(&self, name: &str, title: &str, body: &str) -> (Uuid, Uuid) {
        let work = fixture::work_at(&self.db, name, title, body, 1, AT).await;
        advance(&self.db, None).await.unwrap();
        sqlx::query_as("SELECT subject_ref,profile_ref FROM insights_note_semantic_profile WHERE domain_ref=$1 AND subject_ref=$2")
            .bind(fixture::D).bind(work).fetch_one(self.db.pool()).await.unwrap()
    }

    async fn comment(&self, work: Uuid, name: &str, key: &str, text: &str) -> Uuid {
        let src =
            fixture::comments::comment_with_author(&self.db, name, key, text, Some(name), AT).await;
        self.evidence(work, src, "comment", key, text, text).await
    }

    async fn evidence(
        &self,
        work: Uuid,
        src: Uuid,
        kind: &str,
        key: &str,
        raw: &str,
        quote: &str,
    ) -> Uuid {
        let digest = content_hash(raw);
        let start = raw[..raw.find(quote).unwrap()].chars().count();
        let mut locator = json!({"start":start,"end":start+quote.chars().count(),"quote_digest":content_hash(quote)});
        if kind != "comment" {
            locator["source_table"] = json!("content_detail");
        }
        accepted(
            register_evidence(
                &self.db,
                &EvidenceCommand {
                    event_key: format!("proof:{}", Uuid::new_v4()),
                    actor_ref: self.member,
                    occurred_at: None,
                    semantic_digest: None,
                    source: SourceSpec {
                        source_domain_ref: fixture::D,
                        content_public_ref: work,
                        kind: kind.into(),
                        stable_key: key.into(),
                        source_ref: src,
                        source_version: observation_version(kind, src, &digest),
                        raw_digest: digest,
                        locator,
                    },
                },
            )
            .await
            .unwrap(),
        )
    }

    async fn task(
        &self,
        profile: Uuid,
        evidence: Uuid,
        quote: &str,
        decision: &str,
        counter: bool,
    ) -> Uuid {
        let object = Uuid::new_v4();
        let mut payload = json!({
            "origin":"independent","reader":"正在辅导作业的家长","scene":"孩子能口述，第一行写不下去",
            "decision":decision,"answer_scope":"核对第一次落笔的困难","disposition":"add_angle",
            "fragment_key":"task","next_action":"记录第一次写不下去的位置",
            "editorial_use":"把同题口述和动笔分开观察","limits":["不承诺长期成绩"],
            "fragments":[{"fragment_key":"quote","claim_kind":"source_claim","text":quote}],
        });
        if counter {
            payload["stance"] = json!("counter");
        }
        let command = RevisionCommand {
            actor_ref: self.member,
            event_key: format!("task-{object}"),
            profile_ref: profile,
            object_ref: object,
            kind: "task".into(),
            business_key: format!("proof:{object}"),
            previous_revision_ref: None,
            method_version: "research-proof.v1".into(),
            schema_version: "insights-task.v1".into(),
            state: "ready".into(),
            reason_code: None,
            payload,
            origin: "reviewed".into(),
            projection: Some(Projection {
                slot: "task".into(),
                ordinal: 0,
            }),
            dependencies: vec![
                edge("task", "base", evidence),
                edge("quote", "base", evidence),
            ],
        };
        accepted(accept_revision(&self.db, &command).await.unwrap());
        object
    }

    async fn topic(&self, task: Uuid) -> Uuid {
        sqlx::query_scalar(
            "SELECT insights_reading_task_topic(o.domain_ref,r.payload)
             FROM insights_research_revision r JOIN insights_research_object o USING(object_ref)
             WHERE r.object_ref=$1 ORDER BY r.revision DESC LIMIT 1",
        )
        .bind(task)
        .fetch_one(self.db.pool())
        .await
        .unwrap()
    }

    async fn revoke(&self, work: Uuid, evidence: Uuid) {
        let receipt = recheck_source(
            &self.db,
            &SourceChange {
                event_key: format!("withdraw:{evidence}"),
                actor_ref: self.member,
                domain_ref: fixture::D,
                content_public_ref: work,
                stable_key: None,
                evidence_ref: Some(evidence),
                source_version: None,
                kind: SourceChangeKind::Withdraw,
            },
        )
        .await
        .unwrap();
        assert!(receipt.error.is_none());
    }
}

async fn seed_member(db: &Database, email: &str) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO linggan_ops_member(member_ref,email_normalized,display_name,role,state,password_hash,activated_at)
         VALUES(gen_random_uuid(),$1,'隔离管理员','admin','active','fixture',scope_001_now()) RETURNING member_ref",
    ).bind(email).fetch_one(db.pool()).await.unwrap()
}

fn accepted(outcome: WriteOutcome) -> Uuid {
    match outcome {
        WriteOutcome::Accepted(id) | WriteOutcome::Unchanged(id) => id,
        result => panic!("expected accepted research revision, got {result:?}"),
    }
}

fn edge(fragment: &str, group: &str, evidence: Uuid) -> Dependency {
    Dependency {
        fragment_key: fragment.into(),
        group_key: group.into(),
        evidence_ref: Some(evidence),
        upstream_revision_ref: None,
        role: "support".into(),
        use_kind: "fact".into(),
    }
}

fn id(value: &Value) -> Uuid {
    serde_json::from_value(value.clone()).unwrap()
}

fn list(value: &Value) -> &[Value] {
    value.as_array().unwrap()
}

fn pin(plan: &Value, fragment: &Value, note: Option<&str>) -> Pin {
    Pin {
        plan_ref: id(&plan["plan_ref"]),
        revision_ref: id(&plan["revision_ref"]),
        slot_key: fragment["slot_key"].as_str().unwrap().into(),
        fragment_key: fragment["fragment_key"].as_str().unwrap().into(),
        note: note.map(str::to_owned),
    }
}

fn option(value: &Value, object: Uuid) -> &Value {
    list(&value["options"])
        .iter()
        .find(|option| option["plan_ref"] == json!(object))
        .unwrap()
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL with PGVector"]
async fn peers_selection_versions_and_scoped_missing_work() {
    let test = Test::setup().await;
    let (work, profile) = test
        .work("main-select", "主要原作", "我记录了孩子第一次落笔")
        .await;
    let (peer_work, peer_profile) = test
        .work("peer-select", "独立反例", "另一个家庭直接动笔")
        .await;
    let mine = "我家的孩子能讲题，可第一行写不出来";
    let counter = "我家没先口述，直接写也能开始";
    let support = test
        .comment(work, "main-select", "select-main-comment", mine)
        .await;
    let contrary = test
        .comment(peer_work, "peer-select", "select-counter-comment", counter)
        .await;
    let decision = "决定先比较口述还是观察落笔";
    let task = test.task(profile, support, mine, decision, false).await;
    let p12 = publish_p12_fixture(&test, work, profile, support, mine).await;
    test.task(peer_profile, contrary, counter, decision, true)
        .await;
    let topic = test.topic(task).await;
    let viewer = test.viewer(test.member);
    let initial = get(&viewer, topic).await.unwrap();
    let p12_selection = get(&viewer, test.topic(p12).await).await.unwrap();
    assert!(
        list(&option(&p12_selection, p12)["fragments"])
            .iter()
            .any(|part| part["text"] == "只描述这一项观察")
    );
    assert_eq!(initial["version"], 0);
    let plan = option(&initial, task);
    let original = list(&plan["fragments"])
        .iter()
        .find(|p| p["text"] == mine)
        .unwrap();
    let separate_case = list(&plan["fragments"])
        .iter()
        .find(|p| p["text"] == counter)
        .unwrap();
    assert_eq!(separate_case["slot_key"], "alternative");
    assert_eq!(
        separate_case["cross_work_changes"][0]["profile_ref"],
        json!(peer_profile)
    );
    assert_eq!(original["evidence"][0]["profile_ref"], json!(profile));

    let ordered = vec![
        pin(plan, separate_case, Some("保留独立反例")),
        pin(plan, original, None),
    ];
    let saved = put(
        &viewer,
        topic,
        &Save {
            version: 0,
            items: ordered.clone(),
        },
    )
    .await
    .unwrap();
    assert_eq!(saved["version"], 1);
    assert_eq!(saved["items"][0]["text"], counter);
    assert_eq!(get(&viewer, topic).await.unwrap()["items"], saved["items"]);
    assert_eq!(
        get(&test.viewer(test.other), topic).await.unwrap()["version"],
        0
    );
    assert!(matches!(
        put(
            &viewer,
            topic,
            &Save {
                version: 0,
                items: ordered.clone()
            }
        )
        .await,
        Err(ReadError::VersionChanged)
    ));

    assert_scoped_request(&test, &viewer, topic, profile, &initial).await;

    assert_peer_withdrawal(&test, &viewer, topic, (peer_work, contrary), mine, counter).await;
    assert_no_model(&test.db).await;
}

async fn assert_peer_withdrawal(
    test: &Test,
    viewer: &Viewer,
    topic: Uuid,
    peer: (Uuid, Uuid),
    mine: &str,
    counter: &str,
) {
    test.revoke(peer.0, peer.1).await;
    let changed = get(viewer, topic).await.unwrap();
    assert_eq!(changed["version"], 1);
    assert_eq!(changed["items"][0]["state"], "unavailable");
    assert_eq!(changed["items"][1]["text"], mine);
    assert!(changed["changes"][0]["before"].is_null());
    assert!(
        list(&changed["changes"])
            .iter()
            .any(|item| item["kept"] == true)
    );
    assert!(!changed.to_string().contains(counter));
    assert_eq!(
        topics::detail(viewer, topic).await.unwrap()["angles"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

async fn publish_p12_fixture(
    test: &Test,
    work: Uuid,
    profile: Uuid,
    support: Uuid,
    mine: &str,
) -> Uuid {
    // Use the same accepted P12 task shape as the Channel B publisher.
    let p12 = Uuid::new_v4();
    let mut tx = test.db.pool().begin().await.unwrap();
    accepted(reader_revision(&mut tx,None,fixture::D,work,&RevisionCommand {
        event_key:"composition-p12-ready".into(),actor_ref:Uuid::nil(),profile_ref:profile,object_ref:p12,
        kind:"task".into(),business_key:format!("reader:{p12}"),previous_revision_ref:None,
        method_version:"reader-review.v1".into(),schema_version:"insights-reader-task.v1".into(),state:"ready".into(),
        reason_code:None,origin:"fixture".into(),projection:None,
        payload:json!({"target_key":"select-main-comment","material_ref":Uuid::new_v4(),
            "origin":"independent","reader":"正在辅导作业的家长","scene":"孩子能口述，第一行写不下去",
            "decision":"决定何时记录落笔","answer_scope":"核对第一次落笔的困难","disposition":"propose",
            "next_action":"记下第一处卡点","editorial_use":"只描述这一项观察","limits":["保留其他情况"],
            "comparison":{"state":"distinct"},"fragments":[{"fragment_key":"quote","claim_kind":"source_claim","text":mine}],
        }),dependencies:vec![edge("task","base",support),edge("quote","base",support)],
    }).await.unwrap());
    tx.commit().await.unwrap();
    p12
}

async fn assert_scoped_request(
    test: &Test,
    viewer: &Viewer,
    topic: Uuid,
    profile: Uuid,
    initial: &Value,
) {
    let gap = list(&initial["gaps"])
        .iter()
        .find(|gap| gap["profile_ref"] == json!(profile))
        .unwrap();
    let request_input = Request {
        version: 1,
        gap_key: gap["gap_key"].as_str().unwrap().into(),
    };
    let receipt = request(viewer, topic, &request_input).await.unwrap();
    assert_eq!(receipt["status"], "pending");
    assert_eq!(
        request(viewer, topic, &request_input).await.unwrap(),
        receipt
    );
    for _ in 0..3 {
        schedule::tick(&test.db, Some(fixture::D)).await.unwrap();
    }
    let demand_keys = || {
        sqlx::query_scalar::<_,String>(
        "SELECT DISTINCT component_key FROM insights_research_demand WHERE request_ref=$1 AND state='active' ORDER BY component_key",
    ).bind(id(&receipt["request_ref"])).fetch_all(test.db.pool())
    };
    assert_eq!(demand_keys().await.unwrap(), vec!["construction"]);
    let evaluation: Uuid = sqlx::query_scalar(
        "SELECT evaluation_ref FROM insights_note_semantic_profile WHERE profile_ref=$1",
    )
    .bind(profile)
    .fetch_one(test.db.pool())
    .await
    .unwrap();
    assert_eq!(
        viewer.nominate(profile, evaluation, None).await.unwrap(),
        Some(id(&receipt["request_ref"]))
    );
    for _ in 0..3 {
        schedule::tick(&test.db, Some(fixture::D)).await.unwrap();
    }
    assert_eq!(
        demand_keys().await.unwrap(),
        vec!["conclusion", "construction"]
    );
}

async fn assert_no_model(db: &Database) {
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM linggan_model_invocation")
        .fetch_one(db.pool())
        .await
        .unwrap();
    assert_eq!(count, 0);
}

#[derive(Deserialize)]
struct Historical {
    name: String,
    revoked: String,
    direct: String,
    uses: Vec<String>,
    keep: Vec<String>,
    sources: BTreeMap<String, Original>,
    claims: Vec<Claim>,
}

#[derive(Deserialize)]
struct Original {
    kind: String,
    original: String,
    #[serde(rename = "sameWork")]
    same_work: bool,
}

#[derive(Deserialize)]
struct Claim {
    id: String,
    slot: String,
    text: String,
    evidence: Vec<Quote>,
}

#[derive(Deserialize)]
struct Quote {
    source: String,
    quote: String,
}

fn synthetic_case(name: &str, uses: &[&str], keep: &[&str]) -> Historical {
    let own = "回放样例原文记录了先写下第一步，再核对卡住的位置";
    let foreign = "回放样例读者说先问当时是谁在场";
    let mut claims: Vec<_> = uses
        .iter()
        .chain(keep)
        .map(|key| Claim {
            id: (*key).into(),
            slot: if *key == "im1" || *key == "i1" {
                "image"
            } else {
                "step"
            }
            .into(),
            text: format!("回放的编辑位置 {key}"),
            evidence: if uses.contains(key) || *key == "im1" {
                vec![]
            } else {
                vec![Quote {
                    source: "own".into(),
                    quote: own.into(),
                }]
            },
        })
        .collect();
    claims.push(Claim {
        id: "direct".into(),
        slot: "step".into(),
        text: "引用另一作品的观察".into(),
        evidence: vec![Quote {
            source: "foreign".into(),
            quote: foreign.into(),
        }],
    });
    Historical {
        name: name.into(),
        revoked: "foreign".into(),
        direct: "direct".into(),
        uses: uses.iter().map(|key| (*key).into()).collect(),
        keep: keep.iter().map(|key| (*key).into()).collect(),
        sources: BTreeMap::from([
            (
                "own".into(),
                Original {
                    kind: "body".into(),
                    original: own.into(),
                    same_work: true,
                },
            ),
            (
                "foreign".into(),
                Original {
                    kind: "comment".into(),
                    original: foreign.into(),
                    same_work: false,
                },
            ),
        ]),
        claims,
    }
}

#[tokio::test]
#[ignore = "requires isolated PostgreSQL with PGVector"]
async fn frozen_replay_removes_only_registered_dependent_display_positions() {
    let cases: Vec<Historical> = if let Some(path) = std::env::var_os("LG_P14_REPLAY_FIXTURE") {
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
    } else {
        vec![
            synthetic_case("F25", &["t1", "p3", "i1"], &["o1", "p1"]),
            synthetic_case("F30", &["st1"], &["t1", "o1", "st2", "st3", "im1"]),
        ]
    };
    let test = Test::setup().await;
    let viewer = test.viewer(test.member);
    for case in cases {
        let sources = seed_replay_sources(&test, &case).await;
        assert_historical_replay(&test, &viewer, &case, sources).await;
    }
    assert_no_model(&test.db).await;
}

type QuoteRefs = BTreeMap<(String, String), Uuid>;

struct ReplaySources {
    refs: QuoteRefs,
    own: Uuid,
    local_profile: Uuid,
    foreign_work: Uuid,
    foreign_profile: Uuid,
}

impl Historical {
    fn own_body(&self) -> &Original {
        self.sources
            .values()
            .find(|src| src.same_work && src.kind == "body")
            .unwrap()
    }
}

async fn seed_replay_sources(test: &Test, case: &Historical) -> ReplaySources {
    let own_body = case.own_body();
    let own_title = case
        .sources
        .values()
        .find(|src| src.same_work && src.kind == "title");
    let local_name = format!("p14-local-{}", case.name);
    let foreign_name = format!("p14-foreign-{}", case.name);
    let (local_work, local_profile) = test
        .work(
            &local_name,
            own_title.map_or("历史回放", |title| title.original.as_str()),
            &own_body.original,
        )
        .await;
    let (foreign_work, foreign_profile) = test
        .work(&foreign_name, "撤回来源", "隔离中的历史出处")
        .await;

    let mut refs = BTreeMap::new();
    let mut own_body_source = None;
    for (key, original) in &case.sources {
        let work = if original.same_work {
            local_work
        } else {
            foreign_work
        };
        let name = if original.same_work {
            &local_name
        } else {
            &foreign_name
        };
        let stable = format!("{}-{key}", case.name);
        let source: Uuid = if original.kind == "comment" {
            fixture::comments::comment_with_author(
                &test.db,
                name,
                &stable,
                &original.original,
                Some(&stable),
                AT,
            )
            .await
        } else {
            sqlx::query_scalar(
                    "SELECT material_ref FROM linggan_material_content_detail WHERE content_public_ref=$1",
                ).bind(work).fetch_one(test.db.pool()).await.unwrap()
        };
        let stable_key = if original.kind == "comment" {
            &stable
        } else {
            &original.kind
        };
        for quote in case
            .claims
            .iter()
            .flat_map(|claim| &claim.evidence)
            .filter(|quote| &quote.source == key)
        {
            if let std::collections::btree_map::Entry::Vacant(entry) =
                refs.entry((key.clone(), quote.quote.clone()))
            {
                let reference = test
                    .evidence(
                        work,
                        source,
                        &original.kind,
                        stable_key,
                        &original.original,
                        &quote.quote,
                    )
                    .await;
                entry.insert(reference);
            }
        }
        if original.same_work && original.kind == "body" {
            own_body_source.get_or_insert((work, source));
        }
    }
    let (work, source) = own_body_source.unwrap();
    let own = test
        .evidence(
            work,
            source,
            "body",
            "body",
            &own_body.original,
            &own_body.original,
        )
        .await;

    ReplaySources {
        refs,
        own,
        local_profile,
        foreign_work,
        foreign_profile,
    }
}

struct ReplayPlan {
    payload: Value,
    raw_edges: Vec<Dependency>,
    reviewed_edges: Vec<Dependency>,
    affected: Vec<String>,
    revoked: Uuid,
}

fn replay_plan(case: &Historical, task: Uuid, sources: &ReplaySources) -> ReplayPlan {
    let ReplaySources {
        refs,
        own,
        foreign_profile,
        ..
    } = sources;
    let mut positions = BTreeMap::new();
    let mut changes = BTreeMap::new();
    let mut fragments = Vec::new();
    let mut raw_edges = Vec::new();
    let mut reviewed_edges = Vec::new();
    let mut affected = case.uses.clone();
    affected.push(case.direct.clone());
    let revoked = case
        .claims
        .iter()
        .find(|claim| claim.id == case.direct)
        .unwrap()
        .evidence
        .iter()
        .find(|quote| quote.source == case.revoked)
        .unwrap();
    let revoked = refs[&(revoked.source.clone(), revoked.quote.clone())];

    for claim in &case.claims {
        let slot = match claim.slot.as_str() {
            "title" => "title",
            "opening" => "approach",
            "image" => "visual",
            _ => "step",
        };
        positions.insert(claim.id.clone(), slot);
        fragments.push(
            json!({"fragment_key":claim.id,"text":claim.text,"claim_kind":"editorial_suggestion"}),
        );
        for item in &claim.evidence {
            raw_edges.push(edge(
                &claim.id,
                "historical",
                refs[&(item.source.clone(), item.quote.clone())],
            ));
        }
        if affected.contains(&claim.id) {
            // R06's reviewed-fact dependency is resolved here to the exact
            // same immutable observation within the display item's AND group.
            reviewed_edges.push(edge(&claim.id, "reviewed", revoked));
            changes.insert(
                claim.id.clone(),
                json!([{"profile_ref":foreign_profile,
                    "changed":format!("撤证后移除此处展示内容 {}",claim.id),
                    "retained_fragment_keys":case.keep}]),
            );
        } else if claim.evidence.is_empty() {
            // The historical review found im1 to be an independent
            // illustration, bounded by the own-work setup, not a sourced claim.
            assert_eq!(claim.id, "im1");
            reviewed_edges.push(edge(&claim.id, "independent", *own));
            if case.revoked == "foreign" {
                // The portable equivalent also exercises either complete
                // group sufficing for the same display position.
                reviewed_edges.push(edge(&claim.id, "alternative", revoked));
                changes.insert(claim.id.clone(),json!([{"profile_ref":foreign_profile,
                        "changed":"去除备用依据，画面方案仍成立","retained_fragment_keys":case.keep}]));
            }
        } else {
            reviewed_edges.extend(claim.evidence.iter().map(|item| {
                edge(
                    &claim.id,
                    "reviewed",
                    refs[&(item.source.clone(), item.quote.clone())],
                )
            }));
        }
    }
    raw_edges.sort();
    raw_edges.dedup();
    reviewed_edges.sort();
    reviewed_edges.dedup();
    let payload = json!({
        "task_ref":task,"angle":"冻结历史写案","method_version":"r06-reviewed.v1",
        "positions":positions,"fragment_keys":case.claims.iter().map(|claim| &claim.id).collect::<Vec<_>>(),
        "fragments":fragments,"cross_work_changes":changes,
    });

    ReplayPlan {
        payload,
        raw_edges,
        reviewed_edges,
        affected,
        revoked,
    }
}

async fn seed_archived_plan(
    test: &Test,
    case: &Historical,
    local_profile: Uuid,
    obsolete: Uuid,
    payload: Value,
    raw_edges: Vec<Dependency>,
) {
    // The archived copy is loaded as the original historical return, before
    // the reviewer repaired its missing dependencies.
    let old_revision: Uuid = sqlx::query_scalar(
            "WITH o AS (
               INSERT INTO insights_research_object(object_ref,domain_ref,kind,business_key)
               VALUES($1,$2,'proposal',$1::text) RETURNING object_ref
             )
             INSERT INTO insights_research_revision(object_ref,revision,input_key,method_version,schema_version,state,payload,origin)
             SELECT object_ref,1,'historical','r06-original.v1',$3,'ready',$4,'imported' FROM o RETURNING revision_ref",
        ).bind(obsolete).bind(fixture::D).bind(PLAN_SCHEMA).bind(payload).fetch_one(test.db.pool()).await.unwrap();
    sqlx::query(
            "INSERT INTO insights_research_event(event_key,event_kind,domain_ref,profile_ref,target_ref,after_ref,reason_code)
             VALUES($1,'revision_accepted',$2,$3,$4,$5,'archived_original')",
        ).bind(format!("r06-original:{}",case.name)).bind(fixture::D).bind(local_profile).bind(obsolete).bind(old_revision)
        .execute(test.db.pool()).await.unwrap();
    for relation in raw_edges {
        sqlx::query(
                "INSERT INTO insights_research_dependency(revision_ref,fragment_key,group_key,evidence_ref,role,use_kind)
                 VALUES($1,$2,$3,$4,$5,$6)",
            ).bind(old_revision).bind(relation.fragment_key).bind(relation.group_key).bind(relation.evidence_ref)
                .bind(relation.role).bind(relation.use_kind).execute(test.db.pool()).await.unwrap();
    }
}

async fn assert_historical_replay(
    test: &Test,
    viewer: &Viewer,
    case: &Historical,
    sources: ReplaySources,
) {
    let ReplaySources {
        own,
        local_profile,
        foreign_work,
        ..
    } = sources;
    let task = test
        .task(
            local_profile,
            own,
            &case.own_body().original,
            &format!("历史回放任务 {}", case.name),
            false,
        )
        .await;
    let topic = test.topic(task).await;
    let proposal = Uuid::new_v4();
    let obsolete = Uuid::new_v4();

    let ReplayPlan {
        payload,
        raw_edges,
        reviewed_edges,
        affected,
        revoked,
    } = replay_plan(case, task, &sources);
    accepted(
        accept_revision(
            &test.db,
            &RevisionCommand {
                event_key: format!("r06-reviewed:{}", case.name),
                actor_ref: test.member,
                profile_ref: local_profile,
                object_ref: proposal,
                kind: "proposal".into(),
                business_key: format!("r06:{proposal}"),
                previous_revision_ref: None,
                method_version: "r06-reviewed.v1".into(),
                schema_version: PLAN_SCHEMA.into(),
                state: "ready".into(),
                reason_code: None,
                payload: payload.clone(),
                origin: "reviewed".into(),
                projection: None,
                dependencies: reviewed_edges,
            },
        )
        .await
        .unwrap(),
    );

    seed_archived_plan(test, case, local_profile, obsolete, payload, raw_edges).await;

    let before = get(viewer, topic).await.unwrap();
    assert_eq!(option(&before, obsolete)["state"], "pending_verification");
    let ready = option(&before, proposal);
    let items: Vec<_> = list(&ready["fragments"])
        .iter()
        .map(|item| pin(ready, item, None))
        .collect();
    assert_eq!(items.len(), case.claims.len());
    put(viewer, topic, &Save { version: 0, items })
        .await
        .unwrap();
    test.revoke(foreign_work, revoked).await;
    let after = get(viewer, topic).await.unwrap();
    let items = list(&after["items"]);
    let kept: BTreeSet<_> = items
        .iter()
        .filter(|item| item["state"] == "available")
        .map(|item| item["fragment_key"].as_str().unwrap())
        .collect();
    let removed: BTreeSet<_> = items
        .iter()
        .filter(|item| item["state"] == "unavailable")
        .map(|item| item["fragment_key"].as_str().unwrap())
        .collect();
    assert_eq!(removed, affected.iter().map(String::as_str).collect());
    assert_eq!(kept, case.keep.iter().map(String::as_str).collect());
    assert_eq!(option(&after, obsolete)["state"], "pending_verification");
    for item in list(&after["changes"])
        .iter()
        .filter(|item| item["kept"] == false)
    {
        assert!(item["before"].is_null());
    }
}
