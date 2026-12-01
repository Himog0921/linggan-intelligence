//! Publish an explicitly reviewed file and inspect the effective Topic Map catalog.
use linggan_intelligence::topic_catalog::{publish_catalog, read_catalog};
use linggan_storage_postgres::Database;
use uuid::Uuid;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let domain = args.get(1).ok_or("expected domain UUID")?.parse::<Uuid>()?;
    let db = Database::connect(&std::env::var("LINGGAN_LOCAL_DATABASE_URL")?).await?;
    let result = match args.as_slice() {
        [mode, _] if mode == "read" => read_catalog(&db, domain).await?,
        [mode, _, path, sha] if mode == "publish" => {
            let file = std::fs::read_to_string(path)?;
            publish_catalog(&db, domain, &file, sha).await?
        }
        _ => {
            return Err(
                "usage: linggan-topic-catalog read DOMAIN | publish DOMAIN FILE SHA256".into(),
            );
        }
    };
    println!("{}", serde_json::to_string_pretty(&result)?);
    Ok(())
}
