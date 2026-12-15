//! The workbench proof runner uses a dedicated database and runs these tests serially.
use super::*;

async fn calls(tx: &mut sqlx::Transaction<'_, sqlx::Postgres>) -> i64 {
    sqlx::query_scalar(
        "SELECT COALESCE(sum(calls), 0)::bigint FROM public.pg_stat_statements
         WHERE dbid = (SELECT oid FROM pg_database WHERE datname = current_database())
           AND toplevel AND query NOT LIKE '%pg_stat_statements%'",
    )
    .fetch_one(&mut **tx)
    .await
    .unwrap()
}

async fn account_with_person(db: &Database) -> (Uuid, Uuid) {
    let account = fixture::account(db).await;
    put_identity(
        db,
        account,
        &identity(0, OrgRelation::Parent, None, Some("合成家长")),
    )
    .await
    .unwrap();
    let person = read_identity(db, account)
        .await
        .unwrap()
        .unwrap()
        .person_ref
        .unwrap();
    (account, person)
}

#[tokio::test]
#[ignore = "isolated workbench PostgreSQL with pg_stat_statements"]
async fn persona_page_keeps_the_newest_200_in_stable_order_with_bounded_reads() {
    let db = db("persona_list_reads").await;
    let (account, person) = account_with_person(&db).await;
    // The newest row sorts last by UUID. All older rows tie on creation time.
    sqlx::query(
        "WITH facts AS (
            INSERT INTO linggan_creation_persona_fact
                (fact_ref, account_ref, subject_ref, fact_key, version, current_revision, state, created_at)
            SELECT lpad(i::text,32,'0')::uuid, $1, $2, '字段'||i, 1, 1, 'active',
                   CASE WHEN i=201 THEN '2026-01-02' ELSE '2026-01-01' END::timestamptz
            FROM generate_series(1,201) i RETURNING fact_ref, fact_key
         )
         INSERT INTO linggan_creation_persona_fact_revision
            (fact_ref, revision, text, source, status, applied)
         SELECT fact_ref, 1, fact_key, 'manual', 'new', true FROM facts",
    )
    .bind(account)
    .bind(person)
    .execute(db.pool())
    .await
    .unwrap();

    let mut tx = db.pool().begin().await.unwrap();
    let before = calls(&mut tx).await;
    let facts = list_persona_facts_in(&mut tx, account).await.unwrap();
    let reads = calls(&mut tx).await - before;
    assert_eq!(facts.len(), 200);
    for (fact, i) in facts.iter().zip(std::iter::once(201).chain(1..200)) {
        assert_eq!(fact.text.as_deref(), Some(format!("字段{i}").as_str()));
    }
    assert!(
        (1..=2).contains(&reads),
        "persona page issued {reads} statements"
    );
}

#[tokio::test]
#[ignore = "isolated workbench PostgreSQL with pg_stat_statements"]
async fn experience_page_counts_distinct_current_works_with_bounded_reads() {
    let db = db("experience_list_reads").await;
    let (account, person) = account_with_person(&db).await;
    let mut ids = Vec::new();
    for title in ["有引用", "未引用", "已撤回"] {
        let receipt = create_experience(
            &db,
            &ExperienceCreate {
                request_id: Uuid::new_v4(),
                account_ref: account,
                expected_person_ref: person,
                title: title.into(),
                body: "合成内容".into(),
                tags: vec![],
                origin: "oral".into(),
            },
        )
        .await
        .unwrap();
        ids.push(receipt.experience.id);
    }
    confirm_experience(
        &db,
        ids[0],
        &ExperienceConfirm {
            request_id: Uuid::new_v4(),
            expected_revision: 1,
            subject_confirmed: true,
            draft_use: true,
            send_to_model: Some(false),
            confirmation_method: "subject_present".into(),
        },
    )
    .await
    .unwrap();
    withdraw_experience(&db, ids[2], Uuid::new_v4())
        .await
        .unwrap();
    let mut doc = draft(Some(account), &["第一次引用", "再次引用"]);
    for p in &doc.paragraphs {
        doc.experience_slots.push(ExperienceSlot {
            paragraph_id: p.id,
            experience_ref: ids[0],
            experience_revision: 1,
        });
    }
    create(&db, doc.clone()).await;
    create(&db, doc).await;

    let mut tx = db.pool().begin().await.unwrap();
    let before = calls(&mut tx).await;
    let items = list_experiences_in(&mut tx, account).await.unwrap();
    let reads = calls(&mut tx).await - before;
    assert_eq!(
        items.iter().map(|e| e.id).collect::<Vec<_>>(),
        [ids[2], ids[1], ids[0]]
    );
    assert_eq!(items[0].state, "withdrawn");
    assert!(items[0].body.is_none());
    assert_eq!(items[1].used_count, 0);
    assert_eq!(items[2].used_count, 2);
    assert_eq!(items[2].send_to_model, Some(false));
    assert!(
        (1..=4).contains(&reads),
        "experience page issued {reads} statements"
    );
}
