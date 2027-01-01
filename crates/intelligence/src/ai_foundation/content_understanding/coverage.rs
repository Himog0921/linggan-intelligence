//! Current Core coverage qualification helper (used in history_postgres tests).

#[cfg(test)]
fn classify(saved: &[String], current: &str, ready: bool) -> &'static str {
    if saved
        .iter()
        .any(|identity| qualified(identity, current, ready))
    {
        "available"
    } else {
        "stale"
    }
}

pub(super) fn qualified(saved: &str, current: &str, ready: bool) -> bool {
    ready && saved == current
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn current_core_requires_same_material_and_current_readiness() {
        let saved = vec!["older".into(), "current".into()];
        assert_eq!(classify(&saved, "current", true), "available");
        assert_eq!(classify(&saved, "new", true), "stale");
        assert_eq!(classify(&saved, "current", false), "stale");
    }
}
