//! Bounded import of comment research completed in the Codex session.
use linggan_intelligence::insights::research::channel_b::session;
use linggan_storage_postgres::Database;
use uuid::{Uuid, uuid};

const OPERATING: Uuid = uuid!("00000000-0000-4000-8000-000000000001");
const PROFILES: [Uuid; 4] = [
    uuid!("21f0aebd-fc35-4e41-a1d4-84fc49bca0f7"),
    uuid!("0b450261-8287-444b-8709-6ca20afa80af"),
    uuid!("38144595-587a-4ec8-9940-b17d7dd7ddd4"),
    uuid!("f37e5153-8e5a-4fa1-b4d9-0b272d7d6162"),
];

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let url = std::env::var("LINGGAN_LOCAL_DATABASE_URL")?;
    let local = url::Url::parse(&url).map_err(|_| "invalid local database")?;
    if local.scheme() != "postgresql"
        || local.host_str() != Some("127.0.0.1")
        || !matches!(local.path(), "/proof" | "/linggan_intelligence_dev")
        || local.query().is_some()
        || local.fragment().is_some()
    {
        return Err("expected the designated local database or restored proof".into());
    }
    let db = Database::connect(&url).await?;
    match args.as_slice() {
        [mode] if mode == "--export" => {
            let rows = session::export(&db, OPERATING, &PROFILES).await?;
            println!("{}", serde_json::to_string_pretty(&rows)?);
        }
        [mode, path] if matches!(mode.as_str(), "--check" | "--commit") => {
            let input = std::fs::read_to_string(path)?;
            let report = session::import(
                &db,
                OPERATING,
                &PROFILES,
                "GPT-6.2 sol",
                &input,
                mode == "--commit",
            )
            .await?;
            println!("{}", serde_json::to_string(&report)?);
        }
        _ => return Err("expected --export or --check/--commit path".into()),
    }
    Ok(())
}
