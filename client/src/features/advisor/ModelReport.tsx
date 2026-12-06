import { Check, Copy } from "lucide-react";
import { useEffect, useId, useRef, useState } from "react";
import { Act, Drawer, ExternalLink } from "../../components/ui";
import type { AnalysisWorkflowTrace } from "../../types/ai";
import { reportSources, SourceDetail } from "./ReportSources";
const checkStatus = {
  covered: "已核对",
  not_applicable: "不适用",
  missing_source: "缺资料",
} as const;
function reportCopyText(answer: string, trace?: AnalysisWorkflowTrace): string {
  const r = trace?.structuredReport;
  if (!r) return answer;
  const lines = [r.answer];
  if (r.suggestions.length)
    lines.push(
      r.suggestions
        .map(
          (s, i) =>
            `${i + 1}. ${s.action}\n   ${s.why}${s.unlessWhen ? `（前提：${s.unlessWhen}）` : ""}`,
        )
        .join("\n"),
    );
  const mods = (trace?.modules ?? []).filter((m) => m.analysis);
  if (mods.length)
    lines.push(
      "分模块立场：\n" +
        mods.map((m) => `- ${m.label}：${m.analysis!.stance}`).join("\n"),
    );
  if (r.question) lines.push(`追问：${r.question}`);
  return lines.filter(Boolean).join("\n\n");
}
function CouncilSummary({ trace }: { trace: AnalysisWorkflowTrace }) {
  const modules = trace.modules ?? [],
    leads = trace.webSearch?.leads ?? [],
    brief = trace.research?.brief,
    gaps = [
      ...(brief?.unknowns ?? []),
      ...(brief?.checks ?? [])
        .filter((c) => c.status === "missing_source")
        .map((c) => c.note),
    ],
    hasResearch = Boolean(
      trace.research?.failure ||
      gaps.length ||
      brief?.checks.length ||
      leads.length,
    );
  if (!modules.length && !hasResearch) return null;
  const used =
      trace.synthesis?.modulesUsed ?? modules.filter((m) => m.analysis).length,
    total = trace.synthesis?.modulesTotal ?? modules.length,
    degraded =
      modules.length > 0 &&
      (trace.synthesis?.status === "degraded" || used < total);
  return (
    <div className="workflow-breakdown">
      {modules.length > 0 && (
        <section className="module-breakdown" aria-label="分模块讨论">
          <div className="module-breakdown-head">
            <h2>分模块讨论</h2>
            <span className="muted">
              {used}/{total} 个专业模块{degraded ? " · 部分降级" : ""}
            </span>
          </div>
          <div className="module-list">
            {modules.map((item) => (
              <article key={item.id} className="module-card">
                <div className="module-card-summary">
                  <span className="module-badge">{item.label}</span>
                  <p className="module-stance">
                    {item.analysis
                      ? item.analysis.stance
                      : `未完成（${item.failure ?? "未通过结构化校验"}）`}
                  </p>
                </div>
                {item.analysis && (
                  <details className="module-detail">
                    <summary>展开拆解</summary>
                    <p>{item.analysis.summary}</p>
                    {item.analysis.keyPoints.length > 0 && (
                      <ul>
                        {item.analysis.keyPoints.map((p, i) => (
                          <li key={i}>{p}</li>
                        ))}
                      </ul>
                    )}
                    {item.analysis.triggers.length > 0 && (
                      <p className="muted">
                        <strong>触发 / 证伪：</strong>
                        {item.analysis.triggers.join("；")}
                      </p>
                    )}
                    {!!item.analysis.dataGaps?.length && (
                      <p className="muted">
                        <strong>待补缺口：</strong>
                        {item.analysis.dataGaps.join("；")}
                      </p>
                    )}
                  </details>
                )}
              </article>
            ))}
          </div>
        </section>
      )}
      {hasResearch && (
        <details className="council-process" aria-label="研究核查与网页线索">
          <summary>
            研究核查与网页线索
            {leads.length > 0 ? `（${leads.length} 条线索）` : ""}
          </summary>
          {trace.research?.failure && (
            <p>研究简报未通过校验，各专业模块直接依据冻结资料作答。</p>
          )}
          {gaps.length > 0 && (
            <div className="council-subblock">
              <h3>研究缺口</h3>
              <ul>
                {gaps.map((g, i) => (
                  <li key={i}>{g}</li>
                ))}
              </ul>
            </div>
          )}
          {!!brief?.checks.length && (
            <div className="council-subblock">
              <h3>核查项状态</h3>
              <ul>
                {brief.checks.map((c) => (
                  <li key={c.index}>
                    第 {c.index + 1} 项 · {checkStatus[c.status]}：{c.note}
                  </li>
                ))}
              </ul>
            </div>
          )}
          {leads.length > 0 && (
            <div className="council-subblock">
              <h3>网页检索参考线索</h3>
              <p className="source-qualification">
                以下为公开网页检索线索，已供正文与模块分析参考（待公告复核），不计入一手原文引用
                ID。
              </p>
              <ul>
                {leads.map((l, i) => (
                  <li key={l.url || `${l.title}-${i}`}>
                    {l.url ? (
                      <ExternalLink href={l.url}>
                        {l.title || l.url}
                      </ExternalLink>
                    ) : (
                      <strong>{l.title || "网页检索摘要"}</strong>
                    )}
                    ：{l.summary}
                  </li>
                ))}
              </ul>
            </div>
          )}
        </details>
      )}
    </div>
  );
}
export function ModelReport({
  answer,
  trace,
}: {
  answer: string;
  trace?: AnalysisWorkflowTrace;
}) {
  const [selectedId, setSelectedId] = useState<string | null>(null),
    [copied, setCopied] = useState(false),
    copyTimer = useRef<ReturnType<typeof window.setTimeout> | undefined>(
      undefined,
    ),
    regionId = useId(),
    lastTrigger = useRef<HTMLButtonElement | null>(null);
  useEffect(() => () => window.clearTimeout(copyTimer.current), []);
  const report = trace?.structuredReport;
  const copyReport = async () => {
    const text = reportCopyText(answer, trace);
    if (!text) return;
    try {
      await navigator.clipboard?.writeText(text);
      setCopied(true);
      window.clearTimeout(copyTimer.current);
      copyTimer.current = window.setTimeout(() => setCopied(false), 2000);
    } catch {}
  };
  if (!report) return <div className="answer model-report">{answer}</div>;
  const { sources, personalFacts, localByFact } = reportSources(trace),
    sourceById = new Map(
      sources.map((source, i) => [source.id, { source, number: i + 1 }]),
    ),
    selected = selectedId ? sourceById.get(selectedId)?.source : undefined,
    closeDrawer = () => {
      setSelectedId(null);
      lastTrigger.current?.focus();
    },
    citation = (id: string) => {
      const item = sourceById.get(id);
      return item ? (
        <Act
          c="report-source"
          key={id}
          title={`${item.source.title || "原始资料"}${item.source.asOfDate ? ` · ${item.source.asOfDate}` : ""}`}
          label={`查看引用 ${item.number}：${item.source.title || "原始资料"}`}
          aria-expanded={selectedId === id}
          aria-controls={regionId}
          on={(e) => {
            lastTrigger.current = e.currentTarget;
            setSelectedId(id);
          }}
        >
          [{item.number}]
        </Act>
      ) : null;
    },
    route = trace?.route;
  return (
    <div className="model-report" aria-label="模型分析报告">
      {route && (
        <div className="report-meta" aria-label="分析场景与模式">
          <span className="report-meta-tag">{route.domainLabel}</span>
          <span className="report-meta-mode">
            {route.executionMode === "fast" ? "精简直答" : "分模块策略汇总"}
          </span>
          {!!route.companies?.length && (
            <span className="report-meta-companies">
              {route.companies.join(" · ")}
            </span>
          )}
        </div>
      )}
      <p className="report-answer">{report.answer}</p>
      {report.suggestions.length > 0 && (
        <ol className="report-suggestions" aria-label="建议">
          {report.suggestions.map((s, i) => (
            <li key={i}>
              <p className="suggestion-action">{s.action}</p>
              <p className="muted">
                {s.why}
                {[
                  ...new Set(
                    s.factIndices.flatMap((fi) => [
                      ...(report.facts[fi]?.evidenceIds ?? []),
                      ...(localByFact.get(fi) ?? []),
                    ]),
                  ),
                ].map(citation)}
              </p>
              {s.unlessWhen && <p className="muted">前提：{s.unlessWhen}</p>}
            </li>
          ))}
        </ol>
      )}
      {trace && <CouncilSummary trace={trace} />}
      {report.question && (
        <p className="report-followup">追问：{report.question}</p>
      )}
      <div className="report-footer">
        <details className="report-citations" aria-label="本次回答引用">
          <summary>依据与局限</summary>
          {trace?.webSearch?.warnings.map((w, i) => (
            <p key={i}>{w}</p>
          ))}
          <ul>
            {report.facts.map((c, i) => (
              <li key={i}>
                {c.statement}
                {[
                  ...new Set([...c.evidenceIds, ...(localByFact.get(i) ?? [])]),
                ].map(citation)}
              </li>
            ))}
          </ul>
          {personalFacts.length > 0 && (
            <ul>
              {personalFacts.map((it) => (
                <li key={it.id}>
                  <strong>{it.title}</strong>：{it.detail}
                </li>
              ))}
            </ul>
          )}
          {sources.length > 0 && (
            <ul>
              {sources.map((s) => (
                <li key={s.id}>
                  {citation(s.id)} {s.title || "原始资料"}
                </li>
              ))}
            </ul>
          )}
          {!sources.length && !personalFacts.length && (
            <p>本次回答未提供可核对的引用来源。</p>
          )}
        </details>
        <Act c="text-button report-copy-button" on={() => void copyReport()}>
          {copied ? <Check size={14} /> : <Copy size={14} />}
          {copied ? "已复制" : "复制回答"}
        </Act>
      </div>
      {selected && (
        <Drawer title="引用原始信息" onClose={closeDrawer}>
          <SourceDetail
            key={selected.id}
            source={selected}
            regionId={regionId}
            close={closeDrawer}
          />
        </Drawer>
      )}
    </div>
  );
}
