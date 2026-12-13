import { useState } from "react";
import * as WatchApi from "../../api/watch";
import { Button, Callout, Drawer, Input, Sel } from "../../components/ui";
export function WatchCatalogEditor({
  board,
  initialIndustry,
  onClose,
  onEdited,
  onSaved,
}: {
  board: WatchApi.CatalogBoard;
  initialIndustry: string;
  onClose: () => void;
  onEdited: () => void;
  onSaved: (board: WatchApi.CatalogBoard) => void;
}) {
  const [draft, setDraft] = useState(() => structuredClone(board.catalog)),
    [revision, setRevision] = useState(board.revision),
    [industryId, setIndustryId] = useState(initialIndustry),
    [selected, setSelected] = useState(""),
    [query, setQuery] = useState(""),
    [dirty, setDirty] = useState(false),
    [busy, setBusy] = useState(false),
    [error, setError] = useState(""),
    [formDirty, setFormDirty] = useState(false);
  const industry = draft.industries.find((item) => item.id === industryId)!;
  const edited = () => {
    setDirty(true);
    onEdited();
  };
  const reset = () => {
    setSelected("");
    setQuery("");
    setFormDirty(false);
  };
  const discardForm = () =>
    !formDirty || window.confirm("当前公司尚未应用修改，确认放弃？");
  const withBusy = async (fn: () => Promise<void>) => {
    setBusy(true);
    setError("");
    try {
      await fn();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };
  const replace = (rm: string, add?: WatchApi.CatalogCompany) =>
    setDraft({
      ...draft,
      industries: draft.industries.map((i) => ({
        ...i,
        companies: [
          ...i.companies.filter((c) => c.symbol !== rm),
          ...(add && i.id === industryId ? [add] : []),
        ],
      })),
    });
  const apply = () =>
    withBusy(async () => {
      const company = await WatchApi.resolveCatalogCompany(query.trim());
      if (
        draft.industries.some((i) =>
          i.companies.some(
            (c) => c.symbol === company.symbol && c.symbol !== selected,
          ),
        )
      )
        return setError("该公司已在公共目录中，请编辑原有记录");
      replace(selected, company);
      edited();
      reset();
    });
  const reload = () => {
    if (
      (dirty || formDirty) &&
      !window.confirm("重新读取将放弃当前目录草稿，确认继续？")
    )
      return;
    void withBusy(async () => {
      const latest = await WatchApi.getWatchCatalog();
      setDraft(structuredClone(latest.catalog));
      setRevision(latest.revision);
      reset();
      setDirty(false);
    });
  };
  return (
    <Drawer
      title="维护公共公司目录"
      subtitle="超级账户 · 保存后对所有账号生效"
      size="wide"
      busy={busy}
      resetKey={revision}
      dirty={dirty || formDirty}
      onClose={onClose}
    >
      <div className="watch-catalog-editor">
        {error && (
          <Callout tone="danger">
            {error}
            <Button disabled={busy} onClick={reload}>
              重新读取目录
            </Button>
          </Callout>
        )}
        <label>
          领域
          <Sel
            v={industryId}
            d={busy}
            on={(v) => {
              if (discardForm()) {
                setIndustryId(v);
                reset();
              }
            }}
            opts={draft.industries.map((i) => [i.id, i.name] as const)}
          />
        </label>
        <ul className="watch-catalog-companies">
          {industry.companies.map((c) => (
            <li key={c.symbol}>
              <span>
                {c.name} · {c.symbol}
              </span>
              <Button
                disabled={busy}
                onClick={() => {
                  if (!discardForm()) return;
                  setSelected(c.symbol);
                  setQuery(c.symbol);
                  setFormDirty(false);
                  setError("");
                }}
              >
                编辑 {c.name}
              </Button>
              <Button
                danger
                disabled={busy}
                onClick={() => {
                  if (
                    !window.confirm(
                      `从全站公共目录移除${c.name}？已加入的个人自选会保留。`,
                    )
                  )
                    return;
                  replace(c.symbol);
                  if (selected === c.symbol) reset();
                  edited();
                }}
              >
                移除 {c.name}
              </Button>
            </li>
          ))}
        </ul>
        {!industry.companies.length && <p>此领域暂无公司</p>}
        <form
          onSubmit={(e) => {
            e.preventDefault();
            void apply();
          }}
          onChange={() => {
            setFormDirty(true);
            onEdited();
          }}
        >
          <h3>{selected ? "修改公司" : "添加公司"}</h3>
          <label>
            公司名称或证券代码
            <Input
              value={query}
              disabled={busy}
              required
              placeholder="例如 国电电力 或 600795"
              onChange={(e) => setQuery(e.target.value)}
            />
          </label>
          <div className="watch-actions">
            <Button htmlType="submit" loading={busy} disabled={busy}>
              应用公司修改
            </Button>
            {selected && (
              <Button
                disabled={busy}
                onClick={() => {
                  if (discardForm()) reset();
                }}
              >
                改为添加公司
              </Button>
            )}
          </div>
        </form>
        {formDirty && <p>请先应用当前公司的修改，再保存公共目录。</p>}
        <div className="watch-actions">
          <Button
            type="primary"
            loading={busy}
            disabled={!dirty || formDirty || busy}
            onClick={() =>
              void withBusy(async () =>
                onSaved(await WatchApi.saveWatchCatalog(draft, revision)),
              )
            }
          >
            保存公共目录
          </Button>
        </div>
      </div>
    </Drawer>
  );
}
