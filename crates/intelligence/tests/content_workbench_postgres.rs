//! #425 isolated PostgreSQL + filesystem proof. Synthetic authorship, no external calls.
#[allow(unused_imports)]
use crate::content_workbench_fixture as fixture;
use fixture::*;
use linggan_intelligence::content_workbench::*;
use uuid::Uuid;
#[tokio::test]
#[ignore = "random isolated PostgreSQL proof; no shared database"]
async fn save_replay_stale_and_restore_keep_linear_history() {
    let db = db("creation_revision").await;
    let first = create(&db, doc()).await;
    let mut newer = first.revision.document.clone();
    newer.paragraphs[0].text = "第二版🙂\n保留换行".into();
    let r = SaveRequest {
        request_id: Uuid::new_v4(),
        expected_revision: first.revision.id,
        document: newer.clone(),
    };
    let saved = save(&db, first.work_id, &r).await.unwrap();
    assert_eq!(saved.revision.number, 2);
    let receipt = read_request(&db, r.request_id).await.unwrap();
    assert_eq!(receipt["kind"], "work");
    assert_eq!(
        receipt["receipt"]["revision"]["id"],
        serde_json::json!(saved.revision.id)
    );
    assert!(matches!(
        read_request(&db, Uuid::new_v4()).await,
        Err(WorkbenchError::NotFound)
    ));
    let retry = save(&db, first.work_id, &r).await.unwrap();
    assert!(retry.replayed);
    assert_eq!(retry.revision.id, saved.revision.id);
    let mut changed = r.clone();
    changed.document.title = "异体命令".into();
    assert!(matches!(
        save(&db, first.work_id, &changed).await,
        Err(WorkbenchError::RequestConflict)
    ));
    let stale = save(
        &db,
        first.work_id,
        &SaveRequest {
            request_id: Uuid::new_v4(),
            expected_revision: first.revision.id,
            document: doc(),
        },
    )
    .await
    .unwrap();
    assert_eq!(stale.outcome, "stale");
    assert_eq!(stale.revision.id, saved.revision.id);
    let restored = restore(
        &db,
        first.work_id,
        &RestoreRequest {
            request_id: Uuid::new_v4(),
            expected_revision: saved.revision.id,
            restore_revision: first.revision.id,
        },
    )
    .await
    .unwrap();
    assert_eq!(restored.revision.number, 3);
    assert_eq!(restored.revision.document, first.revision.document);
    assert_eq!(
        read_work(&db, first.work_id).await.unwrap().revision.id,
        restored.revision.id
    );
    assert_eq!(revisions(&db, first.work_id).await.unwrap().len(), 3);
    assert!(
        sqlx::query("UPDATE linggan_creation_revision SET document='{}' WHERE revision_ref=$1")
            .bind(first.revision.id)
            .execute(db.pool())
            .await
            .is_err()
    );
}

#[tokio::test]
#[ignore = "random isolated PostgreSQL proof; no shared database"]
async fn every_card_role_is_saved_and_read_back_and_older_revisions_are_untouched() {
    let db = db("creation_card_roles").await;
    let first = create(&db, doc()).await;
    let roles = [
        CanvasGroup::Inbox,
        CanvasGroup::Opening,
        CanvasGroup::Resonance,
        CanvasGroup::Experience,
        CanvasGroup::Argument,
        CanvasGroup::Example,
        CanvasGroup::Ending,
        CanvasGroup::TitleReference,
        CanvasGroup::ReferenceOnly,
        CanvasGroup::Counterexample,
    ];
    let mut next = first.revision.document.clone();
    next.canvas = roles
        .iter()
        .enumerate()
        .map(|(index, group)| CanvasBlock {
            id: Uuid::new_v4(),
            excerpt_id: None,
            group: group.clone(),
            note: format!("用途 {index}"),
            expression: String::new(),
            expression_revision: 1,
        })
        .collect();
    let saved = save(
        &db,
        first.work_id,
        &SaveRequest {
            request_id: Uuid::new_v4(),
            expected_revision: first.revision.id,
            document: next.clone(),
        },
    )
    .await
    .unwrap();
    assert_eq!(saved.outcome, "accepted");
    let read = read_work(&db, first.work_id).await.unwrap();
    assert_eq!(
        read.revision.document.canvas, next.canvas,
        "every role and the card order come back as saved"
    );
    let stored: serde_json::Value = sqlx::query_scalar(
        "SELECT document->'canvas' FROM linggan_creation_revision WHERE revision_ref=$1",
    )
    .bind(saved.revision.id)
    .fetch_one(db.pool())
    .await
    .unwrap();
    let names: Vec<&str> = stored
        .as_array()
        .unwrap()
        .iter()
        .map(|card| card["group"].as_str().unwrap())
        .collect();
    // The exact names are pinned by the unit test next to `CanvasGroup`; here the database must hold what serde writes.
    let written: Vec<String> = roles
        .iter()
        .map(|group| {
            serde_json::to_value(group)
                .unwrap()
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect();
    assert_eq!(
        names, written,
        "the revision stores each role under its serialized name, in card order"
    );
    // The revision saved before any new role existed still reads exactly as it was.
    let history = revisions(&db, first.work_id).await.unwrap();
    let earlier = history
        .iter()
        .find(|item| item.id == first.revision.id)
        .expect("the first revision stays in the history");
    assert_eq!(earlier.document, first.revision.document);
    // A role cannot be changed behind the immutable revision.
    assert!(
        sqlx::query("UPDATE linggan_creation_revision SET document='{}' WHERE revision_ref=$1")
            .bind(saved.revision.id)
            .execute(db.pool())
            .await
            .is_err()
    );
}

#[tokio::test]
#[ignore = "random isolated PostgreSQL proof; no shared database"]
async fn legacy_citation_revisions_keep_a_safe_library_entry_without_becoming_readable() {
    let db = db("creation_legacy_citation").await;
    let current = create(&db, doc()).await;
    let work = Uuid::new_v4();
    let revision = Uuid::new_v4();
    let mut legacy = serde_json::to_value(doc()).unwrap();
    legacy["excerpts"] = serde_json::json!([{
        "id": Uuid::new_v4(),
        "citation": {
            "sourceKind": "note",
            "sourceRef": Uuid::new_v4(),
            "workRef": Uuid::new_v4(),
            "field": "body",
            "sourceVersion": "legacy",
            "start": 0,
            "end": 1,
            "textHash": "legacy",
            "location": null
        },
        "selectedText": "x",
        "textHash": "legacy"
    }]);
    sqlx::query("INSERT INTO linggan_creation_work(work_ref,domain_ref,saved_by) VALUES($1,$2,'local_machine')")
        .bind(work)
        .bind(fixture::dossier::DOMAIN)
        .execute(db.pool())
        .await
        .unwrap();
    sqlx::query("INSERT INTO linggan_creation_revision(revision_ref,work_ref,revision_number,previous_revision_ref,document,document_sha256) VALUES($1,$2,1,NULL,$3,$4)")
        .bind(revision)
        .bind(work)
        .bind(legacy)
        .bind("0".repeat(64))
        .execute(db.pool())
        .await
        .unwrap();
    sqlx::query("UPDATE linggan_creation_work SET current_revision_ref=$2 WHERE work_ref=$1")
        .bind(work)
        .bind(revision)
        .execute(db.pool())
        .await
        .unwrap();

    let library = list_works(&db, Some(fixture::dossier::DOMAIN)).await.unwrap();
    assert!(library.iter().any(|item| item.work_id == current.work_id && item.title == "合成🙂\n创作"));
    assert!(library.iter().any(|item| {
        item.work_id == work && item.title == "[历史作品：引用版本无法安全读取]"
    }));
    assert!(matches!(
        read_work(&db, work).await,
        Err(WorkbenchError::LegacyReferenceUnavailable)
    ));
}

#[tokio::test]
#[ignore = "random isolated PostgreSQL proof; no shared database"]
async fn same_revision_two_tabs_allow_exactly_one_writer() {
    let db = db("creation_tabs").await;
    let first = create(&db, doc()).await;
    let mut a = first.revision.document.clone();
    a.title = "标签页甲".into();
    let mut b = a.clone();
    b.title = "标签页乙".into();
    let ra = SaveRequest {
        request_id: Uuid::new_v4(),
        expected_revision: first.revision.id,
        document: a,
    };
    let rb = SaveRequest {
        request_id: Uuid::new_v4(),
        expected_revision: first.revision.id,
        document: b,
    };
    let (a, b) = tokio::join!(save(&db, first.work_id, &ra), save(&db, first.work_id, &rb));
    let results = [a.unwrap(), b.unwrap()];
    assert_eq!(
        results.iter().filter(|r| r.outcome == "accepted").count(),
        1
    );
    assert_eq!(results.iter().filter(|r| r.outcome == "stale").count(), 1);
    assert_eq!(revisions(&db, first.work_id).await.unwrap().len(), 2);
}

#[tokio::test]
#[ignore = "random isolated PostgreSQL proof; no shared database"]
async fn exact_excerpt_atomic_multitarget_place_and_deleted_target_preserve_identity() {
    let db = db("creation_place").await;
    let first = create(&db, cited_doc(&db).await).await;
    let d = &first.revision.document;
    assert!(d.excerpts[0].citation.start > 4000);
    let request = PlaceRequest {
        request_id: Uuid::new_v4(),
        expected_revision: first.revision.id,
        canvas_id: d.canvas[0].id,
        targets: vec![
            UseTarget::Paragraph {
                paragraph_id: d.paragraphs[0].id,
            },
            UseTarget::PageBlock {
                page_id: d.pages[1].id,
                block_id: d.pages[1].blocks[0].id,
            },
        ],
    };
    let placed = place(&db, first.work_id, &request).await.unwrap();
    assert_eq!(placed.revision.document.uses.len(), 2);
    assert!(
        placed.revision.document.paragraphs[0]
            .text
            .contains("结尾不能丢失🙂")
    );
    assert_eq!(
        place(&db, first.work_id, &request)
            .await
            .unwrap()
            .revision
            .id,
        placed.revision.id
    );
    let invalid = PlaceRequest {
        request_id: Uuid::new_v4(),
        expected_revision: placed.revision.id,
        canvas_id: request.canvas_id,
        targets: vec![
            request.targets[0].clone(),
            UseTarget::Paragraph {
                paragraph_id: Uuid::new_v4(),
            },
        ],
    };
    assert!(place(&db, first.work_id, &invalid).await.is_err());
    assert_eq!(
        read_work(&db, first.work_id).await.unwrap().revision.id,
        placed.revision.id
    );
    let mut doc = placed.revision.document.clone();
    doc.pages.reverse();
    let saved = save(
        &db,
        first.work_id,
        &SaveRequest {
            request_id: Uuid::new_v4(),
            expected_revision: placed.revision.id,
            document: doc.clone(),
        },
    )
    .await
    .unwrap();
    assert_eq!(saved.revision.document.uses, placed.revision.document.uses);
    doc.pages.retain(|p| p.kind != PageKind::Voice);
    let saved = save(
        &db,
        first.work_id,
        &SaveRequest {
            request_id: Uuid::new_v4(),
            expected_revision: saved.revision.id,
            document: doc,
        },
    )
    .await
    .unwrap();
    assert!(
        saved
            .revision
            .document
            .uses
            .iter()
            .any(|u| u.state == UseState::NeedsReview)
    );
}

#[tokio::test]
#[ignore = "random isolated PostgreSQL proof; no shared database"]
async fn withdrawn_reference_redacts_history_replay_and_allows_free_edit() {
    let db = db("creation_restriction").await;
    let create_doc = comment_doc(&db).await;
    let request = CreateRequest {
        request_id: Uuid::new_v4(),
        domain_ref: fixture::dossier::DOMAIN,
        document: create_doc,
    };
    let first = create_work(&db, &request).await.unwrap();
    let citation = &first.revision.document.excerpts[0].citation;
    restrict_comment(&db, citation.work_ref.unwrap()).await;
    let read = read_work(&db, first.work_id).await.unwrap();
    assert!(read.revision.document.excerpts[0].selected_text.is_none());
    assert!(
        create_work(&db, &request)
            .await
            .unwrap()
            .revision
            .document
            .excerpts[0]
            .selected_text
            .is_none()
    );
    assert!(
        revisions(&db, first.work_id).await.unwrap()[0]
            .document
            .excerpts[0]
            .selected_text
            .is_none()
    );
    let mut doc = read.revision.document;
    doc.paragraphs[0].text = "作者仍可继续自由创作".into();
    let saved = save(
        &db,
        first.work_id,
        &SaveRequest {
            request_id: Uuid::new_v4(),
            expected_revision: first.revision.id,
            document: doc,
        },
    )
    .await
    .unwrap();
    assert_eq!(saved.outcome, "accepted");
    assert_eq!(
        saved.revision.document.paragraphs[0].text,
        "作者仍可继续自由创作"
    );
    let stored: serde_json::Value =
        sqlx::query_scalar("SELECT document FROM linggan_creation_revision WHERE revision_ref=$1")
            .bind(saved.revision.id)
            .fetch_one(db.pool())
            .await
            .unwrap();
    assert!(stored["excerpts"][0]["selectedText"].is_string());
}

#[tokio::test]
#[ignore = "random isolated PostgreSQL proof; no shared database"]
async fn domain_integrity_is_not_a_client_claim() {
    let db = db("creation_assets").await;
    assert!(
        create_work(
            &db,
            &CreateRequest {
                request_id: Uuid::new_v4(),
                domain_ref: Uuid::new_v4(),
                document: doc()
            }
        )
        .await
        .is_err()
    );
    let b = create(&db, doc()).await;
    let mut document = b.revision.document;
    document.pages[0].asset_id = Some(Uuid::new_v4());
    assert!(
        save(
            &db,
            b.work_id,
            &SaveRequest {
                request_id: Uuid::new_v4(),
                expected_revision: b.revision.id,
                document
            }
        )
        .await
        .is_err()
    );
}

#[tokio::test]
#[ignore = "random isolated PostgreSQL proof; no shared database"]
async fn confirmed_tags_and_page_style_are_validated_and_revisioned() {
    let db = db("creation_tags").await;
    let mut document = doc();
    document.tags = vec!["作者确认".into(), "保留😀".into()];
    document.pages[0].template_version = "creation-v1-editorial".into();
    document.pages[0].style.alignment = Alignment::Center;
    let first = create(&db, document).await;
    assert_eq!(
        read_work(&db, first.work_id)
            .await
            .unwrap()
            .revision
            .document
            .tags,
        vec!["作者确认", "保留😀"]
    );
    for tags in [
        vec!["".into()],
        vec![" 含首空格".into()],
        vec!["换行\n标签".into()],
        vec!["重复".into(), "重复".into()],
        vec!["长".repeat(51)],
        vec!["标签".into(); 31],
    ] {
        let mut document = first.revision.document.clone();
        document.tags = tags;
        assert!(matches!(
            save(
                &db,
                first.work_id,
                &SaveRequest {
                    request_id: Uuid::new_v4(),
                    expected_revision: first.revision.id,
                    document
                }
            )
            .await,
            Err(WorkbenchError::Invalid(_))
        ));
    }
    let mut historical = serde_json::to_value(&first.revision.document).unwrap();
    historical.as_object_mut().unwrap().remove("tags");
    historical["pages"][0]["style"]
        .as_object_mut()
        .unwrap()
        .remove("alignment");
    let historical: WorkDocument = serde_json::from_value(historical).unwrap();
    assert!(historical.tags.is_empty());
    assert_eq!(historical.pages[0].style.alignment, Alignment::Start);
    assert_eq!(revisions(&db, first.work_id).await.unwrap().len(), 1);
}
