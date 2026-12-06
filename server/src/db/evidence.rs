//! User research originals and attachments; never writes analysis history.
use crate::db::validation::{research_evidence_tags, validate_research_evidence};
use crate::models::research as rm;
use crate::storage::{params, OptionalRow};
use crate::{db::Database, AppError, AppResult};
use chrono::Utc;
use uuid::Uuid;
impl Database {
    pub fn research_evidence(&self) -> AppResult<Vec<rm::ResearchEvidence>> {
        self.load_research_evidence(true)
    }
    /// Lightweight list projection for UI display: omits large attachment `extracted_text` payloads.
    pub fn research_evidence_summary(&self) -> AppResult<Vec<rm::ResearchEvidence>> {
        self.load_research_evidence(false)
    }
    fn load_research_evidence(&self, include_text: bool) -> AppResult<Vec<rm::ResearchEvidence>> {
        let conn = self.conn()?;
        let mut evidence: Vec<rm::ResearchEvidence> = conn.query_json_vec(
            "SELECT json_build_object('id',id,'assetName',asset_name,'title',title,'publisher',publisher,'sourceUrl',source_url,'sourceTier',source_tier,'evidenceType',evidence_type,'stance',stance,'asOfDate',as_of_date,'claim',claim,'notes',notes,'active',active<>0,'capturedAt',captured_at,'category',category,'attachments','[]'::json)::text FROM research_evidence ORDER BY active DESC, captured_at DESC, id ASC",
            [],
        )?;
        let att_sql = if include_text {
            "SELECT evidence_id, json_build_object('id',id,'name',name,'byteSize',byte_size,'extractedText',extracted_text,'extractionNote',extraction_note)::text FROM research_attachments ORDER BY id"
        } else {
            "SELECT evidence_id, json_build_object('id',id,'name',name,'byteSize',byte_size,'extractedText','','extractionNote',extraction_note)::text FROM research_attachments ORDER BY id"
        };
        let mut by_ev = std::collections::HashMap::<String, Vec<rm::ResearchAttachment>>::new();
        for (id, payload) in conn.query_rows::<(String, String)>(att_sql, [])? {
            by_ev
                .entry(id)
                .or_default()
                .push(serde_json::from_str(&payload)?);
        }
        for item in &mut evidence {
            item.attachments = by_ev.remove(&item.id).unwrap_or_default();
        }
        Ok(evidence)
    }
    pub fn add_research_evidence(
        &self,
        input: &rm::ResearchEvidenceInput,
    ) -> AppResult<rm::ResearchEvidence> {
        validate_research_evidence(input)?;
        let tags = research_evidence_tags(&input.asset_name, &input.category)?;
        let attachments = input
            .attachments
            .iter()
            .map(crate::attachments::prepare)
            .collect::<AppResult<Vec<_>>>()?;
        let mut title: String = input
            .content
            .lines()
            .find(|l| !l.trim().is_empty())
            .unwrap_or_default()
            .trim()
            .chars()
            .take(80)
            .collect();
        if title.is_empty() {
            title = input
                .attachments
                .iter()
                .map(|f| f.name.as_str())
                .collect::<Vec<_>>()
                .join("、")
                .chars()
                .take(80)
                .collect();
        }
        let ev = rm::ResearchEvidence {
            attachments,
            id: Uuid::new_v4().to_string(),
            asset_name: tags.asset_name,
            category: tags.category,
            title,
            publisher: "用户保存的原始资料".into(),
            source_url: String::new(),
            source_tier: "用户资料（待核实）".into(),
            evidence_type: "user_source_text".into(),
            stance: "背景".into(),
            as_of_date: String::new(),
            claim: input.content.clone(),
            notes: String::new(),
            active: true,
            captured_at: Utc::now().to_rfc3339(),
        };
        let mut conn = self.conn()?;
        let tx = conn.transaction()?;
        tx.execute(
            "INSERT INTO research_evidence (id,asset_name,title,publisher,source_url,source_tier,evidence_type,stance,as_of_date,claim,notes,active,captured_at,category) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,1,$12,$13)",
            params![ev.id, ev.asset_name, ev.title, ev.publisher, ev.source_url, ev.source_tier, ev.evidence_type, ev.stance, ev.as_of_date, ev.claim, ev.notes, ev.captured_at, ev.category],
        )?;
        for (m, f) in ev.attachments.iter().zip(&input.attachments) {
            tx.execute(
                "INSERT INTO research_attachments (id,evidence_id,name,byte_size,data_base64,extracted_text,extraction_note) VALUES ($1,$2,$3,$4,$5,$6,$7)",
                params![m.id, ev.id, m.name, m.byte_size as i64, f.data_base64, m.extracted_text, m.extraction_note],
            )?;
        }
        tx.commit()?;
        Ok(ev)
    }
    pub fn research_attachment(
        &self,
        evidence_id: &str,
        attachment_id: &str,
    ) -> AppResult<rm::ResearchAttachmentDownload> {
        self.conn()?
            .query_row(
                "SELECT name,data_base64 FROM research_attachments WHERE evidence_id=$1 AND id=$2",
                params![evidence_id, attachment_id],
                |r| {
                    Ok(rm::ResearchAttachmentDownload {
                        name: r.get(0)?,
                        data_base64: r.get(1)?,
                    })
                },
            )
            .optional()?
            .ok_or_else(|| AppError::NotFound("找不到这份附件".into()))
    }
    fn update_evidence(
        &self,
        id: &str,
        sql: &str,
        p: &[&dyn crate::storage::ToSql],
        missing: &str,
    ) -> AppResult<rm::ResearchEvidence> {
        reject!(self.conn()?.execute(sql, p)? == 0, missing);
        self.research_evidence()?
            .into_iter()
            .find(|i| i.id == id)
            .ok_or_else(|| AppError::Validation(missing.into()))
    }
    pub fn set_research_evidence_status(
        &self,
        id: &str,
        active: bool,
    ) -> AppResult<rm::ResearchEvidence> {
        self.update_evidence(
            id,
            "UPDATE research_evidence SET active=$2 WHERE id=$1",
            params![id, i64::from(active)],
            "找不到要更新的研究证据",
        )
    }
    pub fn set_research_evidence_tags(
        &self,
        id: &str,
        input: &rm::ResearchEvidenceTagsInput,
    ) -> AppResult<rm::ResearchEvidence> {
        let tags = research_evidence_tags(&input.asset_name, &input.category)?;
        self.update_evidence(id, "UPDATE research_evidence SET asset_name=$2, category=$3 WHERE id=$1 AND evidence_type='user_source_text'", params![id, tags.asset_name, tags.category], "找不到要更新的参考资料")
    }
}
#[cfg(test)]
mod source_text_tests {
    use super::*;
    #[test]
    fn source_text_survives_storage_retrieval_archiving_and_export() {
        let (db, target) = (Database::test(), Database::test());
        let content = "  原始资料\n\n黄金储备变化：本期披露的完整原文。\n来源及日期尚未整理。\n  ";
        let created = db
            .add_research_evidence(
                &serde_json::from_value(serde_json::json!({"content": content})).unwrap(),
            )
            .unwrap();
        assert_eq!(
            (
                created.claim.as_str(),
                created.evidence_type.as_str(),
                created.source_tier.as_str(),
                created.source_url.as_str(),
                created.as_of_date.as_str()
            ),
            (content, "user_source_text", "用户资料（待核实）", "", "")
        );
        let found =
            crate::evidence::search_evidence("黄金储备", &db.research_evidence().unwrap(), 12);
        assert_eq!((found.len(), found[0].claim.as_str()), (1, content));
        let ser = serde_json::to_value(&found[0]).unwrap();
        assert_eq!(
            (&ser["claim"], &ser["asOfDate"]),
            (&serde_json::json!(content), &serde_json::json!(""))
        );
        target
            .import_sync_data(&db.export_sync_data().unwrap())
            .unwrap();
        assert_eq!(target.research_evidence().unwrap()[0].claim, content);
        db.set_research_evidence_status(&created.id, false).unwrap();
        assert!(
            crate::evidence::search_evidence("黄金储备", &db.research_evidence().unwrap(), 12)
                .is_empty()
        );
        assert_eq!(
            db.set_research_evidence_status(&created.id, true)
                .unwrap()
                .claim,
            content
        );
    }
}
