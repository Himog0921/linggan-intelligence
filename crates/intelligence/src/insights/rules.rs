//! V1.2. All comparisons use the exact inputs, never the displayed rounded percentage.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use unicode_normalization::UnicodeNormalization;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Rules {
    pub external_viral_min_likes: i64,
    pub external_viral_min_collects: i64,
    pub external_high_discussion_min_comments: i64,
    pub external_hook_min_sample_comments: i64,
    pub external_hook_ratio_bps: i64,
    pub external_high_save_min_collects: i64,
    pub external_high_save_abs_collects: i64,
    pub external_high_save_like_ratio_bps: i64,
    pub external_like_breakout_min_likes: i64,
    pub own_maturity_days: i64,
    pub own_read_qualified_min_views: i64,
    pub own_high_engage_min_comments: i64,
    pub own_high_engage_min_collects: i64,
    pub own_cover_pass_min_bps: i64,
    pub own_cover_excellent_min_bps: i64,
    pub phrases: Vec<String>,
}
impl Rules {
    pub fn valid(&self) -> bool {
        let value = json!(self);
        value
            .as_object()
            .unwrap()
            .iter()
            .all(|(key, v)| key == "phrases" || v.as_i64().is_some_and(|x| x > 0))
            && self.external_hook_ratio_bps <= 10000
            && self.own_cover_pass_min_bps < self.own_cover_excellent_min_bps
            && self.own_cover_excellent_min_bps <= 10000
            && !self.phrases.is_empty()
            && self.phrases.iter().all(|x| !x.trim().is_empty())
    }

    pub fn is_hook(&self, text: &str, author: bool) -> bool {
        let normalized: String = text.nfkc().filter(|c| c.is_alphanumeric()).collect();
        let n = normalized.chars().count();
        (n <= 18 && self.phrases.iter().any(|p| normalized.contains(p)))
            || (author
                && (n <= 25
                    || ["私信", "私聊", "私发", "看私", "发你"]
                        .iter()
                        .any(|p| normalized.contains(p))))
    }

    pub fn external(&self, input: &Value, n: i64, h: i64, nominated: bool) -> Value {
        let (p, s, t) = (
            input["like_count"].as_i64(),
            input["collect_count"].as_i64(),
            input["comment_count"].as_i64(),
        );
        let high = t.is_some_and(|x| x >= self.external_high_discussion_min_comments);
        let check = if !high {
            "NOT_APPLICABLE"
        } else if n < self.external_hook_min_sample_comments {
            "UNCHECKED_LOW_SAMPLE"
        } else if i128::from(h) * 10000 >= i128::from(n) * i128::from(self.external_hook_ratio_bps)
        {
            "CHECKED_HOOK_INDUCED"
        } else {
            "CHECKED_CLEAN"
        };
        let tier = match (p, s, t) {
            (Some(p), Some(s), Some(_)) if check != "CHECKED_HOOK_INDUCED" => {
                if p >= self.external_viral_min_likes
                    && (s >= self.external_viral_min_collects || high)
                {
                    "viral_allround"
                } else if high {
                    "high_discussion"
                } else if s >= self.external_high_save_min_collects
                    && (s >= self.external_high_save_abs_collects
                        || i128::from(s) * 10000
                            >= i128::from(p) * i128::from(self.external_high_save_like_ratio_bps))
                {
                    "high_save_utility"
                } else if p >= self.external_like_breakout_min_likes {
                    "like_breakout"
                } else {
                    "regular_sample"
                }
            }
            (Some(_), Some(_), Some(_)) => "hook_induced",
            _ => "data_pending",
        };
        let auto = matches!(
            tier,
            "viral_allround" | "high_discussion" | "high_save_utility" | "like_breakout"
        );
        let mut reasons = vec![tier];
        if tier == "data_pending" {
            reasons.push("metrics_pending");
        }
        if check == "UNCHECKED_LOW_SAMPLE" {
            reasons.push("low_sample");
        }
        json!({"identity_state":"external","external_tier":tier,"own_perf_tier":null,"cover_ctr_tier":null,
   "reason_codes":reasons,"hook_check_state":check,"sampled_comment_count":n,"hook_matched_count":h,
   "hook_ratio_bps":(n>0).then(||(i128::from(h)*10000/i128::from(n)) as i64),
   "channel_a_auto":auto,"nominated":nominated,"channel_a_eligible":auto||nominated,
   "channel_b_eligible":n>0,"comment_plan_eligible":true,"review_only":false,"featured":auto})
    }

    pub fn own(&self, input: &Value) -> Value {
        let views = input["view_count"].as_i64();
        let days = input["age_days"].as_i64();
        let mature = days.is_some_and(|d| d >= self.own_maturity_days);
        let maturity = if mature {
            "mature"
        } else if days.is_none() {
            "date_pending"
        } else {
            "immature"
        };
        let hit = views.is_some_and(|v| v >= self.own_read_qualified_min_views);
        let s = input["collect_count"].as_i64();
        let t = input["comment_count"].as_i64();
        let engagement = if s.is_some_and(|s| s >= self.own_high_engage_min_collects)
            || t.is_some_and(|t| t >= self.own_high_engage_min_comments)
        {
            "high"
        } else if s.is_none() || t.is_none() {
            "pending"
        } else {
            "regular"
        };
        let perf = if hit {
            "read_qualified"
        } else if days.is_none() {
            "data_pending"
        } else if !mature {
            "immature"
        } else if views.is_none() {
            "data_pending"
        } else {
            match engagement {
                "high" => "high_engage_potential",
                "regular" => "regular_perf",
                _ => "data_pending",
            }
        };
        let ctr = input["cover_ctr_bps"]
            .as_i64()
            .filter(|v| (0..=10000).contains(v));
        let cover = match ctr {
            None => "ctr_pending",
            Some(v) if v >= self.own_cover_excellent_min_bps => "cover_excellent",
            Some(v) if v >= self.own_cover_pass_min_bps => "cover_pass",
            _ => "cover_weak",
        };
        let excellent = cover == "cover_excellent";
        let diagnosis = match (hit, cover) {
            (true, "cover_weak") => Some("read_hit_weak_cover"),
            (true, "cover_excellent") => Some("dual_benchmark"),
            (false, "cover_excellent") if mature && views.is_some() => {
                Some("excellent_cover_retest")
            }
            _ => None,
        };
        let mut reasons = vec![perf, cover];
        if days.is_none() {
            reasons.push("date_pending");
        }
        if mature && views.is_none() {
            reasons.push("read_pending");
        }
        if mature && !hit && views.is_some() && engagement == "pending" {
            reasons.push("engagement_pending");
        }
        json!({"identity_state":"own","external_tier":null,"own_perf_tier":perf,"cover_ctr_tier":cover,
    "reason_codes":reasons,"maturity_state":maturity,"early_qualified":hit&&maturity=="immature",
    "read_due":mature&&views.is_none(),"ctr_due":mature&&ctr.is_none(),"engagement_state":engagement,
    "cover_review_flag":excellent,"diagnosis":diagnosis,"review_only":true,"featured":hit||excellent,
    "channel_a_auto":false,"channel_a_eligible":false,"channel_b_eligible":false,"comment_plan_eligible":false})
    }
}
