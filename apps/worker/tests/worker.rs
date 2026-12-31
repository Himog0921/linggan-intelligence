#![recursion_limit = "256"]

#[allow(dead_code)]
#[path = "../../../crates/evidence/tests/support/material_fixture.rs"]
pub(crate) mod fixture;
#[allow(dead_code)]
#[path = "../../../crates/evidence/tests/support/research_dossier_fixture.rs"]
mod research_dossier_fixture;
#[allow(dead_code)]
#[path = "../../../crates/intelligence/tests/support/comment_research_fixture.rs"]
mod comment_research_fixture;
#[allow(dead_code)]
#[path = "../../../crates/intelligence/tests/support/content_workbench_fixture.rs"]
mod content_workbench_fixture;
#[allow(dead_code)]
#[path = "../../../crates/intelligence/tests/support/ai_service_fixture.rs"]
mod ai_service_fixture;
#[allow(dead_code)]
#[path = "../../../crates/intelligence/tests/support/ai_service_endpoint.rs"]
mod ai_service_endpoint;
#[allow(dead_code)]
#[path = "../../../crates/intelligence/tests/support/ai_writing_fixture.rs"]
mod setup;
#[allow(dead_code)]
#[path = "../../../crates/intelligence/tests/support/ai_writing_endpoint.rs"]
mod wire;
#[allow(dead_code)]
#[path = "support/ocr_audit_endpoint.rs"]
mod ocr_audit_endpoint;
#[allow(dead_code)]
#[path = "support/ocr_image_fixture.rs"]
mod ocr_image_fixture;

#[path = "ai_worker_contract.rs"]
mod ai_worker_contract;
#[path = "audio_extract_absent_audio_postgres.rs"]
mod audio_extract_absent_audio_postgres;
#[path = "ocr_cleanup_postgres.rs"]
mod ocr_cleanup_postgres;
#[path = "ocr_recognition_postgres.rs"]
mod ocr_recognition_postgres;
#[path = "startup_contract.rs"]
mod startup_contract;
