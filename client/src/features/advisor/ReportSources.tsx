import { useEffect, useState } from "react";
import { getResearchAttachment } from "../../api/evidence";
import { Act, ExternalLink } from "../../components/ui";
import { saveAttachmentDownload } from "../../lib/download";
import type * as AiTypes from "../../types/ai";
const labels: Record<string, string> = Object.fromEntries(
  "facts:本次事实卡,question:本轮原始消息,previousTurn:历史用户原话,currentQuantity:当前数量,quantityUnit:数量单位,unrealizedProfit:浮动盈亏,contract:期权合约,referencePrice:参考价,priceBasis:参考价口径,monthlySurplus:月结余,portfolioValue:资产总额,investmentValue:投资资产,cashValue:存款合计,weightPct:占比,targetPct:目标占比,deviationPct:偏差,profitPct:浮盈比例,liabilities:负债,priceDate:价格日期,priceSource:价格来源,marketValue:市值,costBasis:成本,monthlyIncome:月收入,monthlyExpense:月支出,emergencyFund:备用金,emergencyMonths:备用金月数,debtBalance:负债,concentrationPct:集中度,totalValue:资产总额,valuationDate:估值日期,currency:币种,horizonYears:投资期限,maxDrawdownPct:最大回撤"
    .split(",")
    .map((p) => p.split(":")),
);
const metaOnly = new Set(
  "name,symbol,currency,quantityUnit,baseCurrency".split(","),
);
const pctFields = new Set(
  "weightPct,targetPct,deviationPct,profitPct,concentrationPct,maxDrawdownPct".split(
    ",",
  ),
);
const moneyFields = new Set(
  "marketValue,costBasis,unrealizedProfit,monthlyIncome,monthlyExpense,monthlySurplus,emergencyFund,liabilities,debtBalance,portfolioValue,investmentValue,cashValue,totalValue,referencePrice".split(
    ",",
  ),
);
export interface PersonalFactSummary {
  id: string;
  title: string;
  detail: string;
}
const rec = (v: unknown) =>
  v && typeof v === "object" ? (v as Record<string, unknown>) : undefined;
const str = (o: Record<string, unknown> | undefined, k: string) =>
  o && typeof o[k] === "string" ? (o[k] as string) : "";
const pointer = (ctx: unknown, path: string): unknown =>
  path.startsWith("/")
    ? path
        .slice(1)
        .split("/")
        .reduce<unknown>(
          (v, k) => rec(v)?.[k.replace(/~1/g, "/").replace(/~0/g, "~")],
          ctx,
        )
    : undefined;
function formatVal(
  field: string,
  raw: string,
  r?: Record<string, unknown>,
  fallbackCur = "",
) {
  if (pctFields.has(field)) return `${raw}%`;
  if (field === "currentQuantity")
    return [raw, str(r, "quantityUnit")].filter(Boolean).join(" ");
  if (field === "horizonYears") return `${raw} 年`;
  if (field === "emergencyMonths") return `${raw} 个月`;
  return moneyFields.has(field)
    ? [raw, str(r, "currency") || fallbackCur].filter(Boolean).join(" ")
    : raw;
}
export function reportSources(trace?: AiTypes.AnalysisWorkflowTrace) {
  const catalog = new Map((trace?.evidenceCatalog ?? []).map((s) => [s.id, s])),
    used = new Map<string, AiTypes.AnalysisEvidenceReference>(),
    localByFact = new Map<number, string[]>(),
    groups = new Map<string, { title: string; entries: Map<string, string> }>(),
    baseCur = str(
      rec(pointer(trace?.personalContext, "/facts/summary")),
      "baseCurrency",
    );
  const record = (id: string, title: string, label: string, val: string) => {
    const g = groups.get(id) ?? { title, entries: new Map() };
    if (!g.entries.has(label)) g.entries.set(label, val);
    groups.set(id, g);
  };
  const processLocal = (path: string): string | undefined => {
    const userHistory = path.startsWith("/previousTurn/");
    if (
      userHistory &&
      path !== "/previousTurn/question" &&
      !/^\/previousTurn\/earlierQuestions\/(0|[1-9]\d*)$/.test(path)
    )
      return undefined;
    const val = pointer(trace?.personalContext, path),
      parts = path.split("/").slice(1);
    if (
      val == null ||
      typeof val === "object" ||
      !labels[parts[0]] ||
      parts[0] === "question"
    )
      return undefined;
    if (userHistory) {
      const id = `local:${path}`;
      catalog.set(id, {
        id,
        title:
          parts[1] === "question"
            ? "上一轮用户原话"
            : `早期用户原话 · 摘录 ${Number(parts[2]) + 1}`,
        publisher: "本次对话中的用户原话",
        sourceUrl: "",
        sourceTier: "用户声明（未改写档案）",
        notes: "用户声明（未改写档案）。",
        asOfDate: "",
        evidenceType: "personal_snapshot",
        claim: String(val),
      });
      return id;
    }
    const field = parts.at(-1) ?? "";
    if (metaOnly.has(field)) return undefined;
    const label = labels[field] ?? field,
      raw = String(val),
      parent = rec(
        pointer(trace?.personalContext, path.slice(0, path.lastIndexOf("/"))),
      );
    if (parts[0] === "facts" && parts[1] === "holdings" && parts.length >= 4) {
      const hp = `/${parts.slice(0, 3).join("/")}`,
        hRec = rec(pointer(trace?.personalContext, hp));
      const name = str(hRec, "name") || parts[2],
        sym = str(hRec, "symbol");
      record(
        hp,
        sym && !name.includes(sym) && !sym.startsWith("CASH-")
          ? `${name}（${sym}）`
          : name,
        label,
        formatVal(field, raw, parent ?? hRec, baseCur),
      );
    } else if (parts[0] === "facts" && parts[1] === "summary") {
      record(
        "personal:summary",
        "个人财务摘要",
        label,
        formatVal(field, raw, parent, baseCur),
      );
    } else {
      record(
        `personal:${parts[0]}`,
        labels[parts[0]] ?? parts[0],
        label,
        formatVal(field, raw, parent, baseCur),
      );
    }
    return undefined;
  };
  (trace?.structuredReport?.facts ?? []).forEach((claim, i) => {
    const locals =
      claim.basis === "user_data"
        ? (claim.sourceRefs ?? [])
            .map(processLocal)
            .filter((id): id is string => Boolean(id))
        : [];
    if (locals.length) localByFact.set(i, locals);
    for (const id of [...claim.evidenceIds, ...locals]) {
      const src = catalog.get(id);
      if (src) used.set(id, src);
    }
  });
  const personalFacts: PersonalFactSummary[] = [...groups.entries()]
    .map(([id, g]) => ({
      id,
      title: g.title,
      detail: [...g.entries.entries()].map(([k, v]) => `${k} ${v}`).join(" · "),
    }))
    .filter((x) => x.detail.length > 0);
  return { sources: [...used.values()], personalFacts, localByFact };
}
function sourceUrl(value: string) {
  try {
    const u = new URL(value);
    return ["https:", "http:"].includes(u.protocol) &&
      !u.username &&
      !u.password
      ? u.href
      : undefined;
  } catch {
    return undefined;
  }
}
export function SourceDetail({
  source,
  regionId,
  close,
}: {
  source: AiTypes.AnalysisEvidenceReference;
  regionId: string;
  close: () => void;
}) {
  const [error, setError] = useState(""),
    [downloading, setDownloading] = useState(false);
  useEffect(() => setError(""), [source.id]);
  const url = sourceUrl(source.sourceUrl);
  const download = async (id: string) => {
    if (downloading) return;
    setDownloading(true);
    setError("");
    try {
      await saveAttachmentDownload(await getResearchAttachment(source.id, id));
    } catch (e) {
      setError(String(e));
    } finally {
      setDownloading(false);
    }
  };
  return (
    <section
      className="report-source-detail"
      id={regionId}
      role="region"
      aria-label="引用原始信息"
      tabIndex={-1}
      onKeyDown={(e) => {
        if (e.key === "Escape") {
          e.stopPropagation();
          close();
        }
      }}
    >
      <div className="report-source-heading">
        <h3>{source.title || "原始资料"}</h3>
      </div>
      {source.publisher && <p className="muted">{source.publisher}</p>}
      {source.asOfDate && <p className="muted">资料日期：{source.asOfDate}</p>}
      {source.capturedAt && (
        <p className="muted">保存或采集时间：{source.capturedAt}</p>
      )}
      {source.evidenceType === "native_web_excerpt" && (
        <p className="source-qualification">供应商返回的网页原文片段。</p>
      )}
      <div className="report-original-text">
        {source.claim || "未保存原始内容。"}
      </div>
      {source.notes && <p className="source-qualification">{source.notes}</p>}
      {url && (
        <ExternalLink href={url} target="_blank" rel="noreferrer">
          打开来源网页：{source.title || "原始来源"}
        </ExternalLink>
      )}
      {!!source.attachments?.length && (
        <ul aria-label="原始附件">
          {source.attachments.map((f) => (
            <li key={f.id}>
              <Act
                c="text-button"
                d={downloading}
                on={() => void download(f.id)}
              >
                下载 {f.name}
              </Act>
              <p className="source-qualification">{f.extractionNote}</p>
            </li>
          ))}
        </ul>
      )}
      {error && <p role="alert">{error}</p>}
    </section>
  );
}
