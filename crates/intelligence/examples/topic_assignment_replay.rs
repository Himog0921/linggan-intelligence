use serde_json::Value;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let validate = match std::env::args().nth(1).as_deref() {
        Some("prepare") => false,
        Some("validate") => true,
        _ => return Err("expected prepare or validate".into()),
    };
    let request: Value = serde_json::from_reader(std::io::stdin().lock())?;
    let result =
        linggan_intelligence::ai_foundation::topic_research::replay_author(&request, validate)?;
    serde_json::to_writer(std::io::stdout().lock(), &result)?;
    Ok(())
}
