//! Synthetic PostgreSQL proofs for the sole full-note dossier contract.
use linggan_evidence::{research_dossier as dossier, *};
use linggan_storage_postgres::Database;
use serde_json::{Value, json};
use uuid::Uuid;
#[allow(unused_imports)]
use crate::research_dossier_fixture as support;
use support::{DOMAIN, fixture};
#[allow(unused_imports)]
use crate::standard_dossier_fixture as standard;

async fn counts(db: &Database) -> Value {
    sqlx::query_scalar("SELECT jsonb_build_array((SELECT count(*) FROM linggan_media_processing_job),(SELECT count(*) FROM linggan_media_materialization),(SELECT count(*) FROM linggan_media_derivative),(SELECT count(*) FROM linggan_runtime_capture_package),(SELECT count(*) FROM linggan_material_reading),(SELECT count(*) FROM linggan_material_reading_selection),(SELECT count(*) FROM linggan_model_invocation))")
        .fetch_one(db.pool()).await.unwrap()
}

async fn raw_detail(db: &Database, id: &str, payload: Value) -> (Uuid, Uuid) {
    let package = fixture::submit_package(db,"content_detail",json!({"contentExternalId":id}),json!({"kind":"content_detail","sourceObject":{"platform":"xhs","type":"content","externalId":id},"payload":payload})).await;
    let work = sqlx::query_scalar(
        "SELECT public_ref FROM linggan_material_content WHERE content_external_id=$1",
    )
    .bind(id)
    .fetch_one(db.pool())
    .await
    .unwrap();
    (work, package)
}

async fn detail(db: &Database, id: &str, payload: Value) -> Uuid {
    let (work, package) = raw_detail(db, id, payload).await;
    support::register_research_use(db, work, package).await;
    work
}

#[tokio::test]
#[ignore = "isolated PostgreSQL proof"]
async fn admitted_detail_without_research_use_stays_out_of_dossiers() {
    let db = fixture::proof_database("dossier_unscoped").await;
    let (work, _) = raw_detail(&db, "unscoped", json!({"bodyText":"仅有采集回执"})).await;
    assert!(dossier::read(&db, work).await.unwrap().is_none());
    let recaptured = detail(&db, "unscoped", json!({"bodyText":"已登记研究用途"})).await;
    assert_eq!(recaptured, work);
    assert!(dossier::read(&db, work).await.unwrap().is_some());
}

fn material<'a>(read: &'a dossier::ResearchDossier, kind: &str) -> &'a Value {
    read.materials.iter().find(|m| m["kind"] == kind).unwrap()
}

#[tokio::test]
#[ignore = "isolated PostgreSQL proof"]
async fn full_dossier_is_read_only_and_all_consumers_receive_complete_blocks() {
    let db = fixture::proof_database("dossier_v2_full").await;
    let work = support::work(&db).await;
    support::current_image_reading(&db).await;
    let before = counts(&db).await;
    let read = dossier::read(&db, work).await.unwrap().unwrap();
    assert_eq!(read.contract, "research-dossier.v2");
    assert!(
        read.fragments
            .iter()
            .any(|f| f.field == "body" && f.text.ends_with("结尾不能丢失🙂"))
    );
    assert!(
        read.fragments
            .iter()
            .any(|f| f.field == "ocr" && f.text == "用途不清的背景文字")
    );
    assert_eq!(material(&read, "image")["page"], 1);
    assert_eq!(
        material(&read, "image")["blocks"].as_array().unwrap().len(),
        6
    );
    assert_eq!(read.coverage["imageInventory"]["expectedPages"], 1);
    assert_eq!(read.coverage["imageInventory"]["processedPages"], 1);
    let public = serde_json::to_value(&read).unwrap();
    for field in [
        "fragments",
        "media",
        "metadata",
        "inputs",
        "markdown",
        "sections",
    ] {
        assert!(public.get(field).is_none(), "no duplicated public {field}");
    }
    let text = public.to_string();
    assert_eq!(text.matches("结尾不能丢失🙂").count(), 1);
    assert!(!text.contains("rawText") && !text.contains("storageKey"));
    let markdown = dossier::markdown(&read);
    assert_eq!(markdown.matches("结尾不能丢失🙂").count(), 1);
    assert!(markdown.contains("用途不清的背景文字"));
    let loaded = creator_discovery::load_topic_materials_for_works(&db, DOMAIN, &[work])
        .await
        .unwrap();
    assert_eq!(
        serde_json::to_value(&loaded.works[0].fragments).unwrap(),
        serde_json::to_value(&read.fragments).unwrap()
    );
    let scope = serde_json::from_value(json!({"domain":DOMAIN})).unwrap();
    let creators = creator_discovery::load(&db, &scope).await.unwrap();
    assert_eq!(
        serde_json::to_value(&creators.works[0].fragments).unwrap(),
        serde_json::to_value(&read.fragments).unwrap()
    );
    assert_eq!(
        before,
        counts(&db).await,
        "reads cannot create recognition, normalization, selection or provider work"
    );
    assert_eq!(
        read.revision,
        dossier::read(&db, work).await.unwrap().unwrap().revision
    );
    assert_eq!(
        dossier::read_at(&db, work, Some(&read.as_of))
            .await
            .unwrap()
            .unwrap()
            .materials,
        read.materials
    );
}

#[tokio::test]
#[ignore = "isolated PostgreSQL proof"]
async fn native_text_has_no_size_ceiling_and_history_keeps_original_structure() {
    let db = fixture::proof_database("dossier_v2_native").await;
    let long = format!("{}不得遗漏尾部🙂", "不是结论。".repeat(25000));
    let body = format!(
        "# 原文小标题\n\n{long}\n\n- 第一个条件\n- 第一个条件\n\n| 文件 | 判断 |\n| --- | --- |\n| C:\\notes | 不成立 |\n\n> 他人引述，不代表作者意见"
    );
    let work = detail(
        &db,
        "native",
        json!({"title":"平台标题","bodyText":body,"hashtags":["#A","#B","#A"]}),
    )
    .await;
    let first = dossier::read(&db, work).await.unwrap().unwrap();
    let blocks = material(&first, "body")["blocks"].as_array().unwrap();
    assert_eq!(blocks[1]["text"], long);
    assert_eq!(blocks[2]["items"], json!(["第一个条件", "第一个条件"]));
    assert_eq!(blocks[3]["rows"], json!([["C:\\notes", "不成立"]]));
    assert_eq!(blocks[4]["kind"], "quote");
    assert_eq!(
        material(&first, "tags")["blocks"][0]["items"],
        json!(["#A", "#B", "#A"])
    );
    detail(
        &db,
        "native",
        json!({"title":"平台标题","bodyText":"后续版本，旧段落不再出现"}),
    )
    .await;
    let current = dossier::read(&db, work).await.unwrap().unwrap();
    assert_ne!(first.revision, current.revision);
    assert!(
        !serde_json::to_string(&current)
            .unwrap()
            .contains("不得遗漏尾部")
    );
    let frozen = dossier::read_at(&db, work, Some(&first.as_of))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(frozen.materials, first.materials);
    let reading = material(&first, "body")["currentRevisionRef"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let exact = dossier::read_version(&db, work, reading)
        .await
        .unwrap()
        .unwrap()
        .material;
    assert_eq!(exact["blocks"], material(&first, "body")["blocks"]);
    assert!(
        dossier::read_at(&db, work, Some("2999-01-01T00:00:00Z"))
            .await
            .is_err()
    );
}

#[tokio::test]
#[ignore = "isolated PostgreSQL proof"]
async fn empty_native_source_unknown_inventory_and_numeric_titles_are_distinct() {
    let db = fixture::proof_database("dossier_v2_unknown").await;
    let missing = detail(&db, "missing", json!({"title":"仅有标题"})).await;
    let empty = detail(&db, "empty", json!({"title":"空正文","bodyText":""})).await;
    let missing = dossier::read(&db, missing).await.unwrap().unwrap();
    let empty = dossier::read(&db, empty).await.unwrap().unwrap();
    assert_eq!(material(&missing, "body")["sourceState"], "not_acquired");
    assert_eq!(material(&empty, "body")["sourceState"], "known_empty");
    assert!(missing.coverage["imageInventory"]["expectedPages"].is_null());
    assert_eq!(
        missing.coverage["sources"]["audio"]["state"],
        "not_acquired"
    );
    assert!(missing.metadata["interaction"]["likes"]["value"].is_null());
    for (id, title, likes, native, expected) in [
        ("count", "53", 53, None, None),
        ("native-number", "53", 53, Some("53"), Some("53")),
        ("number-title", "1984", 12, None, Some("1984")),
    ] {
        fixture::submit_package(&db,"profile_discovery",json!({"authorExternalId":"synthetic-author"}),json!({"kind":"profile_discovery_card","resultPosition":1,"sourceObject":{"platform":"xhs","type":"content","externalId":id},"payload":{"title":title,"likeCount":likes}})).await;
        let work = detail(
            &db,
            id,
            json!({"title":native,"bodyText":"合成正文","likedCount":999}),
        )
        .await;
        let read = dossier::read(&db, work).await.unwrap().unwrap();
        assert_eq!(read.note["platformTitle"].as_str(), expected);
        assert_eq!(read.metadata["interaction"]["likes"]["value"], 999);
    }
}

async fn observe_images(
    db: &Database,
    id: &str,
    total: u32,
    slots: &[(&str, u32, char)],
) -> Vec<Uuid> {
    let target = json!({"contentExternalId":id,"imageInventory":{"state":"complete","source":"platform_image_list","expectedPages":total}});
    let observations: Vec<_> = slots.iter().map(|_| Uuid::new_v4()).collect();
    let records=slots.iter().zip(&observations).map(|((role,page,_),observation)|{
        let mut slot=json!({"role":role,"ordinal":page});
        if *role=="image" {slot["displayOrdinal"]=json!(page);slot["displayOrderBasis"]=json!("platform_explicit");}
        let uri=format!("https://media.example/{id}/{role}/{page}.jpg");
        json!({"kind":"media_slot","slotKey":format!("xhs:{id}:{role}:{page}"),"observationRef":observation,"slot":slot,"observation":{"externalUri":uri,"candidateUris":[uri],"observedAt":"2026-10-14T00:00:00Z"},"sourceObject":{"platform":"xhs","type":"content","externalId":id}})
    }).collect();
    fixture::submit_custom_package(db,"xhs",&["media_slots"],json!({"contentExternalId":id}),"media_slots","xhs",json!({"target":target,"layers":[fixture::coverage_layer("media_slots",slots.len() as i64)]}),records).await;
    observations
}

async fn store_image(db: &Database, observation: Uuid, hash: char) -> Uuid {
    let hash = hash.to_string().repeat(64);
    admit_media_blob(
        db,
        observation,
        &hash,
        "image/jpeg",
        12,
        &format!("blobs/{hash}.jpg"),
    )
    .await
    .unwrap()
    .materialization_ref
}

async fn images(db: &Database, id: &str, total: u32, slots: &[(&str, u32, char)]) -> Vec<Uuid> {
    let observations = observe_images(db, id, total, slots).await;
    let mut sources = vec![];
    for ((_, _, hash), observation) in slots.iter().zip(observations) {
        sources.push(store_image(db, observation, *hash).await);
    }
    sources
}

#[tokio::test]
#[ignore = "isolated PostgreSQL proof"]
async fn replacement_image_manifest_waits_for_every_page_receipt() {
    let db = fixture::proof_database("dossier_image_version_cutover").await;
    let id = "image-cutover";
    let work = detail(&db, id, json!({"bodyText":"可供分析的正文"})).await;
    let previous = images(&db, id, 2, &[("image", 1, 'a'), ("image", 2, 'b')]).await;
    let slot = format!("xhs:{id}:image:1");
    let original = publish_image(
        &db,
        work,
        &slot,
        previous[0],
        "旧版图片文字",
        material_reading::Publication::Automatic {
            expected_current: None,
        },
    )
    .await;
    assert!(original.current);
    let new = observe_images(
        &db,
        id,
        3,
        &[("image", 1, 'c'), ("image", 2, 'd'), ("image", 3, 'e')],
    )
    .await;
    let page_one = store_image(&db, new[0], 'c').await;
    let page_three = store_image(&db, new[2], 'e').await;
    let staged_reading = publish_image(
        &db,
        work,
        &slot,
        page_one,
        "新版图片文字",
        material_reading::Publication::Automatic {
            expected_current: Some(original.reading_ref),
        },
    )
    .await;
    assert!(
        !staged_reading.current,
        "a reading from an unfinished replacement must not replace the displayed version"
    );
    // Model a selection written by the previous runtime before this fix.
    let mut legacy = db.pool().begin().await.unwrap();
    sqlx::query("UPDATE linggan_material_unit SET source_version=$1,current_reading_ref=$2,revision=revision+1,adoption='automatic',verification='unchecked',updated_at=scope_001_now() WHERE unit_ref=$3")
        .bind(page_one.to_string()).bind(staged_reading.reading_ref).bind(staged_reading.unit_ref).execute(&mut *legacy).await.unwrap();
    sqlx::query("INSERT INTO linggan_material_reading_selection(selection_ref,unit_ref,revision,event,source_version,source_state,reading_ref,page_ordinal,adoption,verification) SELECT gen_random_uuid(),unit_ref,revision,'automatic',source_version,source_state,current_reading_ref,page_ordinal,adoption,verification FROM linggan_material_unit WHERE unit_ref=$1")
        .bind(staged_reading.unit_ref).execute(&mut *legacy).await.unwrap();
    legacy.commit().await.unwrap();
    let staged = dossier::read(&db, work).await.unwrap().unwrap();
    let sources = |read: &dossier::ResearchDossier| {
        read.materials
            .iter()
            .filter(|material| material["purpose"] == "body_image")
            .map(|material| serde_json::from_value::<Uuid>(material["sourceRef"].clone()).unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(sources(&staged), previous);
    assert_eq!(staged.coverage["imageInventory"]["expectedPages"], 2);
    assert_eq!(staged.coverage["imageInventory"]["acquiredPages"], 2);
    assert!(
        staged.coverage["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|issue| issue["code"] == "image_update_pending")
    );
    assert!(
        !dossier::material_readiness(&staged)
            .gaps
            .iter()
            .any(|gap| gap.code == "image_update_pending"),
        "a pending replacement alone must not block analysis"
    );
    assert!(dossier::material_readiness(&staged).can_start());
    let old = staged
        .materials
        .iter()
        .find(|material| material["slotKey"] == slot)
        .unwrap();
    assert_eq!(old["currentRevisionRef"], json!(original.reading_ref));
    let old_unit: Uuid = old["ref"].as_str().unwrap().parse().unwrap();
    let correction = material_reading::ReviewReadingRequest {
        command_ref: Uuid::new_v4(),
        expected_current_revision_ref: Some(original.reading_ref),
        unit_ref: old_unit.to_string(),
        source_version: previous[0].to_string(),
        action: "edit".into(),
        actor: "synthetic-editor".into(),
        reason: "Correct the displayed version".into(),
        edited_blocks: Some(vec![
            json!({"kind":"paragraph","text":"已核对旧版文字","speaker":"unconfirmed"}),
        ]),
        verified: true,
        resolved_issue_keys: vec![],
    };
    material_reading::review_reading(&db, old_unit, &correction)
        .await
        .unwrap();
    let corrected = dossier::read(&db, work).await.unwrap().unwrap();
    assert!(
        corrected
            .materials
            .iter()
            .any(|item| item["slotKey"] == slot && item["blocks"][0]["text"] == "已核对旧版文字")
    );

    let page_two = store_image(&db, new[1], 'd').await;
    let current = dossier::read(&db, work).await.unwrap().unwrap();
    assert_eq!(sources(&current), vec![page_one, page_two, page_three]);
    assert_eq!(current.coverage["imageInventory"]["expectedPages"], 3);
    assert_eq!(current.coverage["imageInventory"]["acquiredPages"], 3);
    assert!(
        !current.coverage["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|issue| issue["code"] == "image_update_pending")
    );
    assert!(matches!(
        material_reading::review_reading(&db, old_unit, &correction).await,
        Err(material_reading::ReadingError::SourceChanged)
    ));
    let before_final_receipt = dossier::read_at(&db, work, Some(&staged.as_of))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(sources(&before_final_receipt), previous);
}

#[tokio::test]
#[ignore = "isolated PostgreSQL proof"]
async fn staged_image_reading_is_selected_after_the_complete_set_arrives() {
    let db = fixture::proof_database("dossier_image_deferred_selection").await;
    let id = "deferred-image";
    let work = detail(&db, id, json!({"bodyText":""})).await;
    let old = images(&db, id, 1, &[("image", 1, 'a')]).await;
    let slot = format!("xhs:{id}:image:1");
    let original = publish_image(
        &db,
        work,
        &slot,
        old[0],
        "旧版",
        material_reading::Publication::Automatic {
            expected_current: None,
        },
    )
    .await;
    let next = observe_images(&db, id, 2, &[("image", 1, 'b'), ("image", 2, 'c')]).await;
    let first = store_image(&db, next[0], 'b').await;
    let staged = publish_image(
        &db,
        work,
        &slot,
        first,
        "已完成的新图识读",
        material_reading::Publication::Automatic {
            expected_current: Some(original.reading_ref),
        },
    )
    .await;
    assert!(!staged.current);
    let before = dossier::read(&db, work).await.unwrap().unwrap();
    assert!(
        before.coverage["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|issue| issue["code"] == "image_update_pending")
    );
    assert_eq!(
        material(&before, "image")["currentRevisionRef"],
        json!(original.reading_ref)
    );

    let old_unit: Uuid = material(&before, "image")["ref"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    material_reading::review_reading(
        &db,
        old_unit,
        &material_reading::ReviewReadingRequest {
            command_ref: Uuid::new_v4(),
            expected_current_revision_ref: Some(original.reading_ref),
            unit_ref: old_unit.to_string(),
            source_version: old[0].to_string(),
            action: "edit".into(),
            actor: "synthetic-editor".into(),
            reason: "Correct the still displayed image".into(),
            edited_blocks: Some(vec![
                json!({"kind":"paragraph","text":"旧图人工校对","speaker":"unconfirmed"}),
            ]),
            verified: true,
            resolved_issue_keys: vec![],
        },
    )
    .await
    .unwrap();
    let edited = dossier::read(&db, work).await.unwrap().unwrap();
    assert_eq!(
        material(&edited, "image")["blocks"][0]["text"],
        "旧图人工校对"
    );
    let edited_reading: Uuid = material(&edited, "image")["currentRevisionRef"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();

    store_image(&db, next[1], 'c').await;
    let after = dossier::read(&db, work).await.unwrap().unwrap();
    assert_eq!(
        material(&after, "image")["currentRevisionRef"],
        json!(staged.reading_ref)
    );
    assert_eq!(
        material(&after, "image")["blocks"][0]["text"],
        "已完成的新图识读"
    );
    let old_edit_preserved: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM linggan_material_reading WHERE reading_ref=$1)",
    )
    .bind(edited_reading)
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert!(old_edit_preserved, "the old image edit remains in history");
    assert!(
        !after.coverage["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|issue| issue["code"] == "image_update_pending")
    );
    store_image(&db, next[1], 'c').await;
    let selection_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM linggan_material_reading_selection WHERE reading_ref=$1",
    )
    .bind(staged.reading_ref)
    .fetch_one(db.pool())
    .await
    .unwrap();
    assert_eq!(
        selection_count, 1,
        "replayed material admission cannot duplicate selection"
    );
}

async fn edit_displayed_image(db: &Database, work: Uuid, source: Uuid, current: Uuid) -> Uuid {
    let before = dossier::read(db, work).await.unwrap().unwrap();
    let unit: Uuid = material(&before, "image")["ref"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    material_reading::review_reading(
        db,
        unit,
        &material_reading::ReviewReadingRequest {
            command_ref: Uuid::new_v4(),
            expected_current_revision_ref: Some(current),
            unit_ref: unit.to_string(),
            source_version: source.to_string(),
            action: "edit".into(),
            actor: "synthetic-editor".into(),
            reason: "Correct the displayed image".into(),
            edited_blocks: Some(vec![
                json!({"kind":"paragraph","text":"旧图人工校对","speaker":"unconfirmed"}),
            ]),
            verified: true,
            resolved_issue_keys: vec![],
        },
    )
    .await
    .unwrap();
    let edited = dossier::read(db, work).await.unwrap().unwrap();
    material(&edited, "image")["currentRevisionRef"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap()
}

#[tokio::test]
#[ignore = "isolated PostgreSQL proof"]
async fn old_image_edit_during_recognition_does_not_hide_new_bytes() {
    for completes_first in [true, false] {
        let db = fixture::proof_database(if completes_first {
            "image_edit_early_ocr"
        } else {
            "image_edit_late_ocr"
        })
        .await;
        let id = if completes_first {
            "early-ocr"
        } else {
            "late-ocr"
        };
        let work = detail(&db, id, json!({"bodyText":""})).await;
        let old = images(&db, id, 1, &[("image", 1, 'a')]).await;
        let slot = format!("xhs:{id}:image:1");
        let original = publish_image(
            &db,
            work,
            &slot,
            old[0],
            "旧图",
            material_reading::Publication::Automatic {
                expected_current: None,
            },
        )
        .await;
        let next = observe_images(&db, id, 2, &[("image", 1, 'b'), ("image", 2, 'c')]).await;
        let first = store_image(&db, next[0], 'b').await;
        let edited = edit_displayed_image(&db, work, old[0], original.reading_ref).await;
        if !completes_first {
            store_image(&db, next[1], 'c').await;
        }
        let reading = publish_image(
            &db,
            work,
            &slot,
            first,
            "新图识读",
            material_reading::Publication::Automatic {
                expected_current: Some(original.reading_ref),
            },
        )
        .await;
        if completes_first {
            assert!(
                !reading.current,
                "the old image stays selected while the set is incomplete"
            );
            store_image(&db, next[1], 'c').await;
        }
        let after = dossier::read(&db, work).await.unwrap().unwrap();
        assert_eq!(
            material(&after, "image")["currentRevisionRef"],
            json!(reading.reading_ref)
        );
        assert_eq!(material(&after, "image")["blocks"][0]["text"], "新图识读");
        let preserved: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM linggan_material_reading WHERE reading_ref=$1)",
        )
        .bind(edited)
        .fetch_one(db.pool())
        .await
        .unwrap();
        assert!(
            preserved,
            "the edit to old bytes remains in immutable history"
        );
    }
}

#[tokio::test]
#[ignore = "isolated PostgreSQL proof"]
async fn same_image_bytes_keep_human_edit_after_stale_ocr_finishes() {
    let db = fixture::proof_database("image_same_bytes_stale_ocr").await;
    let id = "same-bytes-stale";
    let work = detail(&db, id, json!({"bodyText":""})).await;
    let old = images(&db, id, 1, &[("image", 1, 'a')]).await;
    let slot = format!("xhs:{id}:image:1");
    let original = publish_image(
        &db,
        work,
        &slot,
        old[0],
        "旧识读",
        material_reading::Publication::Automatic {
            expected_current: None,
        },
    )
    .await;
    let next = observe_images(&db, id, 2, &[("image", 1, 'a'), ("image", 2, 'b')]).await;
    let first = store_image(&db, next[0], 'a').await;
    let edited = edit_displayed_image(&db, work, old[0], original.reading_ref).await;
    let reading = publish_image(
        &db,
        work,
        &slot,
        first,
        "过期识读",
        material_reading::Publication::Automatic {
            expected_current: Some(original.reading_ref),
        },
    )
    .await;
    assert!(!reading.current);
    store_image(&db, next[1], 'b').await;
    let after = dossier::read(&db, work).await.unwrap().unwrap();
    assert_eq!(
        material(&after, "image")["currentRevisionRef"],
        json!(edited)
    );
    assert_eq!(
        material(&after, "image")["blocks"][0]["text"],
        "旧图人工校对"
    );
}

#[tokio::test]
#[ignore = "isolated PostgreSQL proof"]
async fn intermediate_image_set_keeps_its_reading_when_newer_set_is_pending() {
    let db = fixture::proof_database("image_interleaved_manifests").await;
    let id = "interleaved-images";
    let work = detail(&db, id, json!({"bodyText":""})).await;
    let old = images(&db, id, 1, &[("image", 1, 'a')]).await;
    let slot = format!("xhs:{id}:image:1");
    let original = publish_image(
        &db,
        work,
        &slot,
        old[0],
        "旧图",
        material_reading::Publication::Automatic {
            expected_current: None,
        },
    )
    .await;
    let middle = observe_images(&db, id, 2, &[("image", 1, 'b'), ("image", 2, 'c')]).await;
    let first = store_image(&db, middle[0], 'b').await;
    let _newest = observe_images(&db, id, 2, &[("image", 1, 'd'), ("image", 2, 'e')]).await;
    let reading = publish_image(
        &db,
        work,
        &slot,
        first,
        "中间版本识读",
        material_reading::Publication::Automatic {
            expected_current: Some(original.reading_ref),
        },
    )
    .await;
    assert!(!reading.current);
    store_image(&db, middle[1], 'c').await;
    let after = dossier::read(&db, work).await.unwrap().unwrap();
    assert_eq!(
        material(&after, "image")["currentRevisionRef"],
        json!(reading.reading_ref)
    );
    assert_eq!(
        material(&after, "image")["blocks"][0]["text"],
        "中间版本识读"
    );
    assert!(
        after.coverage["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|issue| issue["code"] == "image_update_pending")
    );
}

#[tokio::test]
#[ignore = "isolated PostgreSQL proof"]
async fn first_pending_image_set_does_not_claim_an_older_version() {
    let db = fixture::proof_database("first_pending_image_message").await;
    let work = detail(&db, "first-pending", json!({"bodyText":""})).await;
    observe_images(
        &db,
        "first-pending",
        2,
        &[("image", 1, 'a'), ("image", 2, 'b')],
    )
    .await;
    let dossier = dossier::read(&db, work).await.unwrap().unwrap();
    let issue = dossier.coverage["issues"]
        .as_array()
        .unwrap()
        .iter()
        .find(|issue| issue["code"] == "image_update_pending")
        .unwrap();
    assert_eq!(issue["message"], "新图集尚未全部取得。");
    let readiness = dossier::material_readiness(&dossier);
    assert!(!readiness.can_start());
    assert!(
        readiness.gaps.iter().any(|gap| gap.code == "no_readable_material")
    );
}

#[tokio::test]
#[ignore = "isolated PostgreSQL lock proof"]
async fn image_admission_and_recognition_serialize_without_losing_the_reading() {
    use std::time::{Duration, Instant};
    let db = fixture::proof_database("image_admission_reading_lock").await;
    let id = "image-lock";
    let work = detail(&db, id, json!({"bodyText":""})).await;
    let old = images(&db, id, 1, &[("image", 1, 'a')]).await;
    let slot = format!("xhs:{id}:image:1");
    let original = publish_image(
        &db,
        work,
        &slot,
        old[0],
        "旧图",
        material_reading::Publication::Automatic {
            expected_current: None,
        },
    )
    .await;
    let next = observe_images(&db, id, 2, &[("image", 1, 'b'), ("image", 2, 'c')]).await;
    let first = store_image(&db, next[0], 'b').await;
    let mut barrier = db.pool().begin().await.unwrap();
    sqlx::query("SELECT pg_advisory_xact_lock(420,hashtext($1::text))")
        .bind(work.to_string())
        .execute(&mut *barrier)
        .await
        .unwrap();

    let read_db = db.clone();
    let read_slot = slot.clone();
    let recognition = tokio::spawn(async move {
        publish_image(
            &read_db,
            work,
            &read_slot,
            first,
            "并发新图识读",
            material_reading::Publication::Automatic {
                expected_current: Some(original.reading_ref),
            },
        )
        .await
    });
    let write_db = db.clone();
    let last = next[1];
    let admission = tokio::spawn(async move { store_image(&write_db, last, 'c').await });
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let waiting: i64 = sqlx::query_scalar("SELECT count(*) FROM pg_stat_activity WHERE datname=current_database() AND wait_event='advisory' AND query LIKE 'SELECT pg_advisory_xact_lock(420,%'")
                .fetch_one(db.pool()).await.unwrap();
            if waiting >= 2 { break; }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }).await.expect("both actual operations must wait on the same work lock");
    let start = Instant::now();
    barrier.rollback().await.unwrap();
    let reading = tokio::time::timeout(Duration::from_secs(20), recognition)
        .await
        .unwrap()
        .unwrap();
    tokio::time::timeout(Duration::from_secs(20), admission)
        .await
        .unwrap()
        .unwrap();
    eprintln!(
        "synthetic image admission and reading completed after lock release in {} ms",
        start.elapsed().as_millis()
    );
    let after = dossier::read(&db, work).await.unwrap().unwrap();
    assert_eq!(
        material(&after, "image")["currentRevisionRef"],
        json!(reading.reading_ref)
    );
    assert_eq!(
        material(&after, "image")["blocks"][0]["text"],
        "并发新图识读"
    );
}

#[tokio::test]
#[ignore = "isolated PostgreSQL performance proof"]
async fn image_cutover_reuses_one_inventory_for_many_pending_readings() {
    use std::time::Instant;
    let db = fixture::proof_database("image_cutover_many_pending").await;
    let id = "many-pending-images";
    let work = detail(&db, id, json!({"bodyText":""})).await;
    let old = images(&db, id, 1, &[("image", 1, 'f')]).await;
    let first_slot = format!("xhs:{id}:image:1");
    let original = publish_image(
        &db,
        work,
        &first_slot,
        old[0],
        "旧图",
        material_reading::Publication::Automatic {
            expected_current: None,
        },
    )
    .await;
    let slots: Vec<_> = (1..=20).map(|page| ("image", page, 'a')).collect();
    let next = observe_images(&db, id, 20, &slots).await;
    let mut readings = Vec::new();
    for (index, observation) in next.iter().take(19).enumerate() {
        let hash = format!("{:064x}", index + 1);
        let source = admit_media_blob(
            &db,
            *observation,
            &hash,
            "image/jpeg",
            12,
            &format!("blobs/{hash}.jpg"),
        )
        .await
        .unwrap()
        .materialization_ref;
        let slot = format!("xhs:{id}:image:{}", index + 1);
        let expected = (index == 0).then_some(original.reading_ref);
        readings.push(
            publish_image(
                &db,
                work,
                &slot,
                source,
                "合成识读",
                material_reading::Publication::Automatic {
                    expected_current: expected,
                },
            )
            .await
            .reading_ref,
        );
    }
    sqlx::query("SELECT public.pg_stat_statements_reset()")
        .execute(db.pool())
        .await
        .unwrap();
    let hash = format!("{:064x}", 20);
    let start = Instant::now();
    admit_media_blob(
        &db,
        next[19],
        &hash,
        "image/jpeg",
        12,
        &format!("blobs/{hash}.jpg"),
    )
    .await
    .unwrap();
    let elapsed = start.elapsed();
    let inventory_reads: i64 = sqlx::query_scalar("SELECT coalesce(sum(calls),0)::bigint FROM public.pg_stat_statements WHERE query LIKE '%WITH manifests AS MATERIALIZED (%'")
        .fetch_one(db.pool()).await.unwrap();
    eprintln!(
        "synthetic 20-page cutover: {} pending readings, {} inventory reads, {} ms",
        readings.len(),
        inventory_reads,
        elapsed.as_millis()
    );
    assert!(
        (1..=2).contains(&inventory_reads),
        "cutover must share one canonical inventory, got {inventory_reads}"
    );
    let after = dossier::read(&db, work).await.unwrap().unwrap();
    let selected = after
        .materials
        .iter()
        .filter(|material| {
            material["kind"] == "image" && material["currentRevisionRef"].is_string()
        })
        .count();
    assert_eq!(selected, readings.len());
}

#[tokio::test]
#[ignore = "isolated PostgreSQL proof"]
async fn partial_media_observations_do_not_erase_the_latest_complete_inventory() {
    let db = fixture::proof_database("dossier_manifest_partial").await;
    let id = "manifest-partial";
    let work = detail(&db, id, json!({"bodyText":""})).await;
    images(&db, id, 2, &[("image", 1, 'a'), ("image", 2, 'b')]).await;
    let complete = dossier::read(&db, work).await.unwrap().unwrap();
    for manifest in [
        Value::Null,
        json!({"state":"observed_set","source":"dom_observed_set","expectedPages":null}),
    ] {
        let observation = Uuid::new_v4();
        let uri = "https://media.example/partial-cover.jpg";
        fixture::submit_custom_package(&db, "xhs", &["media_slots"], json!({"contentExternalId":id}), "media_slots", "xhs",
            json!({"target":{"contentExternalId":id,"imageInventory":manifest},"layers":[fixture::coverage_layer("media_slots",1)]}),
            vec![json!({"kind":"media_slot","slotKey":format!("xhs:{id}:cover:1"),"observationRef":observation,
                "slot":{"role":"cover","ordinal":1},"observation":{"externalUri":uri,"candidateUris":[uri],"observedAt":"2026-10-14T00:00:00Z"},
                "sourceObject":{"platform":"xhs","type":"content","externalId":id}})]).await;
        let hash = "f".repeat(64);
        admit_media_blob(
            &db,
            observation,
            &hash,
            "image/jpeg",
            12,
            &format!("blobs/{hash}.jpg"),
        )
        .await
        .unwrap();
        let after = dossier::read(&db, work).await.unwrap().unwrap();
        assert_eq!(after.coverage["imageInventory"]["expectedPages"], 2);
        assert_eq!(after.coverage["imageInventory"]["acquiredPages"], 2);
        assert!(after.materials.iter().any(|material| {
            material["purpose"] == "cover" && material["sourceState"] == "present"
        }));
        assert_eq!(
            after
                .materials
                .iter()
                .filter(|m| m["purpose"] == "body_image")
                .count(),
            2
        );
        assert!(
            !dossier::material_readiness(&after)
                .gaps
                .iter()
                .any(|g| g.code == "image_inventory_unknown")
        );
    }
    images(&db, id, 1, &[("image", 1, 'c')]).await;
    let reduced = dossier::read(&db, work).await.unwrap().unwrap();
    assert_eq!(reduced.coverage["imageInventory"]["expectedPages"], 1);
    assert!(
        !reduced
            .materials
            .iter()
            .any(|m| m["slotKey"] == format!("xhs:{id}:image:2"))
    );
    let old = dossier::read_at(&db, work, Some(&complete.as_of))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(old.coverage["imageInventory"]["expectedPages"], 2);
}

#[tokio::test]
#[ignore = "isolated PostgreSQL proof"]
async fn later_missing_body_preserves_known_empty_but_never_invents_one() {
    let db = fixture::proof_database("dossier_empty_body_followup").await;
    for body in ["", " \n\t"] {
        let id = if body.is_empty() {
            "empty-followup"
        } else {
            "whitespace-followup"
        };
        let work = detail(&db, id, json!({"title":"只有标题也正常","bodyText":body})).await;
        let first = dossier::read(&db, work).await.unwrap().unwrap();
        let reference = material(&first, "body")["sourceRef"].clone();
        detail(&db, id, json!({"title":"后续仅取得标题"})).await;
        let after = dossier::read(&db, work).await.unwrap().unwrap();
        assert_eq!(material(&after, "body")["sourceState"], "known_empty");
        assert_eq!(material(&after, "body")["sourceRef"], reference);
        assert!(
            !dossier::material_readiness(&after)
                .gaps
                .iter()
                .any(|g| g.code == "native_text_unavailable")
        );
    }
    for body in [Value::Null, json!(false), json!(0)] {
        let work = detail(
            &db,
            &Uuid::new_v4().to_string(),
            json!({"title":"未确认正文","bodyText":body}),
        )
        .await;
        let read = dossier::read(&db, work).await.unwrap().unwrap();
        assert_eq!(material(&read, "body")["sourceState"], "not_acquired");
        assert!(
            dossier::material_readiness(&read)
                .gaps
                .iter()
                .any(|g| g.code == "no_readable_material")
        );
    }
}

#[tokio::test]
#[ignore = "isolated PostgreSQL proof"]
async fn observed_images_keep_slot_identity_without_synthetic_page_holes() {
    let db = fixture::proof_database("dossier_v2_pages").await;
    let work = detail(&db, "pages", json!({"bodyText":"有缺页的笔记"})).await;
    images(
        &db,
        "pages",
        4,
        &[
            ("cover", 1, 'a'),
            ("image", 1, 'a'),
            ("image", 3, 'a'),
            ("image", 4, 'b'),
        ],
    )
    .await;
    let read = dossier::read(&db, work).await.unwrap().unwrap();
    let pages: Vec<_> = read
        .materials
        .iter()
        .filter(|m| m["kind"] == "image")
        .collect();
    assert_eq!(
        pages.len(),
        3,
        "cover duplicates proven page one; repeated observed image remains"
    );
    assert_eq!(read.coverage["imageInventory"]["missingPages"], json!([]));
    assert_eq!(read.coverage["imageInventory"]["acquiredPages"], 3);
    assert_eq!(pages[0]["slotKey"], "xhs:pages:image:1");
    assert_eq!(pages[1]["slotKey"], "xhs:pages:image:3");
    assert_eq!(pages[2]["slotKey"], "xhs:pages:image:4");
    assert!(pages.iter().all(|image| image["sourceState"] == "present"));
    let sparse = detail(&db, "sparse", json!({"bodyText":"首页未取得"})).await;
    images(&db, "sparse", 3, &[("cover", 1, 'c'), ("image", 3, 'c')]).await;
    let read = dossier::read(&db, sparse).await.unwrap().unwrap();
    assert_eq!(
        read.materials
            .iter()
            .filter(|m| m["kind"] == "image")
            .count(),
        2,
        "a matching later image cannot prove cover equals first image"
    );
    assert!(
        read.materials
            .iter()
            .any(|m| m["slotKey"] == "xhs:sparse:cover:1")
    );
    assert_eq!(read.coverage["imageInventory"]["missingPages"], json!([]));
    assert!(
        read.materials
            .iter()
            .any(|image| image["slotKey"] == "xhs:sparse:image:3")
    );
}

#[tokio::test]
#[ignore = "isolated PostgreSQL proof"]
async fn explicit_selection_never_truncates_blocks_and_rejects_unknown_references() {
    let db = fixture::proof_database("dossier_v2_selection").await;
    let work = support::work(&db).await;
    support::current_image_reading(&db).await;
    let full = dossier::read(&db, work).await.unwrap().unwrap();
    let mut selected = full.clone();
    dossier::select(
        &mut selected,
        &dossier::Selection {
            kinds: vec!["body".into()],
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(selected.materials.len(), 1);
    assert_eq!(material(&selected, "body"), material(&full, "body"));
    assert_eq!(selected.selection["mode"], "explicit");
    assert_eq!(selected.selection["completeRevision"], full.revision);
    assert!(
        dossier::select(
            &mut full.clone(),
            &dossier::Selection {
                block_refs: vec!["invented".into()],
                ..Default::default()
            }
        )
        .is_err()
    );
    let reference = material(&full, "image")["blocks"][0]["ref"]
        .as_str()
        .unwrap()
        .to_owned();
    let mut block = full.clone();
    dossier::select(
        &mut block,
        &dossier::Selection {
            block_refs: vec![reference],
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        material(&block, "image")["blocks"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        material(&block, "image")["blocks"][0],
        material(&full, "image")["blocks"][0]
    );
}

async fn publish_image(
    db: &Database,
    work: Uuid,
    slot: &str,
    source: Uuid,
    text: &str,
    publication: material_reading::Publication,
) -> material_reading::PublishedReading {
    let hash: String = sqlx::query_scalar(
        "SELECT blob_sha256 FROM linggan_media_materialization WHERE materialization_ref=$1",
    )
    .bind(source)
    .fetch_one(db.pool())
    .await
    .unwrap();
    let mut tx = db.pool().begin().await.unwrap();
    let result = material_reading::publish_in(
        &mut tx,
        material_reading::NewReading {
            content_public_ref: work,
            unit_key: format!("image:{slot}"),
            kind: "image".into(),
            slot_key: Some(slot.into()),
            page: None,
            source_version: source.to_string(),
            source_state: "present".into(),
            derivative_ref: None,
            producer_ref: Some(Uuid::new_v4()),
            generated_by: "cloud_vision".into(),
            rule_version: "synthetic-cover.v2".into(),
            blocks: vec![
                json!({"ref":"source-line","kind":"paragraph","text":text,"speaker":"unconfirmed"}),
            ],
            issues: vec![],
            source_location: json!({"blobSha256":hash}),
            publication,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    result
}

#[tokio::test]
#[ignore = "isolated PostgreSQL proof"]
async fn cover_dedup_keeps_available_and_human_readings_with_real_page_provenance() {
    let db = fixture::proof_database("dossier_v2_cover").await;
    let work = detail(
        &db,
        "cover-reading",
        json!({"bodyText":"封面来源与页码证据分开"}),
    )
    .await;
    let sources = images(
        &db,
        "cover-reading",
        2,
        &[("cover", 1, 'd'), ("image", 1, 'd'), ("image", 2, 'e')],
    )
    .await;
    let cover = publish_image(
        &db,
        work,
        "xhs:cover-reading:cover:1",
        sources[0],
        "封面已完成全部文字",
        material_reading::Publication::Automatic {
            expected_current: None,
        },
    )
    .await;
    let first = dossier::read(&db, work).await.unwrap().unwrap();
    let kept = first
        .materials
        .iter()
        .find(|m| m["kind"] == "image" && m["page"] == 1)
        .unwrap();
    assert_eq!(kept["currentRevisionRef"], cover.reading_ref.to_string());
    assert_eq!(kept["sourceRef"], sources[0].to_string());
    assert_eq!(kept["pageSource"]["sourceRef"], sources[1].to_string());
    let original_block = kept["blocks"][0].clone();
    let mut edited = original_block.clone();
    edited["text"] = json!("人工核对完整文字，保留 0.5 mg 与否定");
    material_reading::review_reading(
        &db,
        cover.unit_ref,
        &material_reading::ReviewReadingRequest {
            command_ref: Uuid::new_v4(),
            expected_current_revision_ref: Some(cover.reading_ref),
            unit_ref: cover.unit_ref.to_string(),
            source_version: sources[0].to_string(),
            action: "edit".into(),
            edited_blocks: Some(vec![edited]),
            verified: true,
            resolved_issue_keys: vec![],
            actor: "synthetic-reviewer".into(),
            reason: "Compare the complete synthetic source image".into(),
        },
    )
    .await
    .unwrap();
    publish_image(
        &db,
        work,
        "xhs:cover-reading:image:1",
        sources[1],
        "机器尚未校正的第一页文字",
        material_reading::Publication::Automatic {
            expected_current: None,
        },
    )
    .await;
    let current = dossier::read(&db, work).await.unwrap().unwrap();
    let images: Vec<_> = current
        .materials
        .iter()
        .filter(|m| m["kind"] == "image")
        .collect();
    assert_eq!(images.len(), 2);
    assert_eq!(images[0]["reading"]["adoption"], "human_edited");
    assert_eq!(
        images[0]["blocks"][0]["text"],
        "人工核对完整文字，保留 0.5 mg 与否定"
    );
    assert_eq!(images[0]["sourceVersion"], sources[0].to_string());
    assert_eq!(
        images[0]["pageSource"]["sourceVersion"],
        sources[1].to_string()
    );
    let frozen = dossier::read_at(&db, work, Some(&first.as_of))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(frozen.materials, first.materials);
}

#[tokio::test]
#[ignore = "isolated PostgreSQL proof"]
async fn standard_partial_results_and_video_keep_the_shared_complete_input() {
    let db = fixture::proof_database("standard_partial").await;
    let work = standard::scenario(&db, "partial-five", None, 5, false, true, false).await;
    let before = counts(&db).await;
    let read = dossier::read(&db, work).await.unwrap().unwrap();
    assert_eq!(read.coverage["imageInventory"]["processedPages"], 3);
    assert_eq!(read.coverage["imageInventory"]["acquiredPages"], 4);
    assert_eq!(
        read.reading_view["mainBlockRefs"].as_array().unwrap().len(),
        6
    );
    assert_eq!(
        read.materials.iter().find(|m| m["page"] == 4).unwrap()["processing"]["state"],
        "failed"
    );
    let input = dossier_input::read(&db, DOMAIN, work).await.unwrap();
    assert!(!input.ready, "completeness stays honest");
    assert_eq!(input.fragments.len(), 6);
    let author = creator_discovery::load_topic_materials_for_works(&db, DOMAIN, &[work])
        .await
        .unwrap();
    assert_eq!(
        serde_json::to_value(&author.works[0].fragments).unwrap(),
        serde_json::to_value(&read.fragments).unwrap()
    );
    assert_eq!(before, counts(&db).await);
    let video = standard::scenario(&db, "video", None, 1, true, false, false).await;
    let read = dossier::read(&db, video).await.unwrap().unwrap();
    assert_eq!(
        read.reading_view["mainBlockRefs"].as_array().unwrap().len(),
        1
    );
    assert_eq!(
        read.reading_view["supplementBlockRefs"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert!(
        read.fragments
            .iter()
            .any(|f| f.field == "transcript" && f.structure["time"]["startMs"] == 1000)
    );
    assert!(read.materials.iter().all(|m| m["kind"] != "video_frame"));
    assert_eq!(dossier::context_sources(&read).len(), 3);
}

#[tokio::test]
#[ignore = "isolated PostgreSQL proof"]
async fn standard_audio_silence_absence_and_failure_are_distinct_without_fake_text() {
    let db = fixture::proof_database("standard_audio_states").await;
    for (name, reason, expected) in [
        ("no-audio", "no_audio_stream_observed", "not_applicable"),
        ("no-speech", "no_speech_observed", "present"),
        ("asr-failure", "synthetic_asr_failure", "present"),
    ] {
        let work = standard::scenario(&db, name, None, 1, true, false, false).await;
        ensure_media_processing_work(&db).await.unwrap();
        let worker = Uuid::new_v4();
        let MediaProcessingClaimOutcome::Claimed(claim) =
            claim_media_processing_work(&db, worker, &["asr".into()])
                .await
                .unwrap()
        else {
            panic!("asr claim")
        };
        assert_eq!(claim.content_public_ref, work);
        if name == "asr-failure" {
            fail_media_processing_work(&db, &claim, worker, reason)
                .await
                .unwrap();
        } else {
            complete_media_processing_without_output(&db, &claim, worker, reason)
                .await
                .unwrap();
        }
        let read = dossier::read(&db, work).await.unwrap().unwrap();
        let audio = read
            .materials
            .iter()
            .find(|m| m["kind"] == "audio")
            .unwrap();
        assert_eq!(audio["sourceState"], expected);
        assert_eq!(audio["processing"]["reason"], reason);
        if name == "no-speech" {
            assert!(
                audio["issues"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|issue| issue["code"] == "recognition_empty")
            );
        }
        if name == "asr-failure" {
            assert_eq!(audio["processing"]["state"], "failed");
            assert!(
                audio["blocks"].to_string().contains("合成口播"),
                "failed rerun retains current text"
            );
        } else {
            assert!(audio["blocks"].as_array().unwrap().is_empty());
            assert!(
                read.fragments
                    .iter()
                    .all(|f| !f.text.contains("识别未返回文字"))
            );
            assert!(
                read.materials.iter().all(|m| m["kind"] != "video_frame"),
                "retired frame text never stands in for missing speech"
            );
        }
    }
}

#[tokio::test]
#[ignore = "isolated PostgreSQL proof"]
async fn completed_asr_after_cleanup_is_closed_in_dossier_readiness() {
    let db = fixture::proof_database("cleaned_asr_readiness").await;
    let work = standard::scenario(&db, "asr-cleaned-empty", None, 1, true, false, true).await;
    ensure_media_processing_work(&db).await.unwrap();
    let worker = Uuid::new_v4();
    let MediaProcessingClaimOutcome::Claimed(claim) =
        claim_media_processing_work(&db, worker, &["asr".into()])
            .await
            .unwrap()
    else {
        panic!("asr claim")
    };
    assert_eq!(claim.content_public_ref, work);
    let running = dossier::read(&db, work).await.unwrap().unwrap();
    assert!(
        dossier::l1_material_readiness(&running)
            .gaps
            .iter()
            .any(|gap| gap.code == "video_transcript_pending")
    );
    let artifact = "以下是普通话的句子。";
    complete_media_processing_text(
        &db,
        &claim,
        worker,
        "asr_text",
        &"a".repeat(64),
        artifact.len() as i64,
        "derivatives/asr/synthetic.txt",
        artifact,
        artifact,
        Some("zh-Hans"),
        material_reading::producers::ReadingContent {
            blocks: vec![json!({"kind":"paragraph","text":artifact,"speaker":"unconfirmed"})],
            issues: vec![],
            source_state: "present".into(),
            source_location: json!({}),
        },
    )
    .await
    .unwrap();
    let read = dossier::read(&db, work).await.unwrap().unwrap();
    let audio = material(&read, "audio");
    assert_eq!(audio["processing"]["state"], "completed");
    assert_eq!(audio["processing"]["reason"], Value::Null);
    assert_eq!(audio["blocks"], json!([]));
    let readiness = dossier::l1_material_readiness(&read);
    assert!(!readiness.can_start());
    assert!(readiness.gaps.iter().any(|gap| {
        gap.code == "video_transcript_unavailable" && gap.message == "无可用口播，已结案"
    }));
}

#[tokio::test]
#[ignore = "isolated PostgreSQL proof"]
async fn unknown_page_order_preserves_observed_ordinals_beyond_nine() {
    let db = fixture::proof_database("dossier_observed_order").await;
    let work = detail(&db, "observed-order", json!({"bodyText":"已有正文仍可读"})).await;
    let records = (1..=12).map(|ordinal| json!({
        "kind":"media_slot", "slotKey":format!("xhs:observed-order:image:{ordinal}"),
        "observationRef":Uuid::new_v4(), "slot":{"role":"image","ordinal":ordinal},
        "observation":{"externalUri":format!("https://media.example/image/{ordinal}"),"candidateUris":[format!("https://media.example/image/{ordinal}")],"observedAt":"2026-10-14T00:00:00Z"},
        "sourceObject":{"platform":"xhs","type":"content","externalId":"observed-order"}
    })).collect();
    fixture::submit_custom_package(&db,"xhs",&["media_slots"],json!({"contentExternalId":"observed-order"}),"media_slots","xhs",json!({"target":{"contentExternalId":"observed-order"},"layers":[fixture::coverage_layer("media_slots",12)]}),records).await;
    let before = counts(&db).await;
    let read = dossier::read(&db, work).await.unwrap().unwrap();
    let images: Vec<_> = read
        .materials
        .iter()
        .filter(|m| m["kind"] == "image")
        .collect();
    assert_eq!(images.len(), 12);
    assert_eq!(
        images
            .iter()
            .map(|m| m["slotKey"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>(),
        (1..=12)
            .map(|n| format!("xhs:observed-order:image:{n}"))
            .collect::<Vec<_>>()
    );
    assert!(
        images.iter().all(|m| m["page"].is_null()),
        "observation ordinal is never promoted to platform page"
    );
    assert!(
        images
            .iter()
            .all(|image| image["sourceState"] == "not_acquired")
    );
    assert_eq!(read.coverage["imageInventory"]["acquiredPages"], 0);
    assert!(
        !read.reading_view["mainBlockRefs"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(counts(&db).await, before, "reads do not prepare materials");
}

#[tokio::test]
#[ignore = "isolated PostgreSQL proof"]
async fn recognition_gaps_stay_in_source_but_never_become_reading_or_ai_text() {
    let db = fixture::proof_database("dossier_gap_fragments").await;
    let work = detail(&db, "dossier-note", json!({})).await;
    let (_, version, sha) = support::acquired_image_source(&db).await;
    let mut tx = db.pool().begin().await.unwrap();
    material_reading::publish_in(&mut tx, material_reading::NewReading {
        content_public_ref: work, unit_key: "image:xhs:dossier-note:image:1".into(), kind: "image".into(),
        slot_key: Some("xhs:dossier-note:image:1".into()), page: Some(1), source_version: version.to_string(),
        source_state: "present".into(), derivative_ref: None, producer_ref: Some(Uuid::new_v4()),
        generated_by: "ordinary_ocr".into(), rule_version: "synthetic-gap.v1".into(),
        blocks: vec![
            json!({"kind":"paragraph","text":"实际识读到的完整内容","speaker":"unconfirmed"}),
            json!({"kind":"gap","text":"这一处无法识读的诊断标签","speaker":"unconfirmed"}),
        ],
        issues: vec![json!({"key":"partial","code":"uncertain_reading","message":"局部文字缺失","resolution":"reading_edit"})],
        source_location: json!({"slotKey":"xhs:dossier-note:image:1","materializationRef":version,"blobSha256":sha}),
        publication: material_reading::Publication::Automatic { expected_current: None },
    }).await.unwrap();
    tx.commit().await.unwrap();
    let mut read = dossier::read(&db, work).await.unwrap().unwrap();
    let image = material(&read, "image");
    let gap_ref = image["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|block| block["kind"] == "gap")
        .unwrap()["ref"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(image["blocks"].as_array().unwrap().len(), 2);
    assert_eq!(image["issues"][0]["code"], "uncertain_reading");
    assert!(!dossier::ordered_refs(&read).contains(&gap_ref.as_str()));
    assert!(!dossier::markdown(&read).contains("这一处无法识读的诊断标签"));
    assert_eq!(read.fragments.len(), 1);
    let sources = dossier::context_sources(&read);
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0]["kind"], "image_substantive_text");
    assert_eq!(sources[0]["text"], "实际识读到的完整内容");
    assert_eq!(sources[0]["structure"]["kind"], "paragraph");
    let rendered = dossier::render_materials(&read.fragments);
    assert!(rendered.contains("[S1] 图片文字") && rendered.contains("实际识读到的完整内容"));
    assert!(!rendered.contains("这一处无法识读的诊断标签") && !rendered.contains("[S2]"));
    assert!(!rendered.contains("待确认：局部文字缺失"));
    assert!(!dossier::markdown(&read).contains("核对说明"));
    let coverage = read.coverage.clone();
    dossier::select(
        &mut read,
        &dossier::Selection {
            block_refs: vec![gap_ref.clone()],
            ..Default::default()
        },
    )
    .unwrap();
    assert!(read.fragments.is_empty());
    assert!(dossier::context_sources(&read).is_empty());
    assert!(dossier::render_materials(&read.fragments).is_empty());
    assert!(dossier::ordered_refs(&read).is_empty());
    assert!(!dossier::markdown(&read).contains("这一处无法识读的诊断标签"));
    assert_eq!(read.coverage, coverage);
}
