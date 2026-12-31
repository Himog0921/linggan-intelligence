use super::{
    editorial::{call, topic},
    *,
};

const LIST: &str = "writing-plans";
const DIFFERENT_FAMILIES: &str = "两条经历来自不同家庭。";
const NO_LATER_EFFECTS: &str = "评论没有提供后续成效。";

async fn work_source(t: &Proof) -> Value {
    let detail = t.get(&t.reader, "", 200).await;
    json!({"kind":"work","profile_ref":t.profile,"evaluation_ref":detail["evaluation_ref"]})
}

async fn alternate_domain(t: &Proof) -> Uuid {
    let domain = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO observation_domain(domain_ref,name,status) VALUES($1,'另一写作领域','active')",
    )
    .bind(domain)
    .execute(t.db.pool())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO linggan_cli_research(grant_ref,member_ref,domain_ref,granted_by)
         VALUES(gen_random_uuid(),$1,$2,$3)",
    )
    .bind(t.reader_member)
    .bind(domain)
    .bind(t.admin)
    .execute(t.db.pool())
    .await
    .unwrap();
    domain
}

async fn writing_command(t: &Proof, seed: &Seed, aid: Uuid, linked: &str) -> Value {
    let (object, revision) = materials::seed_with(t, "first", FIRST, MATH, false, seed.first).await;
    let mut task = t.task(1, seed.task, Some(seed.revision), &[seed.first]);
    task.payload["limits"] = json!([
        DIFFERENT_FAMILIES,
        format!("{DIFFERENT_FAMILIES}\n{NO_LATER_EFFECTS}"),
    ]);
    accepted(write::accept_revision(&t.db, &task).await.unwrap());
    let (topic, detail) = topic(t, MATH).await;
    let quote = detail["evidence"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["evidence_ref"] == json!(seed.first) && item["role"] == "support")
        .expect("topic must retain the individual reader source");
    assert_eq!(quote["material_ref"], json!(object));
    assert_eq!(quote["material_revision_ref"], json!(revision));
    let selection = call(
        t,
        &t.reader,
        "GET",
        &format!("selections/{topic}"),
        Value::Null,
        200,
    )
    .await;
    let (plan_version, part) = selection["options"]
        .as_array()
        .unwrap()
        .iter()
        .find_map(|option| {
            let part = option["fragments"]
                .as_array()?
                .iter()
                .find(|part| part["text"] == FIRST)?;
            Some((option, part))
        })
        .expect("the exact first quote has a proved plan fragment");

    let quote_card = Uuid::new_v4();
    let work_card = Uuid::new_v4();
    let fragment_card = Uuid::new_v4();
    let linked_paragraph = Uuid::new_v4();
    let manual_paragraph = Uuid::new_v4();
    let document = json!({
        "paragraphs":[
            {"id":linked_paragraph,"text":linked,"material_id":quote_card},
            {"id":manual_paragraph,"text":"这段文字为本人独立写作"}
        ],
        "materials":[
            {"id":quote_card,"source":{"kind":"reader_quote","material_ref":object,"revision_ref":revision,"evidence_ref":seed.first},"usage":"adopted","slot":"opening","note":FIRST},
            {"id":work_card,"source":work_source(t).await,"usage":"candidate"},
            {"id":fragment_card,"source":{"kind":"selection_fragment","topic_ref":topic,"plan_ref":plan_version["plan_ref"],
                "revision_ref":plan_version["revision_ref"],"fragment_key":part["fragment_key"],"slot_key":part["slot_key"]},"usage":"candidate"}
        ],
        "layout":{quote_card.to_string():{"x":140.5,"y":12.0}}
    });
    json!({"plan_ref":aid,"domain_ref":t.domain,"title":"我的写案","document":document})
}

async fn check_visibility(t: &Proof, aid: Uuid, path: &str, listing: &str, made: &Value) {
    let visibility = format!("{path}/visibility");
    let removed = format!("{listing}&removed=true");
    let hide = json!({"domain_ref":t.domain,"removed":true});
    call(t, &t.owner, "PUT", &visibility, hide.clone(), 404).await;
    call(t, &t.outsider, "PUT", &visibility, hide.clone(), 403).await;
    call(
        t,
        &t.reader,
        "PUT",
        &visibility,
        json!({"domain_ref":t.domain}),
        422,
    )
    .await;
    let active = call(t, &t.reader, "GET", listing, Value::Null, 200).await;
    for _ in 0..2 {
        assert_eq!(
            call(t, &t.reader, "PUT", &visibility, hide.clone(), 200).await,
            json!({"plan_ref":aid,"removed":true})
        );
    }
    assert_eq!(
        call(t, &t.reader, "GET", listing, Value::Null, 200).await["items"],
        json!([])
    );
    assert_eq!(
        call(t, &t.reader, "GET", &removed, Value::Null, 200).await,
        active
    );
    assert_eq!(
        call(t, &t.owner, "GET", &removed, Value::Null, 200).await["items"],
        json!([])
    );
    assert_eq!(
        call(t, &t.reader, "GET", path, Value::Null, 200).await,
        *made
    );
    assert_eq!(
        call(
            t,
            &t.reader,
            "PUT",
            &visibility,
            json!({"domain_ref":t.domain,"removed":false}),
            200
        )
        .await,
        json!({"plan_ref":aid,"removed":false})
    );
    assert_eq!(
        call(t, &t.reader, "GET", listing, Value::Null, 200).await,
        active
    );
    assert_eq!(
        call(t, &t.reader, "GET", &removed, Value::Null, 200).await["items"],
        json!([])
    );
}

#[tokio::test]
#[ignore = "isolated PostgreSQL with synthetic external work, exact source evidence and member sessions"]
async fn research_contract_writing_plan_privacy_versioning_and_withdrawal() {
    let t = Proof::new().await;
    let seed = t.seed(false).await;
    let aid = Uuid::new_v4();
    let linked = format!("如果用这段原话：{FIRST}");
    let command = writing_command(&t, &seed, aid, &linked).await;
    let path = format!("{LIST}/{aid}");
    let listing = format!("{LIST}?domain_ref={}", t.domain);
    let mut forged = command.clone();
    forged["document"]["materials"][0]["source"]["evidence_ref"] = json!(seed.second);
    call(&t, &t.reader, "POST", LIST, forged, 404).await;
    let made = call(&t, &t.reader, "POST", LIST, command.clone(), 200).await;
    assert_eq!(made["revision"], 1);
    assert_eq!(made["sources"][0]["text"], FIRST);
    assert_eq!(made["sources"][0]["editorial_use"], "保留记录并列观察");
    assert_eq!(made["sources"][1]["title"], TITLE);
    // The fixture labels construction as research_interpretation, not editorial_suggestion.
    assert_eq!(made["sources"][1]["editorial_use"], Value::Null);
    assert_eq!(made["sources"][2]["text"], FIRST);
    assert_eq!(made["sources"][2]["title"], TITLE);
    let manual_evidence = &made["sources"][0]["evidence"][0];
    let composition_evidence = &made["sources"][2]["evidence"][0];
    assert_eq!(manual_evidence["evidence_ref"], json!(seed.first));
    assert_eq!(manual_evidence["kind"], "comment");
    assert_eq!(manual_evidence["text_location"]["quote"], FIRST);
    assert_eq!(manual_evidence, composition_evidence);
    assert_eq!(
        made["sources"][2]["limits"],
        format!("{DIFFERENT_FAMILIES}\n{NO_LATER_EFFECTS}"),
    );
    let replay = call(&t, &t.reader, "POST", LIST, command, 200).await;
    assert_eq!(replay, made);
    assert_eq!(
        call(&t, &t.reader, "GET", &listing, Value::Null, 200).await["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        call(&t, &t.restricted, "GET", &listing, Value::Null, 200).await["items"],
        json!([])
    );
    call(&t, &t.outsider, "GET", &listing, Value::Null, 403).await;
    call(&t, &t.owner, "GET", &path, Value::Null, 404).await;

    check_visibility(&t, aid, &path, &listing, &made).await;

    let save = json!({"expected_revision":1,"title":"改过的写案","document":made["document"]});
    call(&t, &t.restricted, "PUT", &path, save.clone(), 404).await;
    let saved = call(&t, &t.reader, "PUT", &path, save.clone(), 200).await;
    assert_eq!(saved["revision"], 2);
    let conflict = call(&t, &t.reader, "PUT", &path, save, 409).await;
    assert_eq!(conflict["code"], "version_changed");
    assert_eq!(conflict["details"]["current_revision"], 2);
    verify_restricted_edit(&t, aid, &linked).await;
}

async fn verify_restricted_edit(t: &Proof, aid: Uuid, linked: &str) {
    let path = format!("{LIST}/{aid}");
    let before = t.ledger().await;

    t.restrict().await;
    let hidden = call(t, &t.reader, "GET", &path, Value::Null, 200).await;
    assert_eq!(hidden["sources"][0]["state"], "unavailable");
    assert_eq!(hidden["sources"][2]["state"], "unavailable");
    assert_eq!(hidden["sources"][2]["limits"], Value::Null);
    assert!(hidden["sources"][0].get("evidence").is_none());
    assert!(hidden["sources"][2].get("evidence").is_none());
    assert_eq!(hidden["document"]["paragraphs"][0]["text"], "");
    assert_eq!(
        hidden["document"]["paragraphs"][1]["text"],
        "这段文字为本人独立写作"
    );
    assert_eq!(hidden["document"]["materials"][0]["note"], Value::Null);
    assert!(!hidden.to_string().contains(FIRST));

    let mut edited = hidden["document"].clone();
    edited["paragraphs"][1]["text"] = json!("撤证后也能继续手写");
    let mut changed_id = edited.clone();
    changed_id["materials"][0]["id"] = json!(Uuid::new_v4());
    changed_id["paragraphs"][0]["material_id"] = Value::Null;
    changed_id["layout"] = json!({});
    call(
        t,
        &t.reader,
        "PUT",
        &path,
        json!({"expected_revision":2,"title":"写案","document":changed_id}),
        404,
    )
    .await;
    let updated = call(
        t,
        &t.reader,
        "PUT",
        &path,
        json!({"expected_revision":2,"title":"带占位的写案","document":edited}),
        200,
    )
    .await;
    assert_eq!(updated["revision"], 3);
    assert!(!updated.to_string().contains(FIRST));
    let original: Value =
        sqlx::query_scalar("SELECT document FROM insights_personal_writing_plan WHERE plan_ref=$1")
            .bind(aid)
            .fetch_one(t.db.pool())
            .await
            .unwrap();
    assert_eq!(original["paragraphs"][0]["text"], linked);
    assert_eq!(original["paragraphs"][1]["text"], "撤证后也能继续手写");
    assert_eq!(t.ledger().await, before);
}

#[tokio::test]
#[ignore = "isolated PostgreSQL with synthetic work and multiple permission domains"]
async fn research_contract_writing_plan_cross_domain_expression() {
    let t = Proof::new().await;
    let seed = t.seed(false).await;
    let domain = alternate_domain(&t).await;
    let (material, revision) =
        materials::seed_with(&t, "first", FIRST, MATH, false, seed.first).await;
    let plan = Uuid::new_v4();
    let work_card = Uuid::new_v4();
    let mut current = json!({
        "plan_ref":plan,"domain_ref":domain,"title":"跨行业表达",
        "document":{"materials":[{"id":work_card,"source":work_source(&t).await,"usage":"adopted","slot":"visual"}],
            "paragraphs":[{"id":Uuid::new_v4(),"material_id":work_card,"text":"作者手写图序"}],"layout":{}}
    });
    let rejected = call(&t, &t.reader, "POST", LIST, current.clone(), 422).await;
    assert_eq!(rejected["code"], "invalid_material_binding");
    assert_eq!(
        rejected["details"],
        json!({"material_id":work_card,"index":0,"field":"paragraphs"})
    );
    // Keep the writer's own prose independent from a reference-only source.
    current["document"]["paragraphs"][0]["material_id"] = Value::Null;
    let made = call(&t, &t.reader, "POST", LIST, current.clone(), 200).await;
    assert_eq!(made["sources"][0]["expression_only"], true);
    assert_eq!(made["sources"][0]["text"], Value::Null);
    assert_eq!(made["sources"][0]["title"], TITLE);
    assert_eq!(made["document"]["materials"][0]["usage"], "reference_only");
    assert_eq!(made["document"]["materials"][0]["slot"], "visual");
    assert_eq!(made["document"]["paragraphs"][0]["text"], "作者手写图序");

    let mut invalid = current;
    invalid["plan_ref"] = json!(Uuid::new_v4());
    invalid["document"]["materials"][0]["source"] = json!({
        "kind":"reader_quote","material_ref":material,"revision_ref":revision,"evidence_ref":seed.first,
    });
    call(&t, &t.reader, "POST", LIST, invalid, 404).await;
}
