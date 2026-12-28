//! Bound the number of comment targets in one current research unit.

pub const UNIT_MAX_TARGETS: usize = 20;

/// Planning estimate of one target's output, in tokens.
pub const OUTPUT_TOKENS_PER_TARGET: usize = 300;
pub const UNIT_MAX_OUTPUT_ESTIMATE: usize = 8_000;

/// How many targets one unit may hold after `truncations` earlier cut-offs.
pub fn capacity(truncations: u32) -> usize {
    let base = UNIT_MAX_TARGETS.min(UNIT_MAX_OUTPUT_ESTIMATE / OUTPUT_TOKENS_PER_TARGET);
    (base >> truncations.min(16)).max(1)
}
