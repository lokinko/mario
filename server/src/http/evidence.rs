//! User-owned research originals, tags and attachments.
use super::context::EvidenceContext;
use crate::models::research::ResearchEvidenceTagsInput;
use crate::models::research::{ResearchAttachmentDownload, ResearchEvidence};
use crate::models::research::{ResearchEvidenceInput, ResearchEvidenceStatusInput};
use crate::ports::user_records::EvidenceAccount;
use axum::extract::Path;
use axum::routing::{get, put};
use axum::{Json, Router};
pub(super) fn router() -> Router {
    Router::new()
        .route(
            "/api/research-evidence",
            get(research_evidence)
                .post(add_research_evidence)
                .layer(axum::extract::DefaultBodyLimit::max(8 * 1024 * 1024)),
        )
        .route(
            "/api/research-evidence/{id}/attachments/{attachment_id}",
            get(research_attachment),
        )
        .route(
            "/api/research-evidence/{id}/status",
            put(set_research_evidence_status),
        )
        .route(
            "/api/research-evidence/{id}/tags",
            put(set_research_evidence_tags),
        )
}
handlers! {
    research_evidence(s: EvidenceContext) -> Vec<ResearchEvidence> => s.account().research_evidence_summary()?;
    add_research_evidence(s: EvidenceContext, Json(i): Json<ResearchEvidenceInput>) -> ResearchEvidence => s.account().add_research_evidence(&i)?;
    set_research_evidence_status(s: EvidenceContext, Path(id): Path<String>, Json(i): Json<ResearchEvidenceStatusInput>) -> ResearchEvidence => s.account().set_research_evidence_status(&id, i.active)?;
    set_research_evidence_tags(s: EvidenceContext, Path(id): Path<String>, Json(i): Json<ResearchEvidenceTagsInput>) -> ResearchEvidence => s.account().set_research_evidence_tags(&id, &i)?;
    research_attachment(s: EvidenceContext, Path((id, aid)): Path<(String, String)>) -> ResearchAttachmentDownload => s.account().research_attachment(&id, &aid)?;
}
