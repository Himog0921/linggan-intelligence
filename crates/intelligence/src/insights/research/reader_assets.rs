//! Reader materials and independently extracted task leads use the research ledger.
mod compare;
mod context;
mod discovery;
mod dispatch_receipt;
mod publish;
#[cfg(test)]
mod tests;

pub(super) use discovery::{
    DISCOVERY_METHOD, DiscoveryTarget, discovery_payload, discovery_schema,
};

pub(super) use publish::{MATERIAL_SCHEMA, TASK_SCHEMA, publish_discovery_in, publish_in};

pub(super) use discovery::accept_discovery;
