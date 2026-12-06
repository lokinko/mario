import { LoaderCircle } from "lucide-react";
import { useCallback, useEffect, useState } from "react";
import { deleteMemory, getMemory, setMemoryStatus } from "../../api/memory";
import { Act, Badge, Callout, DataStamp } from "../../components/ui";
import type { MemoryKind, MemoryNote, MemoryOverview } from "../../types/ai";
const kinds: [MemoryKind, string][] = [
  ["preference", "偏好"],
  ["viewpoint", "观点"],
  ["context", "背景"],
];
const Note = ({
  note,
  busy,
  onToggle,
  onDelete,
  onOpenAnalysis,
}: {
  note: MemoryNote;
  busy: boolean;
  onToggle: () => void;
  onDelete: () => void;
  onOpenAnalysis: (id: string) => void;
}) => (
  <li className={note.active ? "" : "muted"}>
    <p>
      {note.statement}{" "}
      <Badge tone={note.origin === "userStated" ? "info" : "warning"}>
        {note.origin === "userStated" ? "你的原话" : "模型归纳"}
      </Badge>
      {!note.active && <Badge>已归档</Badge>}
    </p>
    <p className="muted">理由：{note.rationale}</p>
    {note.quote && <blockquote>{note.quote}</blockquote>}
    <p className="muted">
      来源：
      {note.sourceAnalysisIds.map((id, i) => (
        <Act key={id} c="text-button" on={() => onOpenAnalysis(id)}>
          对话 {i + 1}
        </Act>
      ))}
      · <DataStamp date={new Date(note.updatedAt).toLocaleString("zh-CN")} />
    </p>
    <div className="form-actions">
      <Act c="text-button" d={busy} on={onToggle}>
        {note.active ? "归档" : "恢复"}
      </Act>
      <Act c="text-button danger-text" d={busy} on={onDelete}>
        删除
      </Act>
    </div>
  </li>
);
export function MemoryPanel({
  dreaming,
  dreamError,
  onDream,
  onOpenAnalysis,
}: {
  dreaming: boolean;
  dreamError: string;
  onDream: () => void;
  onOpenAnalysis: (id: string) => void;
}) {
  const [overview, setOverview] = useState<MemoryOverview>(),
    [busy, setBusy] = useState(""),
    [error, setError] = useState("");
  const load = useCallback(() => {
    setError("");
    return getMemory()
      .then(setOverview)
      .catch((e) => setError(String(e)));
  }, []);
  useEffect(() => {
    if (!dreaming) void load();
  }, [dreaming, load]);
  const change = async (id: string, action: () => Promise<unknown>) => {
    setBusy(id);
    setError("");
    try {
      await action();
      await load();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy("");
    }
  };
  const last = overview?.dream.lastResult;
  return (
    <div className="memory-panel">
      {!overview && !error && <p role="status">正在读取长期记忆…</p>}
      {overview && !overview.enabled && <p>问答预设中已关闭长期记忆。</p>}
      {overview && (
        <div className="form-actions">
          <span className="muted">
            {overview.pendingAnalyses
              ? `${overview.pendingAnalyses} 次对话尚未整理`
              : "所有对话均已整理"}
          </span>
          <Act
            c="secondary"
            d={dreaming || !overview.pendingAnalyses}
            on={onDream}
          >
            {dreaming && <LoaderCircle size={16} className="spin" />}
            {dreaming ? "整理中…" : "立即整理"}
          </Act>
        </div>
      )}
      {dreamError && <Callout tone="danger">{dreamError}</Callout>}
      {last && overview?.dream.lastRunAt && (
        <p className="muted">
          上次整理{" "}
          <DataStamp
            date={new Date(overview.dream.lastRunAt).toLocaleString("zh-CN")}
          />
          ：读取 {last.analyses} 次对话，新增 {last.added}、更新 {last.updated}
          、归档 {last.archived}
          {last.rejected.length > 0 && `，拒绝 ${last.rejected.length} 条`}
        </p>
      )}
      {!!last?.rejected.length && (
        <details>
          <summary>被拒绝的整理建议</summary>
          <ul>
            {last.rejected.map((r, i) => (
              <li key={i}>{r}</li>
            ))}
          </ul>
        </details>
      )}
      {overview?.items.length === 0 && <p className="empty">暂无长期记忆</p>}
      {kinds.map(([kind, label]) => {
        const items = overview?.items.filter((it) => it.kind === kind) ?? [];
        return items.length ? (
          <section key={kind} aria-label={label}>
            <h3>{label}</h3>
            <ul>
              {items.map((note) => (
                <Note
                  key={note.id}
                  note={note}
                  busy={Boolean(busy) || dreaming}
                  onOpenAnalysis={onOpenAnalysis}
                  onToggle={() =>
                    void change(note.id, () =>
                      setMemoryStatus(note.id, !note.active),
                    )
                  }
                  onDelete={() => {
                    if (window.confirm("删除后无法恢复，确定删除这条记忆？"))
                      void change(note.id, () => deleteMemory(note.id));
                  }}
                />
              ))}
            </ul>
          </section>
        ) : null;
      })}
      {error && <Callout tone="danger">{error}</Callout>}
    </div>
  );
}
