//! Shared test-only database schema and fixture primitives for workspace proof suites.
//!
//! Added strictly under `[dev-dependencies]` of workspace crates so `FULL_MIGRATIONS` and
//! isolated PostgreSQL schema helpers are compiled once as an `.rlib` instead of re-included
//! across dozens of integration test binaries via `#[path = "..."]`.

pub mod schema;
