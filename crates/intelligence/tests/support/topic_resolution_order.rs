//! Isolated ledger proofs for concurrent topic claims and the historical retirement gate.
use uuid::Uuid;

#[tokio::test]
#[ignore = "isolated PostgreSQL only"]
async fn same_domain_assignment_units_can_both_hold_dispatch_leases() {
    use linggan_intelligence::ai_foundation::{
        batch_store::InputRef,
        executor::{ExecutorSession, queue::claim_next},
    };
    let db = super::dossier::fixture::proof_database("topic_queue_order").await;
    let work = super::dossier::work(&db).await;
    // Queue-only fixture: no provider, reservation, or model dispatch is performed.
    for _ in 0..2 {
        let command = Uuid::new_v4();
        let run = Uuid::new_v4();
        let window = Uuid::new_v4();
        let mut tx = db.pool().begin().await.unwrap();
        sqlx::query("INSERT INTO linggan_ai_command(command_ref,operation,payload,receipt) VALUES($1,'synthetic_queue','{}','{}')")
            .bind(command).execute(&mut *tx).await.unwrap();
        sqlx::query("INSERT INTO linggan_topic_research_run(run_ref,command_ref,domain_ref,work_refs,knowledge_cutoff,configurations) VALUES($1,$2,$3,$4,clock_timestamp(),'[null]')")
            .bind(run).bind(command).bind(super::dossier::DOMAIN).bind(vec![work]).execute(&mut *tx).await.unwrap();
        sqlx::query("INSERT INTO linggan_topic_research_window(window_ref,run_ref,work_ref,input_hash,input_refs) VALUES($1,$2,$3,repeat('0',64),jsonb_build_object('executionMode','single_pass'))")
            .bind(window).bind(run).bind(work).execute(&mut *tx).await.unwrap();
        {
            let unit = Uuid::new_v4();
            let batch = Uuid::new_v4();
            let item = Uuid::new_v4();
            let task = "topic_research";
            sqlx::query("INSERT INTO linggan_ai_batch(batch_ref,task_key,task_config_ref,kind,inputs_sha256,item_count,command_ref) SELECT $1,task_key,current_config_ref,'interactive',repeat('0',64),1,$3 FROM linggan_ai_task_setting WHERE task_key=$2")
                .bind(batch).bind(task).bind(command).execute(&mut *tx).await.unwrap();
            sqlx::query("INSERT INTO linggan_ai_batch_item(item_ref,batch_ref,position,item_key,input_ref) VALUES($1,$2,0,'synthetic',$3)")
                .bind(item).bind(batch).bind(serde_json::to_value(InputRef::TopicAssignmentUnit{unit_ref:unit,collection_run_ref:None}).unwrap()).execute(&mut *tx).await.unwrap();
            sqlx::query("INSERT INTO linggan_topic_research_stage(item_ref,window_ref,stage_number) VALUES($1,$2,0)")
                .bind(item).bind(window).execute(&mut *tx).await.unwrap();
            sqlx::query("INSERT INTO linggan_topic_assignment_unit(unit_ref,item_ref,domain_ref,source_kind,catalog_versions,method_version) VALUES($1,$2,$3,'comment','[]','topic-map.research.v6')")
                .bind(unit).bind(item).bind(super::dossier::DOMAIN).execute(&mut *tx).await.unwrap();
            sqlx::query("INSERT INTO linggan_topic_assignment_unit_window(unit_ref,window_ref,position) VALUES($1,$2,1)")
                .bind(unit).bind(window).execute(&mut *tx).await.unwrap();
        }
        tx.commit().await.unwrap();
    }
    for scope in [
        super::ControlScope::Global,
        super::ControlScope::Executor,
        super::ControlScope::Task(linggan_intelligence::ai_foundation::TaskKey::TopicResearch),
    ] {
        super::setup::enable(&db, scope).await;
    }
    let owner = ExecutorSession::acquire(&db, "synthetic-topic-queue", 4)
        .await
        .unwrap();
    let (a, b) = tokio::join!(
        claim_next(&db, owner.fence()),
        claim_next(&db, owner.fence())
    );
    let claims: Vec<_> = [a.unwrap(), b.unwrap()].into_iter().flatten().collect();
    assert_eq!(
        claims.len(),
        2,
        "independent units can claim in the same domain"
    );
    assert_ne!(claims[0].item_ref, claims[1].item_ref);
    assert!(
        claims
            .iter()
            .all(|claim| matches!(claim.input, InputRef::TopicAssignmentUnit { .. }))
    );
    assert!(claim_next(&db, owner.fence()).await.unwrap().is_none());
}

#[tokio::test]
#[ignore = "isolated PostgreSQL only"]
async fn retirement_preserves_settled_history_and_checks_outstanding_work() {
    let db = super::dossier::fixture::proof_database("topic_retirement_states").await;
    let mut connection = db.pool().acquire().await.unwrap();
    sqlx::raw_sql(r#"CREATE TEMP TABLE linggan_topic_research_window(window_ref int,input_refs jsonb);
        CREATE TEMP TABLE linggan_topic_research_stage(window_ref int,item_ref int,stage_number int);
        CREATE TEMP TABLE linggan_ai_research_item_outcome(item_ref int,state text,failure_code text);
        INSERT INTO linggan_topic_research_window VALUES(1,'{}'),(2,'{"executionMode":"single_pass"}');
        INSERT INTO linggan_topic_research_stage VALUES(1,1,0),(2,2,0);
        INSERT INTO linggan_ai_research_item_outcome VALUES(1,'pending',NULL),(2,'running',NULL);"#)
        .execute(&mut *connection).await.unwrap();
    let (retire, _) =
        include_str!("../../../../database/migrations/0250_retire_topic_review_stages.sql")
            .split_once("CREATE VIEW")
            .unwrap();
    for (state, code) in [
        ("pending", None),
        ("running", None),
        ("failed", Some("ai_dispatch_unknown")),
    ] {
        sqlx::query(
            "UPDATE linggan_ai_research_item_outcome SET state=$1,failure_code=$2 WHERE item_ref=1",
        )
        .bind(state)
        .bind(code)
        .execute(&mut *connection)
        .await
        .unwrap();
        let err = sqlx::raw_sql(retire)
            .execute(&mut *connection)
            .await
            .unwrap_err();
        assert!(err.to_string().contains("Unsettled four-stage"), "{err}");
    }
    sqlx::raw_sql("UPDATE linggan_ai_research_item_outcome SET state='succeeded',failure_code=NULL WHERE item_ref=1")
        .execute(&mut *connection).await.unwrap();
    sqlx::raw_sql(retire)
        .execute(&mut *connection)
        .await
        .unwrap();
    let (old_exists, old_selectable, current_selectable): (bool,bool,bool) = sqlx::query_as(
        "SELECT EXISTS(SELECT FROM linggan_ai_prompt_version WHERE task_key='topic_research' AND version_no=1),
         EXISTS(SELECT FROM linggan_ai_selectable_prompt_version WHERE task_key='topic_research' AND version_no=1),
         EXISTS(SELECT FROM linggan_ai_task_setting s JOIN linggan_ai_task_config c ON c.task_config_ref=s.current_config_ref
          JOIN linggan_ai_selectable_prompt_version p ON p.version_ref=c.prompt_version_ref WHERE s.task_key='topic_research')",
    ).fetch_one(&mut *connection).await.unwrap();
    assert_eq!(
        (old_exists, old_selectable, current_selectable),
        (true, false, true)
    );
}
