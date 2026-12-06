import { httpRequest, sendJson } from "../lib/httpClient";
import type * as UserTypes from "../types/user";
const enc = encodeURIComponent;
export const getResearchEvidence = () =>
  httpRequest<UserTypes.ResearchEvidence[]>("/research-evidence");
export const saveResearchEvidence = (
  evidence: UserTypes.ResearchEvidenceInput,
) =>
  sendJson<UserTypes.ResearchEvidence>("/research-evidence", "POST", evidence);
export const getResearchAttachment = (eId: string, aId: string) =>
  httpRequest<{ name: string; dataBase64: string }>(
    `/research-evidence/${enc(eId)}/attachments/${enc(aId)}`,
  );
export const setResearchEvidenceStatus = (id: string, active: boolean) =>
  sendJson<UserTypes.ResearchEvidence>(
    `/research-evidence/${enc(id)}/status`,
    "PUT",
    {
      active,
    },
  );
export const setResearchEvidenceTags = (
  id: string,
  tags: UserTypes.ResearchEvidenceTags,
) =>
  sendJson<UserTypes.ResearchEvidence>(
    `/research-evidence/${enc(id)}/tags`,
    "PUT",
    tags,
  );
