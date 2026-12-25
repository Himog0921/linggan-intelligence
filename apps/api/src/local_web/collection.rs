//! Collection read projections shared by the JSON endpoints. Page rendering lives in apps/web.
pub mod collection_control_rule_view {
    include!("collection_control_rule_view.rs");
}
pub mod collection_control_surface_view {
    include!("collection_control_surface_view.rs");
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SchedulerState {
    Running,
    Stale,
    Unreadable,
}

#[derive(Clone, Copy)]
pub struct SurfaceState {
    pub total_targets: Option<i64>,
    pub monitoring_targets: Option<i64>,
    pub archiving_targets: Option<i64>,
    pub scheduler_state: SchedulerState,
}
