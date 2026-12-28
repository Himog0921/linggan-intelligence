//! Independent CLI collection and dossier read proof.
use super::*;
use uuid::Uuid;
#[allow(dead_code)]
#[path = "../../../../crates/evidence/tests/support/research_dossier_fixture.rs"]
mod dossier;

async fn cli_actor(
    db: &linggan_storage_postgres::Database,
    member: Uuid,
    token: &str,
    researcher: bool,
) -> (Option<Uuid>, String) {
    if !researcher {
        return (None, token.to_owned());
    }
    let uid = ops_auth_tests::active_member(db.pool(), "researcher@example.test", "operator").await;
    sqlx::query("INSERT INTO linggan_cli_research(grant_ref,member_ref,domain_ref,granted_by) VALUES(gen_random_uuid(),$1,$2,$3)")
        .bind(uid).bind(dossier::DOMAIN).bind(member).execute(db.pool()).await.unwrap();
    let t = Uuid::new_v4().simple().to_string();
    ops_auth_tests::stored_session(db.pool(), uid, &t, "-1 minute", "1 hour").await;
    (Some(uid), t)
}

fn run_cli_as(origin: &str, token: &str, args: &[&str]) -> Value {
    let output = std::process::Command::new(std::env::var_os("LGI_PROOF_BIN").unwrap())
        .env("LGI_SESSION", token)
        .env("LGI_SERVER", origin)
        .args(["--json", "--domain", &dossier::DOMAIN.to_string()])
        .args(args)
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(output.status.success(), "{args:?}: {v}");
    v["data"].clone()
}
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires LGI_PROOF_BIN and isolated PostgreSQL"]
async fn cli_keyword_sample_as_researcher() {
    use super::collection_single_run_tests::run_fixture as station;
    use linggan_evidence::collection_run_progress::advance_runs;

    let db = dossier::fixture::proof_database(&format!("sample_{}", Uuid::new_v4().simple())).await;
    let (install, credential) = station::station(&db).await;
    let admin = ops_auth_tests::active_member(db.pool(), "admin@example.test", "admin").await;
    let (_, token) = cli_actor(&db, admin, "", true).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let application = app_with_database(db.clone());
    let server = tokio::spawn(async move { axum::serve(listener, application).await.unwrap() });
    let cli = |args: &[&str]| run_cli_as(&origin, &token, args);
    let key = Uuid::new_v4().to_string();
    let args = [
        "keywords",
        "collect",
        "合成调研",
        "--limit",
        "2",
        "--request-id",
        &key,
        "--apply",
    ];
    let result = cli(&args);
    let run = result["runRef"].as_str().unwrap();
    assert_eq!(cli(&args)["replayed"], true);
    assert_eq!(cli(&["keywords", "receipt", &key])["runRef"], run);
    let search = station::next(&db, install, &credential).await;
    let records=(1..=2).map(|n| {
        let note=format!("clisample{n}");
        json!({"kind":"discovery_card","resultPosition":n,
            "sourceObject":{"platform":"xhs","type":"content","externalId":note},
            "payload":{"noteId":note,"title":"合成目录","url":format!("https://www.xiaohongshu.com/explore/{note}?xsec_token=SYNTHETIC_FIXTURE&xsec_source=pc_user")}})
    }).collect();
    station::deliver(
        &db,
        install,
        &search,
        "discovery_search",
        records,
        json!({"basis":"maximum_quota","maximumQuota":2,"query":"合成调研"}),
    )
    .await;
    advance_runs(&db).await.unwrap();
    for _ in 0..2 {
        let detail = station::next(&db, install, &credential).await;
        let note = &detail["target"]["contentExternalId"];
        station::deliver(&db,install,&detail,"content_detail",vec![json!({
            "kind":"content_detail","sourceObject":{"platform":"xhs","type":"content","externalId":note},
            "payload":{"noteId":note,"title":"合成详情","bodyText":"合成正文","likedCount":12}
        })],json!({"basis":"known_set","contentExternalId":note})).await;
        advance_runs(&db).await.unwrap();
    }
    let progress = cli(&["keywords", "status", run]);
    assert_eq!(progress["selected_works"], 2);
    assert_eq!(progress["ended"], true, "{progress}");
    let works = cli(&["keywords", "works", run]);
    assert_eq!(works["total"], 2);
    for item in works["items"].as_array().unwrap() {
        let id = item["publicRef"].as_str().unwrap();
        assert_eq!(cli(&["works", "dossier", id])["dossier"]["workRef"], id);
        assert_eq!(cli(&["works", "metadata", id])["workRef"], id);
    }
    server.abort();
}
