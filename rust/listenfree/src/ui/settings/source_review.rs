//! UI uses the same durable permission store as the trusted core.
// Edited only after explicit user review; no script executes here.
pub(super) use meliora_core::source_store::{
    PendingSource, SourceRecord, approve_origins, list, remove, revoke_origins,
};
