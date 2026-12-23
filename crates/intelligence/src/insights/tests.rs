use super::*;
use rules::Rules;
use serde_json::json;
fn defaults() -> Rules {
    serde_json::from_str(include_str!("defaults.json")).unwrap()
}

#[test]
fn x01_to_x18() {
    let r = defaults();
    assert!(r.valid());
    for key in ["like_count", "collect_count", "comment_count"] {
        let mut input = json!({"like_count":1000,"collect_count":1000,"comment_count":1000});
        input[key] = json!(null);
        let d = r.external(&input, 30, 20, false);
        assert_eq!(d["external_tier"], "data_pending");
        assert_eq!(d["channel_a_eligible"], false);
        assert_eq!(d["channel_b_eligible"], true);
    }
    for (p, s, t, n, h, tier) in [
        (600, 120, 300, 30, 4, "high_discussion"),
        (600, 120, 300, 5, 4, "high_discussion"),
        (200, 30, 150, 30, 15, "hook_induced"),
        (200, 30, 150, 30, 14, "high_discussion"),
        (1000, 50, 100, 10, 4, "viral_allround"),
        (1000, 499, 99, 10, 6, "like_breakout"),
        (1000, 500, 0, 0, 0, "viral_allround"),
        (150, 300, 20, 10, 0, "high_save_utility"),
        (250, 300, 20, 10, 0, "like_breakout"),
        (400, 500, 10, 10, 0, "high_save_utility"),
        (50, 10, 100, 10, 0, "high_discussion"),
        (200, 300, 99, 9, 8, "high_save_utility"),
        (0, 300, 20, 0, 0, "high_save_utility"),
        (199, 299, 99, 10, 1, "regular_sample"),
        (200, 0, 0, 0, 0, "like_breakout"),
        (1600, 900, 500, 9, 9, "viral_allround"),
        (1600, 900, 500, 10, 9, "hook_induced"),
        (0, 0, 0, 0, 0, "regular_sample"),
        (i64::MAX, i64::MAX, 0, 0, 0, "viral_allround"),
    ] {
        let input = json!({"like_count":p,"collect_count":s,"comment_count":t});
        let d = r.external(&input, n, h, false);
        assert_eq!(d["external_tier"], tier);
        assert_eq!(
            d["channel_a_auto"],
            !matches!(tier, "hook_induced" | "regular_sample")
        );
        assert_eq!(d["channel_b_eligible"], n > 0);
        assert_eq!(d["comment_plan_eligible"], true);
        assert_eq!(d["hook_ratio_bps"].is_null(), n == 0);
        assert_eq!(
            d["hook_check_state"] == "UNCHECKED_LOW_SAMPLE",
            t >= 100 && n < 10
        );
        assert_eq!(d["reason_codes"][0], tier);
        let manual = r.external(&input, n, h, true);
        assert_eq!(manual["channel_a_eligible"], true);
        assert_eq!(manual["external_tier"], tier);
    }
}
#[test]
fn normalization_and_author() {
    let r = defaults();
    assert!(r.is_hook("扣！ １", false));
    for n in [18, 19] {
        assert_eq!(
            r.is_hook(&format!("求分享{}", "呀".repeat(n - 3)), false),
            n == 18
        );
    }
    for n in [25, 26] {
        assert_eq!(r.is_hook(&"作".repeat(n), true), n == 25);
    }
    assert!(!r.is_hook("普通回复", false));
    assert!(r.is_hook(
        "我把内容整理了一遍，还有不清楚的话欢迎联系我，发私信也行",
        true
    ));
    assert_eq!(
        ["求分享", "求分享"]
            .iter()
            .filter(|s| r.is_hook(s, true))
            .count(),
        2
    );
}
#[test]
fn o01_to_o13() {
    for (v, c, t, s, age, perf, cover, diag) in [
        (
            9138,
            1740,
            -1,
            -1,
            7,
            "read_qualified",
            "cover_weak",
            "read_hit_weak_cover",
        ),
        (
            1800,
            2780,
            20,
            50,
            7,
            "regular_perf",
            "cover_excellent",
            "excellent_cover_retest",
        ),
        (
            5000,
            2500,
            -1,
            -1,
            7,
            "read_qualified",
            "cover_excellent",
            "dual_benchmark",
        ),
        (
            4999,
            1800,
            100,
            -1,
            7,
            "high_engage_potential",
            "cover_pass",
            "",
        ),
        (
            4999,
            2499,
            -1,
            300,
            7,
            "high_engage_potential",
            "cover_pass",
            "",
        ),
        (4999, 1799, 99, 299, 7, "regular_perf", "cover_weak", ""),
        (4999, -1, 99, -1, 7, "data_pending", "ctr_pending", ""),
        (-1, -1, -1, -1, 7, "data_pending", "ctr_pending", ""),
        (0, 0, 0, 0, 7, "regular_perf", "cover_weak", ""),
        (5200, -1, -1, -1, 3, "read_qualified", "ctr_pending", ""),
        (800, -1, -1, -1, 3, "immature", "ctr_pending", ""),
        (800, 10000, 0, 0, 6, "immature", "cover_excellent", ""),
        (800, -1, 0, 0, 7, "regular_perf", "ctr_pending", ""),
        (6000, -1, 0, 0, -1, "read_qualified", "ctr_pending", ""),
    ] {
        let val = |x: i32| (x >= 0).then_some(x);
        let d=defaults().own(&json!({"view_count":val(v),"cover_ctr_bps":val(c),"comment_count":val(t),"collect_count":val(s),"age_days":val(age)}));
        assert_eq!(d["own_perf_tier"], perf);
        assert_eq!(d["cover_ctr_tier"], cover);
        assert_eq!(d["diagnosis"].as_str().unwrap_or(""), diag);
        assert_eq!(d["early_qualified"], (0..7).contains(&age) && v >= 5000);
        assert_eq!(d["read_due"], age >= 7 && v < 0);
        assert_eq!(d["ctr_due"], age >= 7 && c < 0);
        assert!(d["external_tier"].is_null());
        for k in [
            "channel_a_eligible",
            "channel_b_eligible",
            "comment_plan_eligible",
        ] {
            assert_eq!(d[k], false);
        }
    }
}

#[tokio::test]
#[ignore = "requires a disposable migrated snapshot"]
async fn replay() {
    let url = std::env::var("INSIGHTS_PROOF_URL").unwrap();
    let target = url::Url::parse(&url).unwrap();
    assert!(matches!(target.host_str(), Some("127.0.0.1" | "localhost")));
    assert!(target.path().starts_with("/insights_"));
    let db = linggan_storage_postgres::Database::connect(&url)
        .await
        .unwrap();
    for _ in 0..100 {
        advance(&db, None).await.unwrap();
        if !sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT FROM insights_projection_run WHERE stage IN ('queued','running')) OR EXISTS(SELECT FROM insights_dirty)").fetch_one(db.pool()).await.unwrap(){
   let blocked:i64=sqlx::query_scalar("SELECT count(*) FROM insights_comment_plan p JOIN insights_unavailable_content x USING(content_public_ref) WHERE status<>'cancelled'").fetch_one(db.pool()).await.unwrap();
   assert_eq!(blocked,0);
   return;
  }
    }
    panic!("projection did not catch up");
}
