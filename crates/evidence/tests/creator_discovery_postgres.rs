#[allow(unused_imports)]
use crate::material_fixture as fixture;
#[path = "creator_discovery/list_read.rs"]
mod list_read;
#[path = "creator_discovery/media.rs"]
mod media;
#[allow(unused_imports)]
use crate::creator_research_fixture as research;
use linggan_contracts::{
    EvidenceQuery,
    creator_discovery::{CreatorScope, creator_key},
};
use linggan_evidence::{
    creator_discovery::{aggregate, load},
    read_work_resources, register_discovered_creator, work_resource_schema_is_ready,
};
use serde_json::json;
use uuid::Uuid;
const D: Uuid = Uuid::from_u128(0x00000000000040008000000000000001);
const OTHER: Uuid = Uuid::from_u128(0x00000000000040008000000000000002);

#[tokio::test]
#[ignore = "isolated PostgreSQL proof only"]
async fn author_name_projection_keeps_sourced_names_and_unknowns() {
    let db = fixture::proof_database("creator_name_projection").await;
    let mut refs = Vec::new();
    for (index, author, name) in [
        (1, "named-a", Some("同名作者")),
        (2, "named-a", None),
        (3, "named-b", Some("同名作者")),
        (4, "target-only", None),
        (5, "unknown", None),
        (6, "profile-only", None),
        (7, "", Some("无稳定身份")),
        (8, "renamed", Some("旧称")),
        (9, "renamed", Some("新称")),
    ] {
        let id = format!("creator-name-{index}");
        let mut payload = json!({"title":format!("作品 {index}")});
        if !author.is_empty() {
            payload["authorId"] = json!(author);
        }
        if let Some(name) = name {
            payload["authorName"] = json!(name);
        }
        let package = fixture::submit_package(&db, "content_detail", json!({"contentExternalId":id}), json!({"kind":"content_detail","sourceObject":{"platform":"xhs","type":"content","externalId":id},"payload":payload})).await;
        let work: Uuid = sqlx::query_scalar(
            "SELECT public_ref FROM linggan_material_content WHERE content_external_id=$1",
        )
        .bind(&id)
        .fetch_one(db.pool())
        .await
        .unwrap();
        sqlx::query("INSERT INTO linggan_material_domain_usage(usage_ref,content_public_ref,domain_ref,role,basis_kind,package_ref,created_at) VALUES($1,$2,$3,'primary','legacy_domain_migration',$4,$5::timestamptz)")
            .bind(Uuid::new_v4()).bind(work).bind(D).bind(package).bind(format!("2026-10-{index:02}T00:00:00Z"))
            .execute(db.pool()).await.unwrap();
        refs.push(work);
    }
    let target = Uuid::new_v4();
    sqlx::query("INSERT INTO collection_observation_target(target_ref,platform,target_kind,identity_key,display_name,source,lifecycle_state) VALUES($1,'xhs','creator','target-only','目标档案名','manual','paused')")
        .bind(target).execute(db.pool()).await.unwrap();
    sqlx::query(
        "INSERT INTO observation_domain_target(domain_ref,target_ref,role) VALUES($1,$2,'primary')",
    )
    .bind(D)
    .bind(target)
    .execute(db.pool())
    .await
    .unwrap();

    let older_profile = fixture::submit_package_at(&db, "author_profile", json!({"authorExternalId":"profile-only"}),
        json!({"kind":"author_profile","sourceObject":{"platform":"xhs","type":"author","externalId":"profile-only"},"payload":{"userId":"profile-only","nickname":"档案旧名"}}),
        "2026-10-01T00:00:00Z").await;
    let newer_profile = fixture::submit_package_at(&db, "author_profile", json!({"authorExternalId":"profile-only"}),
        json!({"kind":"author_profile","sourceObject":{"platform":"xhs","type":"author","externalId":"profile-only"},"payload":{"userId":"profile-only","fans":12}}),
        "2026-10-02T00:00:00Z").await;
    let bad_profile = fixture::submit_package_at(&db, "author_profile", json!({"authorExternalId":"profile-only"}),
        json!({"kind":"author_profile","sourceObject":{"platform":"xhs","type":"author","externalId":"profile-only"},"payload":{"userId":"profile-only","nickname":"SYNTHETIC invalid name","fans":999}}),
        "2026-10-03T00:00:00Z").await;
    sqlx::raw_sql("ALTER TABLE linggan_material_author_profile DISABLE TRIGGER USER")
        .execute(db.pool())
        .await
        .unwrap();
    sqlx::query(
        "UPDATE linggan_material_author_profile SET observed_at='not-a-time' WHERE package_ref=$1",
    )
    .bind(bad_profile)
    .execute(db.pool())
    .await
    .unwrap();
    sqlx::raw_sql("ALTER TABLE linggan_material_author_profile ENABLE TRIGGER USER")
        .execute(db.pool())
        .await
        .unwrap();
    let directory_discovery = fixture::submit_package(
        &db,
        "profile_discovery",
        json!({"authorExternalId":"profile-only"}),
        json!({"kind":"profile_discovery_card","resultPosition":1,"sourceObject":{"platform":"xhs","type":"content","externalId":"creator-name-6"},"payload":{"title":"SYNTHETIC discovery"}}),
    )
    .await;
    let profile_target = Uuid::new_v4();
    let request = Uuid::new_v4();
    let decision = Uuid::new_v4();
    let authorization = Uuid::new_v4();
    let order = Uuid::new_v4();
    let station = Uuid::new_v4();
    let lease = Uuid::new_v4();
    sqlx::query("INSERT INTO collection_observation_target(target_ref,platform,target_kind,identity_key,source) VALUES($1,'xhs','creator','profile-only','manual')")
        .bind(profile_target).execute(db.pool()).await.unwrap();
    sqlx::query("INSERT INTO collection_acquisition_authorization(authorization_ref,platform,target_kind,lane,max_targets,max_works_per_target,allowed_task_templates,allowed_dispatch_lanes,max_work_units,purpose,granted_by,expires_at) VALUES($1,'xhs','creator','deep_archive',1,10,ARRAY['creator_archive'],ARRAY['batch'],10,'name projection fixture','person',scope_001_now()+interval '1 day')")
        .bind(authorization).execute(db.pool()).await.unwrap();
    sqlx::query("INSERT INTO collection_acquisition_request(request_ref,target_ref,domain_ref,observation_role,lane,purpose,requested_by) VALUES($1,$2,$3,'primary','deep_archive','name projection fixture','person')")
        .bind(request).bind(profile_target).bind(D).execute(db.pool()).await.unwrap();
    sqlx::query("INSERT INTO collection_admission_decision(decision_ref,request_ref,outcome,reason_code,authorization_ref,target_ref) VALUES($1,$2,'admitted','fixture',$3,$4)")
        .bind(decision).bind(request).bind(authorization).bind(profile_target).execute(db.pool()).await.unwrap();
    sqlx::query("INSERT INTO execution_station(station_ref,display_name,daily_work_quota) VALUES($1,'name projection fixture',10)")
        .bind(station).execute(db.pool()).await.unwrap();
    sqlx::query("INSERT INTO collection_work_order(work_order_ref,decision_ref,target_ref,lane,max_works,stop_conditions,dispatch_lane,queue_state,scheduled_for,estimated_work_units,station_ref) VALUES($1,$2,$3,'deep_archive',10,'{\"progressiveArchive\":{\"version\":1}}'::jsonb,'batch','queued',scope_001_now(),1,$4)")
        .bind(order).bind(decision).bind(profile_target).bind(station).execute(db.pool()).await.unwrap();
    sqlx::query("INSERT INTO collection_work_order_domain_usage(work_order_ref,request_ref,domain_ref,role,basis_kind) VALUES($1,$2,$3,'primary','legacy_migration')")
        .bind(order).bind(request).bind(D).execute(db.pool()).await.unwrap();
    sqlx::query("INSERT INTO collection_work_order_lease(lease_ref,work_order_ref,station_ref,capture_identity,expires_at) VALUES($1,$2,$3,'{}'::jsonb,scope_001_now()+interval '1 day')")
        .bind(lease).bind(order).bind(station).execute(db.pool()).await.unwrap();
    for (sequence, package) in [
        (1, older_profile),
        (2, newer_profile),
        (3, bad_profile),
        (4, directory_discovery),
    ] {
        let task: Uuid = sqlx::query_scalar(
            "SELECT task_id FROM linggan_runtime_capture_package WHERE package_ref=$1",
        )
        .bind(package)
        .fetch_one(db.pool())
        .await
        .unwrap();
        sqlx::query("INSERT INTO collection_work_order_lease_task(lease_ref,task_id,sequence_no) VALUES($1,$2,$3)")
            .bind(lease).bind(task).bind(sequence).execute(db.pool()).await.unwrap();
    }

    for package in [directory_discovery, older_profile] {
        sqlx::query("INSERT INTO linggan_runtime_record_disposition(package_ref,record_ordinal,disposition,reason) VALUES($1,999,'accepted_for_library_content','synthetic comment')")
            .bind(package).execute(db.pool()).await.unwrap();
        sqlx::query("INSERT INTO linggan_material_comment(material_ref,content_public_ref,package_ref,record_ordinal,comment_external_id,root_comment_external_id,is_reply,body_text,body_state,observed_at) VALUES($1,$2,$3,999,'synthetic-invalid-time','synthetic-invalid-time',false,'SYNTHETIC unavailable','KNOWN','not-a-time')")
            .bind(Uuid::new_v4()).bind(refs[5]).bind(package).execute(db.pool()).await.unwrap();
    }
    let (admitted, selectable, observations): (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM linggan_material_comment_first_admission WHERE content_public_ref=$1), \
                (SELECT count(*) FROM linggan_material_comment_current WHERE content_public_ref=$1), \
                (SELECT count(*) FROM linggan_material_comment WHERE content_public_ref=$1)",
    )
    .bind(refs[5])
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!((admitted, selectable, observations), (1, 0, 2));
    let directory = linggan_evidence::read_creator_directory(&db, profile_target, Some(D))
        .await
        .unwrap()
        .unwrap();
    let work = directory
        .works
        .iter()
        .find(|work| work.public_ref == refs[5])
        .unwrap();
    assert_eq!(
        work.comment_count,
        Some(1),
        "an admitted identity remains collected even when its source time is unusable"
    );
    let other_directory =
        linggan_evidence::read_creator_directory(&db, profile_target, Some(OTHER))
            .await
            .unwrap()
            .unwrap();
    assert!(
        other_directory
            .works
            .iter()
            .all(|work| work.public_ref != refs[5])
    );
    let comments = linggan_evidence::read_dossier_comments(&db, refs[5], None)
        .await
        .unwrap();
    assert_eq!(comments["total"], 0, "unusable originals are not readable");

    let mut q: CreatorScope = serde_json::from_value(json!({"domain":D})).unwrap();
    let data = load(&db, &q).await.unwrap();
    let scoped: EvidenceQuery = serde_json::from_value(json!({"domainRef":D,"creatorScope":q.clone(),
        "scope":"all_accepted_material","window":"latest_accepted_discovery","sort":"latest_discovery"})).unwrap();
    let linked = read_work_resources(&db, &scoped).await.unwrap();
    assert!(
        linked
            .items
            .iter()
            .any(|item| item.identity.public_ref == refs[5])
    );
    assert_eq!(
        data.works
            .iter()
            .find(|work| work.work_ref == refs[1])
            .unwrap()
            .display_name,
        None,
        "an older work name must not be copied into a newer unnamed work"
    );
    assert_eq!(
        data.works
            .iter()
            .find(|work| work.work_ref == refs[3])
            .unwrap()
            .display_name,
        None,
        "a Target display name must not become a work author fact"
    );
    let rows = aggregate(&data, &q);
    let items = rows["items"].as_array().unwrap();
    assert_eq!(
        items.len(),
        6,
        "stable IDs, rather than matching nicknames, define authors"
    );
    let row = |id: &str| {
        items
            .iter()
            .find(|item| item["authorExternalId"] == id)
            .unwrap()
    };
    assert_eq!(row("named-a")["displayName"], "同名作者");
    assert_eq!(row("named-a")["displayNameSource"]["kind"], "accepted_work");
    assert_eq!(
        row("named-a")["displayNameSource"]["workRef"],
        refs[0].to_string()
    );
    assert_eq!(row("named-b")["displayName"], "同名作者");
    assert_ne!(row("named-a")["creatorKey"], row("named-b")["creatorKey"]);
    assert_eq!(row("target-only")["displayName"], "目标档案名");
    assert_eq!(
        row("target-only")["displayNameSource"]["kind"],
        "observation_target"
    );
    assert_eq!(
        row("target-only")["displayNameSource"]["targetRef"],
        target.to_string()
    );
    assert!(row("unknown")["displayName"].is_null());
    assert!(row("unknown")["displayNameSource"].is_null());
    assert_eq!(row("profile-only")["displayName"], "档案旧名");
    assert_ne!(row("profile-only")["displayName"], "SYNTHETIC invalid name");
    assert_eq!(
        row("profile-only")["displayNameSource"]["kind"],
        "accepted_author_profile"
    );
    let older_material: Uuid = sqlx::query_scalar(
        "SELECT material_ref FROM linggan_material_author_profile WHERE package_ref=$1",
    )
    .bind(older_profile)
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(
        row("profile-only")["displayNameSource"]["sourceRef"],
        older_material.to_string()
    );
    assert_eq!(
        data.works
            .iter()
            .find(|work| work.work_ref == refs[5])
            .unwrap()
            .display_name,
        None
    );
    assert_eq!(row("renamed")["displayName"], "新称");
    assert_eq!(
        row("renamed")["displayNameSource"]["workRef"],
        refs[8].to_string()
    );
    assert!(!items.iter().any(|item| item["displayName"] == "无稳定身份"));
    assert_eq!(rows["stats"]["unknownAuthorWorks"], 1);

    q.search_mode = "author".into();
    q.query = Some("目标档案名".into());
    assert_eq!(
        aggregate(&data, &q)["items"][0]["authorExternalId"],
        "target-only"
    );
    assert_eq!(
        linggan_evidence::creator_discovery::matching_work_refs(&data, &q),
        vec![refs[3]]
    );
    q.query = Some("同名作者".into());
    assert_eq!(aggregate(&data, &q)["total"], 2);
    q.query = None;
    q.observation = Some("paused".into());
    assert_eq!(
        aggregate(&data, &q)["items"][0]["displayName"],
        "目标档案名"
    );

    // A creator-scoped work cursor must keep the profile selection at its original as_of.
    let source_package: Uuid = sqlx::query_scalar(
        "SELECT first_package_ref FROM linggan_material_content WHERE public_ref=$1",
    )
    .bind(refs[5])
    .fetch_one(db.pool())
    .await
    .unwrap();
    sqlx::query("INSERT INTO linggan_runtime_record_disposition(package_ref,record_ordinal,disposition,reason) \
        SELECT $1,1000+n,'accepted_for_library_content','synthetic creator cursor' FROM generate_series(1,51) n")
        .bind(source_package).execute(db.pool()).await.unwrap();
    sqlx::query("INSERT INTO linggan_material_content(platform,content_external_id,public_ref,first_package_ref) \
        SELECT 'xhs','creator-cursor-'||n,md5('creator-cursor:'||n)::uuid,$1 FROM generate_series(1,51) n")
        .bind(source_package).execute(db.pool()).await.unwrap();
    sqlx::query("INSERT INTO linggan_material_content_detail(material_ref,content_public_ref,package_ref,record_ordinal,\
        observed_at,title,title_state,body_text,body_state,creator_display_name,creator_display_name_state,\
        published_at_source_text,published_at_source_text_state,searchable_text,author_external_id) \
        SELECT md5('creator-cursor-detail:'||n)::uuid,md5('creator-cursor:'||n)::uuid,$1,1000+n,\
        '2026-10-04T00:00:00Z','SYNTHETIC creator work','KNOWN',NULL,'UNKNOWN',NULL,'UNKNOWN',NULL,'UNKNOWN',\
        'synthetic','profile-only' FROM generate_series(1,51) n")
        .bind(source_package).execute(db.pool()).await.unwrap();
    sqlx::query("INSERT INTO linggan_material_domain_usage(usage_ref,content_public_ref,domain_ref,role,basis_kind,package_ref) \
        SELECT md5('creator-cursor-usage:'||n)::uuid,md5('creator-cursor:'||n)::uuid,$1,'primary',\
        'legacy_domain_migration',$2 FROM generate_series(1,51) n")
        .bind(D).bind(source_package).execute(db.pool()).await.unwrap();
    let page_scope: CreatorScope =
        serde_json::from_value(json!({"domain":D,"query":"档案旧名"})).unwrap();
    let first_query: EvidenceQuery = serde_json::from_value(json!({"domainRef":D,"creatorScope":page_scope.clone(),
        "scope":"all_accepted_material","window":"latest_accepted_discovery","sort":"latest_discovery"})).unwrap();
    let first_page = read_work_resources(&db, &first_query).await.unwrap();
    assert_eq!(first_page.items.len(), 50);
    let cursor = first_page
        .cursor
        .expect("51 synthetic works require another page");
    sqlx::query("INSERT INTO linggan_runtime_record_disposition(package_ref,record_ordinal,disposition,reason) \
        VALUES($1,1,'accepted_for_library_content','synthetic later profile projection')")
        .bind(older_profile).execute(db.pool()).await.unwrap();
    sqlx::query("INSERT INTO linggan_material_author_profile(material_ref,platform,author_external_id,package_ref,record_ordinal,\
        observed_at,display_name,display_name_state,biography,biography_state,follower_count,follower_count_state) \
        VALUES(gen_random_uuid(),'xhs','profile-only',$1,1,'2026-10-05T00:00:00Z',\
        'SYNTHETIC later name','KNOWN',NULL,'UNKNOWN',NULL,'UNKNOWN')")
        .bind(older_profile).execute(db.pool()).await.unwrap();
    let second_query: EvidenceQuery = serde_json::from_value(json!({"domainRef":D,"creatorScope":page_scope,
        "scope":"all_accepted_material","window":"latest_accepted_discovery","sort":"latest_discovery","cursor":cursor})).unwrap();
    let second_page = read_work_resources(&db, &second_query).await.unwrap();
    assert_eq!(
        second_page.items.len(),
        2,
        "a later profile must not change the frozen creator scope"
    );
}

#[tokio::test]
#[ignore = "isolated PostgreSQL proof only"]
async fn handbook_fixture_and_same_work_counterexamples() {
    let db = fixture::proof_database("creator_discovery_fixture").await;
    let fixture = [
        (1, 1600, "related", false),
        (1, 50, "related", false),
        (2, 2000, "related", true),
        (2, 30, "related", true),
        (3, 40, "related", false),
        (3, 9000, "unrelated", true),
        (4, 1500, "related", true),
        (5, 1200, "related", false),
        (6, 8000, "unknown", false),
        (7, 100, "related", true),
        (8, 900, "related", true),
        (0, 6000, "related", false),
    ];
    let mut refs = Vec::new();
    for (i, (author, likes, _, _)) in fixture.iter().enumerate() {
        let id = format!("discovery-w{}", i + 1);
        let mut payload = json!({"title":format!("W{} 实践记录",i+1),"bodyText":format!("这是作品{}的具体实践过程",i+1),"likes":likes,"publicCommentCount":0,"collects":0,"shares":0,"authorName":if *author==2||*author==8{"同名作者".to_string()}else{format!("作者{author}")}});
        if *author != 0 {
            payload["authorId"] = json!(format!("A{author}"));
        }
        let package=fixture::submit_package(&db,"content_detail",json!({"contentExternalId":id}),json!({"kind":"content_detail","sourceObject":{"platform":"xhs","type":"content","externalId":id},"payload":payload})).await;
        let work: Uuid = sqlx::query_scalar(
            "SELECT public_ref FROM linggan_material_content WHERE content_external_id=$1",
        )
        .bind(id)
        .fetch_one(db.pool())
        .await
        .unwrap();
        refs.push(work);
        sqlx::query("INSERT INTO linggan_material_domain_usage(usage_ref,content_public_ref,domain_ref,role,basis_kind,package_ref) VALUES($1,$2,$3,'primary','legacy_domain_migration',$4)").bind(Uuid::new_v4()).bind(work).bind(D).bind(package).execute(db.pool()).await.unwrap();
    }
    sqlx::query("INSERT INTO linggan_creator_discovery_threshold(domain_ref,platform,like_threshold) VALUES($1,'xhs',1000)").bind(D).execute(db.pool()).await.unwrap();
    let mut q: CreatorScope = serde_json::from_value(json!({"domain":D})).unwrap();
    let data = load(&db, &q).await.unwrap();
    assert_eq!(data.works.len(), 12);
    list_read::assert_equivalent(&db, &q).await;
    let before_metric_fingerprint = data
        .works
        .iter()
        .find(|w| w.work_ref == refs[10])
        .unwrap()
        .fingerprint
        .clone();
    fixture::submit_package(&db,"content_detail",json!({"contentExternalId":"discovery-w11"}),json!({"kind":"content_detail","sourceObject":{"platform":"xhs","type":"content","externalId":"discovery-w11"},"payload":{"title":"W11 实践记录","bodyText":"这是作品11的具体实践过程","authorId":"A8","authorName":"同名作者","likes":901,"publicCommentCount":0,"collects":0,"shares":0}})).await;
    let data = load(&db, &q).await.unwrap();
    let after_metric = data.works.iter().find(|w| w.work_ref == refs[10]).unwrap();
    assert_eq!(after_metric.likes, Some(901));
    assert_ne!(
        after_metric.fingerprint, before_metric_fingerprint,
        "a new admitted source version has different precise citations even when its text is unchanged"
    );
    assert!(
        after_metric
            .fragments
            .iter()
            .any(|f| f.field == "body" && f.text == "这是作品11的具体实践过程")
    );
    for (i, (_, _, relevance, personal)) in fixture.iter().enumerate() {
        let w = data.works.iter().find(|w| w.work_ref == refs[i]).unwrap();
        let ids: Vec<_> = w.fragments.iter().map(|f| &f.fragment_id).take(1).collect();
        let result = json!({"relevance":{"value":relevance,"reason":"合成依据","evidenceFragmentIds":ids},"traits":{"personal_experience":{"value":if *personal{"yes"}else{"no"},"reason":"合成依据","evidenceFragmentIds":ids}},"topicHints":[]});
        research::seed_work(&db, D, w.work_ref, &w.fingerprint, result).await;
    }
    for author in [1, 2] {
        let key = format!("A{author}");
        let supporting = data
            .works
            .iter()
            .find(|w| w.work_ref == refs[if author == 1 { 0 } else { 2 }])
            .unwrap()
            .fragments[0]
            .fragment_id
            .clone();
        sqlx::query("INSERT INTO linggan_creator_author_override(domain_ref,platform,author_external_id,manual_overrides) VALUES($1,'xhs',$2,$3)").bind(D).bind(key).bind(json!({"focus":{"value":{"value":"vertical_tendency"},"supportFragmentIds":[supporting],"actor":"fixture","at":"2026-10-08"}})).execute(db.pool()).await.unwrap();
    }
    for (author, domain, state) in [
        (1, D, "archived"),
        (4, OTHER, "dismissed"),
        (7, D, "paused"),
    ] {
        let target = Uuid::new_v4();
        sqlx::query("INSERT INTO collection_observation_target(target_ref,platform,target_kind,identity_key,source,lifecycle_state) VALUES($1,'xhs','creator',$2,'manual',$3)").bind(target).bind(format!("A{author}")).bind(state).execute(db.pool()).await.unwrap();
        sqlx::query(
            "INSERT INTO observation_domain_target(domain_ref,target_ref,role) VALUES($1,$2,$3)",
        )
        .bind(domain)
        .bind(target)
        .bind(if author == 7 { "reference" } else { "primary" })
        .execute(db.pool())
        .await
        .unwrap();
    }
    let a1_target:Uuid=sqlx::query_scalar("SELECT target_ref FROM collection_observation_target WHERE platform='xhs' AND target_kind='creator' AND identity_key='A1'").fetch_one(db.pool()).await.unwrap();
    let source_package:Uuid=sqlx::query_scalar("SELECT package_ref FROM linggan_material_domain_usage WHERE content_public_ref=$1 AND domain_ref=$2").bind(refs[0]).bind(D).fetch_one(db.pool()).await.unwrap();
    for role in ["primary", "reference"] {
        let request = Uuid::new_v4();
        sqlx::query("INSERT INTO collection_acquisition_request(request_ref,target_ref,domain_ref,observation_role,lane,purpose,requested_by) VALUES($1,$2,$3,$4,'deep_archive','duplicate usage fixture','person')").bind(request).bind(a1_target).bind(D).bind(role).execute(db.pool()).await.unwrap();
        sqlx::query("INSERT INTO linggan_material_domain_usage(usage_ref,content_public_ref,domain_ref,role,basis_kind,request_ref,package_ref) VALUES($1,$2,$3,$4,'admission_reuse',$5,$6)").bind(Uuid::new_v4()).bind(refs[0]).bind(D).bind(role).bind(request).bind(source_package).execute(db.pool()).await.unwrap();
    }
    let data = load(&db, &q).await.unwrap();
    let a = aggregate(&data, &q);
    for scope in [
        json!({"domain":D}),
        json!({"domain":D,"usageRole":"reference"}),
        json!({"domain":D,"relevance":"related","traits":"personal_experience","minLikes":1000}),
        json!({"domain":D,"sort":"high_likes"}),
        json!({"domain":D,"sort":"viral_works","observation":"outside"}),
        json!({"domain":D,"focus":"vertical_tendency"}),
        json!({"domain":D,"searchMode":"work","query":"实践"}),
        json!({"domain":D,"searchMode":"author","query":"同名"}),
        json!({"domain":D,"page":1,"pageSize":25}),
    ] {
        list_read::assert_equivalent(&db, &serde_json::from_value(scope).unwrap()).await;
    }
    assert_eq!(
        data.works.len(),
        12,
        "repeated primary usage cannot duplicate a canonical work"
    );
    let mut reference_scope = q.base();
    reference_scope.usage_role = "reference".into();
    let reference = aggregate(
        &load(&db, &reference_scope).await.unwrap(),
        &reference_scope,
    );
    assert_eq!(reference["stats"]["works"], 1);
    assert_eq!(reference["stats"]["authors"], 1);
    assert_eq!(a["stats"]["authors"], 8);
    assert_eq!(a["stats"]["works"], 12);
    assert_eq!(a["stats"]["unknownAuthorWorks"], 1);
    assert_eq!(a["stats"]["relatedAuthors"], 7);
    assert_eq!(a["stats"]["vertical"], 2);
    assert_eq!(a["stats"]["personal"], 4);
    assert_eq!(a["stats"]["outside"], 6);
    assert_eq!(a["stats"]["outsideViral"], 3);
    assert_eq!(a["stats"]["unknownDateWorks"], 12);
    let mut other_only = q.base();
    other_only.observation = Some("other_domains_only".into());
    assert_eq!(aggregate(&data, &other_only)["total"], 1);
    assert_eq!(
        aggregate(&data, &other_only)["items"][0]["authorExternalId"],
        "A4"
    );
    let mut related_sort = q.base();
    related_sort.sort = "related_works".into();
    assert_eq!(
        aggregate(&data, &related_sort)["items"][0]["authorExternalId"],
        "A1"
    );
    let mut viral_sort = q.base();
    viral_sort.sort = "viral_works".into();
    assert_eq!(
        aggregate(&data, &viral_sort)["items"][0]["matchedViralWorkCount"],
        1
    );
    let mut high_sort = q.base();
    high_sort.sort = "high_likes".into();
    let high_rows = aggregate(&data, &high_sort);
    let a1_high = high_rows["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["authorExternalId"] == "A1")
        .unwrap();
    assert_eq!(
        a1_high["representatives"][0]["workRef"],
        refs[0].to_string(),
        "high-like sort must lead with that author's highest-like matched work"
    );
    let a3_high = high_rows["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["authorExternalId"] == "A3")
        .unwrap();
    assert_eq!(a3_high["candidateHighLikeCount"], 40);
    assert_eq!(
        a3_high["representatives"][0]["workRef"],
        refs[4].to_string(),
        "unrelated 9000-like work cannot represent a 40-like high-like candidate"
    );
    let a3_viral = aggregate(&data, &viral_sort)["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["authorExternalId"] == "A3")
        .unwrap()
        .clone();
    assert_eq!(a3_viral["matchedViralWorkCount"], 0);
    assert_eq!(
        a3_viral["representatives"][0]["workRef"],
        refs[4].to_string(),
        "when no viral candidate exists, relevance fallback must outrank unrelated likes"
    );
    let mut recent_with_high = q.base();
    recent_with_high.high_likes = true;
    recent_with_high.sort = "recent".into();
    assert_eq!(
        aggregate(&data, &recent_with_high)["items"][0]["authorExternalId"],
        "A8",
        "an explicit recent sort must win over the high-like filter"
    );
    let mut recent_with_viral = q.base();
    recent_with_viral.viral = true;
    recent_with_viral.sort = "recent".into();
    assert_eq!(
        aggregate(&data, &recent_with_viral)["items"][0]["authorExternalId"],
        "A5",
        "an explicit recent sort must win over the viral filter"
    );
    research::replace_hints(
        &db,
        D,
        refs[2],
        json!([{"text":"具体方向","evidenceFragmentIds":[]}]),
    )
    .await;
    let topic_data = load(&db, &q).await.unwrap();
    let mut hint_scope = q.base();
    hint_scope.topic_hint = Some("具体方向".into());
    assert_eq!(aggregate(&topic_data, &hint_scope)["total"], 1);
    assert_eq!(
        aggregate(&topic_data, &hint_scope)["items"][0]["authorExternalId"],
        "A2"
    );
    assert_eq!(
        linggan_evidence::creator_discovery::matching_work_refs(&topic_data, &hint_scope),
        vec![refs[2]]
    );
    let hint_work = topic_data
        .works
        .iter()
        .find(|w| w.work_ref == refs[2])
        .unwrap();
    assert!(hint_work.analysis["resultAtDisplay"].is_string());
    assert_eq!(
        hint_work.analysis["supportFragments"][0]["workRef"],
        refs[2].to_string()
    );
    for (work, hints) in [
        (refs[0], r#"[{"text":"方向 A"},{"text":"方向 B"}]"#),
        (refs[1], r#"[{"text":"方向 C"}]"#),
    ] {
        research::replace_hints(&db, D, work, serde_json::from_str(hints).unwrap()).await;
    }
    let multi_hint_data = load(&db, &q).await.unwrap();
    let a1_global = aggregate(&multi_hint_data, &q)["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["authorExternalId"] == "A1")
        .unwrap()
        .clone();
    assert_eq!(a1_global["topicHints"], json!(["方向 A", "方向 B"]));
    let mut third_hint = q.base();
    third_hint.topic_hint = Some("方向 C".into());
    let a1_selected = aggregate(&multi_hint_data, &third_hint);
    assert_eq!(a1_selected["total"], 1);
    assert_eq!(
        a1_selected["items"][0]["topicHints"][0], "方向 C",
        "the exact matched phrase cannot disappear behind the global two-phrase summary"
    );
    assert_eq!(
        a1_selected["items"][0]["representatives"][0]["workRef"],
        refs[1].to_string()
    );
    assert_ne!(a["items"][0]["creatorKey"], a["items"][1]["creatorKey"]);
    let same_name = a["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["displayName"] == "同名作者")
        .count();
    assert_eq!(
        same_name, 2,
        "same display name cannot merge stable author IDs"
    );
    let explicit: EvidenceQuery = serde_json::from_value(json!({"domainRef":D,"publicRefs":[refs[2],refs[0],refs[2]],"scope":"all_accepted_material","window":"latest_accepted_discovery","sort":"latest_discovery"})).unwrap();
    let hydrated = read_work_resources(&db, &explicit).await.unwrap();
    assert_eq!(
        hydrated.items.len(),
        2,
        "duplicate public refs hydrate one canonical work"
    );
    assert!(
        hydrated
            .items
            .iter()
            .any(|item| item.identity.public_ref == refs[2])
    );
    let unrestricted:EvidenceQuery=serde_json::from_value(json!({"domainRef":D,"publicRefs":[refs[2]],"restriction":"UNRESTRICTED","scope":"all_accepted_material","window":"latest_accepted_discovery","sort":"latest_discovery"})).unwrap();
    assert!(
        read_work_resources(&db, &unrestricted)
            .await
            .unwrap()
            .items
            .is_empty(),
        "each explicit ref must pass the current restriction filter"
    );
    let foreign: EvidenceQuery = serde_json::from_value(json!({"domainRef":OTHER,"publicRefs":[refs[2]],"scope":"all_accepted_material","window":"latest_accepted_discovery","sort":"latest_discovery"})).unwrap();
    assert!(
        read_work_resources(&db, &foreign)
            .await
            .unwrap()
            .items
            .is_empty(),
        "explicit refs must retain the domain gate"
    );
    for extra in [
        json!({"sort":"relevance"}),
        json!({"window":"last_30_days"}),
        json!({"text":"实践"}),
    ] {
        let mut value = json!({"domainRef":D,"publicRefs":[refs[2]],"scope":"all_accepted_material","window":"latest_accepted_discovery","sort":"latest_discovery"});
        value
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let unsupported: EvidenceQuery = serde_json::from_value(value).unwrap();
        assert!(
            read_work_resources(&db, &unsupported).await.is_err(),
            "batch must not silently ignore filters or sort"
        );
    }
    let too_many:EvidenceQuery=serde_json::from_value(json!({"domainRef":D,"publicRefs":vec![refs[0];101],"scope":"all_accepted_material","window":"latest_accepted_discovery","sort":"latest_discovery"})).unwrap();
    assert!(read_work_resources(&db, &too_many).await.is_err());
    q.observation = Some("outside".into());
    q.viral = true;
    q.traits = Some("personal_experience".into());
    let matched = aggregate(&data, &q);
    assert_eq!(matched["total"], 2);
    q.creator_key = Some(creator_key("xhs", "A2"));
    let query:EvidenceQuery=serde_json::from_value(json!({"domainRef":D,"creatorScope":q,"scope":"all_accepted_material","window":"latest_accepted_discovery","sort":"latest_discovery"})).unwrap();
    let back = read_work_resources(&db, &query).await.unwrap();
    assert_eq!(back.items.len(), 1);
    assert_eq!(back.items[0].identity.public_ref, refs[2]);
    let mut author_search = q.base();
    author_search.query = Some("同名作者".into());
    let search_query:EvidenceQuery=serde_json::from_value(json!({"domainRef":D,"creatorScope":author_search,"scope":"all_accepted_material","window":"latest_accepted_discovery","sort":"latest_discovery"})).unwrap();
    let search_back = read_work_resources(&db, &search_query).await.unwrap();
    assert_eq!(
        search_back.items.len(),
        3,
        "author search backlink must include only the two stable authors sharing that name"
    );
    assert!(
        search_back
            .items
            .iter()
            .all(|item| [refs[2], refs[3], refs[10]].contains(&item.identity.public_ref))
    );
    let key = creator_key("xhs", "A2");
    let (one, two) = tokio::join!(
        register_discovered_creator(&db, D, &key, "primary"),
        register_discovered_creator(&db, D, &key, "primary")
    );
    let one = one.unwrap();
    let two = two.unwrap();
    assert_eq!(one["targetRef"], two["targetRef"]);
    assert_eq!(one["collectionRequested"], false);
    let paused = register_discovered_creator(&db, D, &creator_key("xhs", "A7"), "primary")
        .await
        .unwrap();
    assert_eq!(paused["lifecycleState"], "paused");
    assert_eq!(paused["created"], false);
    assert_eq!(paused["relationshipAdded"], false);
    let paused_role: String = sqlx::query_scalar(
        "SELECT role FROM observation_domain_target WHERE domain_ref=$1 AND target_ref=$2",
    )
    .bind(D)
    .bind(
        paused["targetRef"]
            .as_str()
            .unwrap()
            .parse::<Uuid>()
            .unwrap(),
    )
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(
        paused_role, "reference",
        "idempotent registration must preserve an existing role"
    );
    q = q.base();
    let after = aggregate(&load(&db, &q).await.unwrap(), &q);
    assert_eq!(after["stats"]["outside"], 5);
    assert_eq!(after["stats"]["outsideViral"], 2);
    assert_eq!(after["stats"]["authors"], 8);
    sqlx::query("UPDATE observation_domain SET status='paused' WHERE domain_ref=$1")
        .bind(OTHER)
        .execute(db.pool())
        .await
        .unwrap();
    let a4_before = load(&db, &q).await.unwrap();
    let a4 = a4_before
        .works
        .iter()
        .find(|w| w.author_external_id.as_deref() == Some("A4"))
        .unwrap();
    assert_eq!(a4.observation["hasOtherPrimaryDomain"], true);
    assert_eq!(a4.observation["lifecycleState"], "dismissed");
    let a4_key = creator_key("xhs", "A4");
    let conflict = register_discovered_creator(&db, D, &a4_key, "primary")
        .await
        .unwrap_err();
    assert_eq!(
        conflict.to_string(),
        "active_primary_domain_conflict",
        "a paused other domain still owns the primary relation"
    );
    let reference_receipt = register_discovered_creator(&db, D, &a4_key, "reference")
        .await
        .unwrap();
    assert_eq!(reference_receipt["usageRole"], "reference");
    assert_eq!(reference_receipt["lifecycleState"], "dismissed");
    assert_eq!(reference_receipt["monitoringEnabled"], false);
    let mut dismissed_scope = q.base();
    dismissed_scope.observation = Some("dismissed".into());
    let dismissed_data = load(&db, &dismissed_scope).await.unwrap();
    assert_eq!(aggregate(&dismissed_data, &dismissed_scope)["total"], 1);
    assert_eq!(
        aggregate(&dismissed_data, &dismissed_scope)["items"][0]["authorExternalId"],
        "A4"
    );
    let repeated = register_discovered_creator(&db, D, &a4_key, "primary")
        .await
        .unwrap();
    assert_eq!(
        repeated["usageRole"], "reference",
        "replay cannot silently promote an existing relation"
    );
    let jobs: i64 = sqlx::query_scalar("SELECT count(*) FROM collection_work_order")
        .fetch_one(db.pool())
        .await
        .unwrap();
    assert_eq!(jobs, 0);
    sqlx::query(
        "UPDATE linggan_creator_discovery_threshold SET like_threshold=NULL WHERE domain_ref=$1",
    )
    .bind(D)
    .execute(db.pool())
    .await
    .unwrap();
    let no_rule = load(&db, &q).await.unwrap();
    assert!(aggregate(&no_rule, &q)["stats"]["outsideViral"].is_null());
    let mut unavailable_viral_sort = q.base();
    unavailable_viral_sort.sort = "viral_works".into();
    assert_eq!(
        load(&db, &unavailable_viral_sort)
            .await
            .unwrap_err()
            .to_string(),
        "viral_threshold_unset"
    );
    q.high_likes = true;
    q.observation = Some("outside".into());
    q.sort = "high_likes".into();
    let high = aggregate(&no_rule, &q);
    assert_eq!(high["items"][0]["authorExternalId"], "A6");
    assert_eq!(high["items"][0]["candidateHighLikeCount"], 8000);
    // Exact deep links must never silently turn an invalid key into an all-library response.
    q.creator_key = Some("xhs:bad!".into());
    assert!(load(&db, &q).await.is_err());
    sqlx::query("ALTER TABLE collection_observation_target RENAME TO collection_observation_target_unavailable")
        .execute(db.pool()).await.unwrap();
    let partial_scope = q.base();
    let partial = load(&db, &partial_scope).await.unwrap();
    let partial_rows = aggregate(&partial, &partial_scope);
    assert_eq!(partial_rows["observationLookupState"], "unavailable");
    assert!(partial_rows["stats"]["outside"].is_null());
    assert!(partial_rows["stats"]["outsideViral"].is_null());
    assert!(partial_rows["items"][0]["observation"]["inCurrentDomain"].is_null());
    let mut unavailable_filter = partial_scope.clone();
    unavailable_filter.observation = Some("outside".into());
    assert!(
        load(&db, &unavailable_filter).await.is_err(),
        "unavailable observation filter cannot produce a false empty result"
    );
    for state in ["other_domains_only", "dismissed"] {
        unavailable_filter.observation = Some(state.into());
        assert!(
            load(&db, &unavailable_filter).await.is_err(),
            "unknown target relationships cannot be treated as a known state"
        );
    }
    sqlx::query("ALTER TABLE collection_observation_target_unavailable RENAME TO collection_observation_target")
        .execute(db.pool()).await.unwrap();
    sqlx::query("ALTER TABLE collection_monitor_rule_revision RENAME TO collection_monitor_rule_revision_unavailable")
        .execute(db.pool()).await.unwrap();
    let target_count_before: i64 =
        sqlx::query_scalar("SELECT count(*) FROM collection_observation_target")
            .fetch_one(db.pool())
            .await
            .unwrap();
    assert!(
        register_discovered_creator(&db, D, &creator_key("xhs", "A5"), "primary")
            .await
            .is_err()
    );
    let target_count_after: i64 =
        sqlx::query_scalar("SELECT count(*) FROM collection_observation_target")
            .fetch_one(db.pool())
            .await
            .unwrap();
    assert_eq!(
        target_count_before, target_count_after,
        "unknown observation state must block registration"
    );
    sqlx::query("ALTER TABLE collection_monitor_rule_revision_unavailable RENAME TO collection_monitor_rule_revision")
        .execute(db.pool()).await.unwrap();
    for (id, author, likes, date, epoch) in [
        (
            "discovery-w1",
            "A1",
            1600,
            "2026-01-10T00:00:00Z",
            1768003200000_i64,
        ),
        (
            "discovery-w2",
            "A1",
            50,
            "2026-08-25T00:00:00Z",
            1787616000000_i64,
        ),
    ] {
        fixture::submit_package(&db,"content_detail",json!({"contentExternalId":id}),json!({"kind":"content_detail","sourceObject":{"platform":"xhs","type":"content","externalId":id},"payload":{"title":format!("{id} 时间反例"),"bodyText":"亲历时间反例","authorId":author,"likes":likes,"publishedAt":epoch,"publishedAtText":date,"publishedAtSourceField":"publishTime","publishedAtSourceKind":"platform_epoch"}})).await;
    }
    sqlx::query(
        "UPDATE linggan_creator_discovery_threshold SET like_threshold=1000 WHERE domain_ref=$1",
    )
    .bind(D)
    .execute(db.pool())
    .await
    .unwrap();
    let mut recent = q.base();
    recent.published_from = Some("2026-08-24".into());
    recent.published_to = Some("2026-08-27".into());
    recent.viral = true;
    recent.creator_key = Some(creator_key("xhs", "A1"));
    let recent_data = load(&db, &recent).await.unwrap();
    assert_eq!(
        aggregate(&recent_data, &recent)["total"],
        0,
        "recent low-like work cannot borrow an older viral work"
    );
    let changed = load(&db, &q.base()).await.unwrap();
    list_read::assert_equivalent(&db, &q.base()).await;
    let a1 = changed
        .works
        .iter()
        .find(|w| w.author_external_id.as_deref() == Some("A1"))
        .unwrap();
    assert_eq!(
        a1.author_analysis["manual"]["focus"]["value"]["value"], "unknown",
        "changed source text invalidates the old positive support without altering the stored row"
    );
    assert_eq!(
        a1.author_analysis["manual"]["focus"]["supportUnavailable"],
        true
    );
    let stored:serde_json::Value=sqlx::query_scalar("SELECT manual_overrides FROM linggan_creator_author_override WHERE domain_ref=$1 AND author_external_id='A1'").bind(D).fetch_one(db.pool()).await.unwrap();
    assert_eq!(
        stored["focus"]["value"]["value"], "vertical_tendency",
        "the manual record remains available for review"
    );
    println!(
        "CREATOR-DISCOVERY fixture: 8 authors / 12 works / 1 unknown identity; 2 same-work personal viral; concurrent registration unique; no WorkOrder; null policy verified"
    );
}

#[tokio::test]
#[ignore = "isolated PostgreSQL proof only"]
async fn profile_only_author_uses_the_shared_as_of_owner() {
    let db = fixture::proof_database("creator_discovery_profile_owner").await;
    let id = "creator-profile-only-work";
    let package=fixture::submit_package(&db,"profile_discovery",json!({"authorExternalId":"ProfileAuthor"}),json!({"kind":"profile_discovery_card","resultPosition":1,"sourceObject":{"platform":"xhs","type":"content","externalId":id},"payload":{"title":"主页发现的作品"}})).await;
    let work: Uuid = sqlx::query_scalar(
        "SELECT public_ref FROM linggan_material_content WHERE content_external_id=$1",
    )
    .bind(id)
    .fetch_one(db.pool())
    .await
    .unwrap();
    sqlx::query("INSERT INTO linggan_material_domain_usage(usage_ref,content_public_ref,domain_ref,role,basis_kind,package_ref) VALUES($1,$2,$3,'primary','legacy_domain_migration',$4)").bind(Uuid::new_v4()).bind(work).bind(D).bind(package).execute(db.pool()).await.unwrap();
    let q: CreatorScope = serde_json::from_value(json!({"domain":D})).unwrap();
    let data = load(&db, &q).await.unwrap();
    let current = data.works.iter().find(|w| w.work_ref == work).unwrap();
    assert_eq!(current.author_external_id.as_deref(), Some("ProfileAuthor"));
    assert_eq!(
        current.acquisition_kind, "limited_domain_sample",
        "a profile package without a domain WorkOrder cannot claim broad acquisition"
    );
    let view:(String,String)=sqlx::query_as("SELECT author_external_id,attribution_source FROM linggan_material_content_author WHERE content_public_ref=$1").bind(work).fetch_one(db.pool()).await.unwrap();
    assert_eq!(view, ("ProfileAuthor".into(), "profile_discovery".into()));
    let direct:(String,String)=sqlx::query_as("SELECT author_external_id,attribution_source FROM linggan_material_content_author_at($1,scope_001_now())").bind(work).fetch_one(db.pool()).await.unwrap();
    assert_eq!(direct, view);
    let too_early: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM linggan_material_content_author_at($1,'2026-01-01'::timestamptz)",
    )
    .bind(work)
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(
        too_early, 0,
        "the shared owner must not expose future accepted packages in an older read"
    );
    assert!(work_resource_schema_is_ready(&db).await.unwrap());
    sqlx::query(
        "DELETE FROM linggan_local_schema_migration WHERE migration_id='0115_creator_discovery'",
    )
    .execute(db.pool())
    .await
    .unwrap();
    assert!(
        !work_resource_schema_is_ready(&db).await.unwrap(),
        "shared Work Resource must report unready without its author owner migration"
    );
    sqlx::query("INSERT INTO linggan_local_schema_migration(migration_id,migration_sha256) VALUES('0115_creator_discovery','b935e46868c90819235981749a680ff1a5ae9eb0d5ba69cb9d51e5521c4aed7c')").execute(db.pool()).await.unwrap();
    let detail=fixture::submit_package(&db,"content_detail",json!({"contentExternalId":id}),json!({"kind":"content_detail","sourceObject":{"platform":"xhs","type":"content","externalId":id},"payload":{"title":"详情作者","authorId":"DetailAuthor","authorName":"详情作者"}})).await;
    assert_ne!(detail, package);
    let updated = load(&db, &q).await.unwrap();
    assert_eq!(
        updated
            .works
            .iter()
            .find(|w| w.work_ref == work)
            .unwrap()
            .author_external_id
            .as_deref(),
        Some("DetailAuthor")
    );
    let view:(String,String)=sqlx::query_as("SELECT author_external_id,attribution_source FROM linggan_material_content_author WHERE content_public_ref=$1").bind(work).fetch_one(db.pool()).await.unwrap();
    assert_eq!(view, ("DetailAuthor".into(), "content_detail".into()));
}
