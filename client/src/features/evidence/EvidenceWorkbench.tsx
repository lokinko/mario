import { useDeferredValue, useEffect, useMemo, useRef, useState } from "react";
import { FileText, Paperclip, Save, Search, Sparkles, X } from "lucide-react";
import * as EvidenceApi from "../../api/evidence";
import { getWatchBoard } from "../../api/watch";
import {
  Act,
  Badge,
  Callout,
  Drawer,
  Input,
  LoadState,
  PageHeader,
  Sel,
} from "../../components/ui";
import { localDateValue } from "../../lib/dates";
import { saveAttachmentDownload } from "../../lib/download";
import {
  encodeResearchFiles,
  formatFileSize,
  validateResearchFiles,
} from "../../lib/researchFiles";
import { useRequestGuard } from "../../lib/useRequestGuard";
import type * as UserTypes from "../../types/user";
export interface EvidenceStock {
  name: string;
  symbol: string;
}
const NO_TAGS: UserTypes.ResearchEvidenceTags = { assetName: "", category: "" };
const stockTag = (s: EvidenceStock) => `${s.name} ${s.symbol}`;
export function evidenceText(item: UserTypes.ResearchEvidence): string {
  if (item.evidenceType === "user_source_text") return item.claim;
  return [
    item.assetName && `主题：${item.assetName}`,
    item.title,
    item.publisher && `来源：${item.publisher}`,
    item.sourceUrl,
    item.asOfDate && `资料日期：${item.asOfDate}`,
    item.sourceTier && `来源层级：${item.sourceTier}`,
    item.evidenceType && `资料类型：${item.evidenceType}`,
    item.stance && `与原假设的关系：${item.stance}`,
    item.claim,
    item.notes && `限制与待核实项：${item.notes}`,
  ]
    .filter(Boolean)
    .join("\n\n");
}
const evidenceName = (item: UserTypes.ResearchEvidence) =>
  item.title ||
  item.claim
    ?.split("\n")
    .find((l) => l.trim())
    ?.trim()
    .slice(0, 72) ||
  item.attachments?.[0]?.name ||
  "参考资料";
function TagFields({
  value,
  stocks,
  disabled,
  onChange,
}: {
  value: UserTypes.ResearchEvidenceTags;
  stocks: EvidenceStock[];
  disabled: boolean;
  onChange: (value: UserTypes.ResearchEvidenceTags) => void;
}) {
  const known = stocks.some((s) => stockTag(s) === value.assetName);
  return (
    <div className="evidence-tag-fields">
      <label>
        <span>关联股票</span>
        <Sel
          v={value.assetName}
          d={disabled}
          on={(v) => onChange({ ...value, assetName: v })}
        >
          <option value="">不关联</option>
          {!known && value.assetName && (
            <option value={value.assetName}>{value.assetName}</option>
          )}
          {stocks.map((s) => (
            <option key={s.symbol} value={stockTag(s)}>
              {s.name}（{s.symbol}）
            </option>
          ))}
        </Sel>
      </label>
      <label>
        <span>信息类型</span>
        <input
          list="evidence-categories"
          value={value.category}
          maxLength={20}
          disabled={disabled}
          placeholder="如 公告、研报、新闻"
          onChange={(e) => onChange({ ...value, category: e.target.value })}
        />
      </label>
    </div>
  );
}
export function EvidenceWorkbench({
  snapshot,
  stocks: explicitStocks,
  onAsk,
  flash,
}: {
  snapshot?: UserTypes.Snapshot;
  stocks?: EvidenceStock[];
  onAsk: (question: string) => void;
  flash: (s: string) => void;
}) {
  const [watchStocks, setWatchStocks] = useState<EvidenceStock[]>([]),
    [creating, setCreating] = useState(false),
    [selectedId, setSelectedId] = useState<string | null>(null),
    [newTags, setNewTags] = useState(NO_TAGS),
    [tagDraft, setTagDraft] = useState(NO_TAGS),
    [content, setContent] = useState(""),
    [files, setFiles] = useState<File[]>([]),
    fileInput = useRef<HTMLInputElement>(null),
    [downloading, setDownloading] = useState<string | null>(null),
    [fileError, setFileError] = useState(""),
    [items, setItems] = useState<UserTypes.ResearchEvidence[]>([]),
    [search, setSearch] = useState(""),
    [stockFilter, setStockFilter] = useState(""),
    [categoryFilter, setCategoryFilter] = useState(""),
    [statusFilter, setStatusFilter] = useState<"all" | "active" | "archived">(
      "all",
    ),
    [saving, setSaving] = useState(false),
    [error, setError] = useState(""),
    [loading, setLoading] = useState(true),
    loadRequest = useRequestGuard();
  useEffect(() => {
    if (explicitStocks) return;
    let cancelled = false;
    void getWatchBoard()
      .then(
        (b) =>
          !cancelled &&
          setWatchStocks(
            b.rows.map((r) => ({ name: r.entry.name, symbol: r.entry.symbol })),
          ),
      )
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [explicitStocks]);
  const stocks = useMemo(() => {
    if (explicitStocks) return explicitStocks;
    const seen = new Map<string, EvidenceStock>();
    for (const s of [
      ...(snapshot?.holdings ?? [])
        .filter((h) => h.symbol)
        .map((h) => ({ name: h.name, symbol: h.symbol })),
      ...watchStocks,
    ]) {
      const k = s.symbol.trim().toUpperCase();
      if (!seen.has(k)) seen.set(k, s);
    }
    return Array.from(seen.values());
  }, [explicitStocks, snapshot?.holdings, watchStocks]);
  const refresh = async () => {
    const ok = loadRequest.begin();
    setLoading(true);
    try {
      const next = await EvidenceApi.getResearchEvidence();
      if (!ok()) return;
      setItems(next);
      setError("");
    } catch (e) {
      if (ok()) setError(String(e));
    } finally {
      if (ok()) setLoading(false);
    }
  };
  useEffect(() => {
    void refresh();
  }, []);
  const deferredSearch = useDeferredValue(search);
  const sorted = useMemo(
    () => [...items].sort((a, b) => b.capturedAt.localeCompare(a.capturedAt)),
    [items],
  );
  const selected = items.find((i) => i.id === selectedId);
  const categories = useMemo(
    () => [...new Set(items.map((i) => i.category ?? "").filter(Boolean))],
    [items],
  );
  const taggedStocks = useMemo(
    () => [...new Set(items.map((i) => i.assetName).filter(Boolean))],
    [items],
  );
  const stockName = (assetName: string) =>
    stocks.find((s) => stockTag(s) === assetName)?.name ?? assetName;
  const keyword = deferredSearch.trim().toLocaleLowerCase();
  const filtered = useMemo(
    () =>
      sorted.filter((item) => {
        if (
          (statusFilter === "active" && !item.active) ||
          (statusFilter === "archived" && item.active)
        )
          return false;
        if (
          (stockFilter && item.assetName !== stockFilter) ||
          (categoryFilter && (item.category ?? "") !== categoryFilter)
        )
          return false;
        if (!keyword) return true;
        return [
          evidenceName(item),
          evidenceText(item),
          item.assetName,
          item.category ?? "",
          ...(item.attachments?.map((f) => f.name) ?? []),
        ]
          .join(" ")
          .toLocaleLowerCase()
          .includes(keyword);
      }),
    [sorted, statusFilter, stockFilter, categoryFilter, keyword],
  );
  const hasFilters = Boolean(
    search.trim() || stockFilter || categoryFilter || statusFilter !== "all",
  );
  const resetFilters = () => (
    setSearch(""),
    setStockFilter(""),
    setCategoryFilter(""),
    setStatusFilter("all")
  );
  const tagsChanged =
    !!selected &&
    (tagDraft.assetName !== selected.assetName ||
      tagDraft.category.trim() !== (selected.category ?? ""));
  const runSave = async (fn: () => Promise<void>) => {
    if (saving) return;
    setSaving(true);
    setError("");
    try {
      await fn();
    } catch (e) {
      setError(String(e));
    } finally {
      setSaving(false);
    }
  };
  const closeCreate = () => (
    setCreating(false),
    setNewTags(NO_TAGS),
    setContent(""),
    setFiles([]),
    setFileError(""),
    setError("")
  );
  return (
    <div className="page narrow">
      <PageHeader
        title="研究资料"
        action={
          <Act c="primary" on={() => setCreating(true)}>
            新增资料
          </Act>
        }
      />
      <datalist id="evidence-categories">
        {categories.map((c) => (
          <option key={c} value={c} />
        ))}
      </datalist>
      {creating && (
        <Drawer
          title="新增资料"
          busy={saving}
          dirty={files.length > 0}
          onClose={closeCreate}
        >
          {error && <Callout tone="danger">{error}</Callout>}
          <section className="evidence-form">
            <form
              onSubmit={(e) => {
                e.preventDefault();
                if (!content.trim() && !files.length) return;
                void runSave(async () => {
                  const attachments = await encodeResearchFiles(files);
                  await EvidenceApi.saveResearchEvidence({
                    content,
                    ...newTags,
                    ...(attachments.length ? { attachments } : {}),
                  });
                  closeCreate();
                  flash("参考资料已保存");
                  await refresh();
                });
              }}
            >
              <label className="evidence-content-field">
                <span>原始资料与资讯</span>
                <textarea
                  rows={12}
                  required={!files.length}
                  disabled={saving}
                  maxLength={20000}
                  value={content}
                  onChange={(e) => setContent(e.target.value)}
                  placeholder="粘贴或输入资料内容"
                />
              </label>
              <TagFields
                value={newTags}
                stocks={stocks}
                disabled={saving}
                onChange={setNewTags}
              />
              <input
                ref={fileInput}
                type="file"
                multiple
                hidden
                aria-label="选择附件"
                disabled={saving}
                onChange={(e) => {
                  const next = [...files, ...Array.from(e.target.files ?? [])],
                    msg = validateResearchFiles(next);
                  setFileError(msg);
                  if (!msg) setFiles(next);
                  e.target.value = "";
                }}
              />
              {files.length > 0 && (
                <ul className="research-attachments" aria-label="待保存的附件">
                  {files.map((f, i) => (
                    <li key={`${f.name}-${i}`}>
                      <span>
                        {f.name} <small>{formatFileSize(f.size)}</small>
                      </span>
                      <Act
                        c="text-button"
                        d={saving}
                        label={`移除附件 ${f.name}`}
                        on={() => (
                          setFiles(files.filter((_, j) => j !== i)),
                          setFileError("")
                        )}
                      >
                        <X size={16} />
                      </Act>
                    </li>
                  ))}
                </ul>
              )}
              {fileError && <Callout tone="danger">{fileError}</Callout>}
              <div className="form-actions">
                <Act
                  c="secondary"
                  d={saving}
                  on={() => fileInput.current?.click()}
                >
                  <Paperclip size={16} />
                  添加文件
                </Act>
                <small>最多 5 个文件，总计 5 MB</small>
                <Act
                  c="primary"
                  submit
                  d={saving || (!content.trim() && !files.length)}
                >
                  <Save size={16} />
                  {saving ? "保存中…" : "保存资料"}
                </Act>
              </div>
            </form>
          </section>
        </Drawer>
      )}
      {items.length > 0 && (
        <div
          className="evidence-toolbar"
          role="group"
          aria-label="筛选资料"
          data-presentation="true"
        >
          <div className="evidence-search">
            <Input
              type="search"
              prefix={<Search size={15} aria-hidden="true" />}
              aria-label="搜索参考资料"
              placeholder="搜索标题、正文、标的或附件"
              value={search}
              onChange={(e) => setSearch(e.target.value)}
            />
          </div>
          {taggedStocks.length > 0 && (
            <Sel
              label="按关联股票筛选"
              v={stockFilter}
              on={setStockFilter}
              opts={[
                ["", "全部关联股票"],
                ...taggedStocks.map((a) => [a, stockName(a)] as const),
              ]}
            />
          )}
          {categories.length > 0 && (
            <Sel
              label="按信息类型筛选"
              v={categoryFilter}
              on={setCategoryFilter}
              opts={[
                ["", "全部信息类型"],
                ...categories.map((c) => [c, c] as const),
              ]}
            />
          )}
          <Sel
            label="按归档状态筛选"
            v={statusFilter}
            on={(v) => setStatusFilter(v as "all" | "active" | "archived")}
            opts={[
              ["all", "全部状态"],
              ["active", "仅有效资料"],
              ["archived", "仅已归档"],
            ]}
          />
          {hasFilters && (
            <Act c="text-button" on={resetFilters}>
              清除筛选
            </Act>
          )}
        </div>
      )}
      <section className="panel evidence-library" aria-label="资料档案">
        <LoadState
          loading={loading}
          error={creating || selectedId ? "" : error}
          onRetry={() => void refresh()}
        />
        {!loading && !error && items.length === 0 && (
          <p className="empty">还没有资料</p>
        )}
        {!loading && !error && items.length > 0 && filtered.length === 0 && (
          <div className="empty">
            <p>没有符合当前筛选条件的资料。</p>
            <Act c="text-button" on={resetFilters}>
              清除筛选
            </Act>
          </div>
        )}
        <ul className="evidence-files">
          {filtered.map((item) => {
            const name = evidenceName(item);
            return (
              <li key={item.id} className={item.active ? "" : "inactive"}>
                <Act
                  label={name}
                  on={() => (
                    setSelectedId(item.id),
                    setTagDraft({
                      assetName: item.assetName,
                      category: item.category ?? "",
                    })
                  )}
                >
                  <FileText size={16} aria-hidden />
                  <span className="evidence-file-name">{name}</span>
                  <span className="evidence-file-tags">
                    {item.assetName && (
                      <Badge tone="info">{stockName(item.assetName)}</Badge>
                    )}
                    {item.category && <Badge>{item.category}</Badge>}
                    {!item.active && <Badge>已归档</Badge>}
                  </span>
                  <small>
                    {item.attachments?.length
                      ? `${item.attachments.length} 个附件`
                      : ""}
                  </small>
                  <time dateTime={item.capturedAt}>
                    {localDateValue(new Date(item.capturedAt))}
                  </time>
                </Act>
              </li>
            );
          })}
        </ul>
        {selected && (
          <Drawer
            title={evidenceName(selected)}
            busy={saving || !!downloading}
            onClose={() => setSelectedId(null)}
          >
            {error && <Callout tone="danger">{error}</Callout>}
            <small className="evidence-saved-on">
              保存于 {localDateValue(new Date(selected.capturedAt))}
              {!selected.active && " · 已归档"}
            </small>
            {selected.evidenceType === "user_source_text" && (
              <div className="evidence-tag-editor">
                <TagFields
                  value={tagDraft}
                  stocks={stocks}
                  disabled={saving}
                  onChange={setTagDraft}
                />
                <Act
                  c="secondary"
                  d={saving || !tagsChanged}
                  on={() =>
                    void runSave(async () => {
                      const updated = await EvidenceApi.setResearchEvidenceTags(
                        selected.id,
                        tagDraft,
                      );
                      setItems((cur) =>
                        cur.map((e) => (e.id === updated.id ? updated : e)),
                      );
                      setTagDraft({
                        assetName: updated.assetName,
                        category: updated.category ?? "",
                      });
                      flash("标签已更新");
                    })
                  }
                >
                  保存标签
                </Act>
              </div>
            )}
            {evidenceText(selected) && (
              <p className="evidence-content">{evidenceText(selected)}</p>
            )}
            {!!selected.attachments?.length && (
              <ul className="research-attachments" aria-label="已保存的附件">
                {selected.attachments.map((f) => (
                  <li key={f.id}>
                    <div>
                      <Act
                        c="text-button"
                        d={!!downloading}
                        on={async () => {
                          if (downloading) return;
                          setDownloading(f.id);
                          setError("");
                          try {
                            await saveAttachmentDownload(
                              await EvidenceApi.getResearchAttachment(
                                selected.id,
                                f.id,
                              ),
                            );
                          } catch (e) {
                            setError(String(e));
                          } finally {
                            setDownloading(null);
                          }
                        }}
                      >
                        <Paperclip size={14} />
                        {downloading === f.id ? "下载中…" : f.name}
                      </Act>
                      <small>
                        {formatFileSize(f.byteSize)} · {f.extractionNote}
                      </small>
                    </div>
                  </li>
                ))}
              </ul>
            )}
            <div className="form-actions">
              <Act
                c="primary"
                d={saving}
                on={() => {
                  const subject = selected.assetName
                    ? `（关联标的：${selected.assetName}）`
                    : "";
                  setSelectedId(null);
                  onAsk(
                    `请围绕我保存的研究资料「${evidenceName(selected)}」${subject}展开分析：梳理其中的关键事实、局限和待核实事项，并评估它对当前持仓或观察判断的影响。请直接引用实际提供的资料内容，不要补造来源信息。`,
                  );
                }}
              >
                <Sparkles size={15} />
                基于此资料提问
              </Act>
              <Act
                c="secondary"
                d={saving}
                on={() =>
                  void runSave(async () => {
                    await EvidenceApi.setResearchEvidenceStatus(
                      selected.id,
                      !selected.active,
                    );
                    await refresh();
                    setSelectedId(null);
                    flash(selected.active ? "资料已归档" : "资料已恢复");
                  })
                }
              >
                {selected.active ? "归档" : "恢复"}
              </Act>
            </div>
          </Drawer>
        )}
      </section>
    </div>
  );
}
