import { useState } from "react";
import * as WatchApi from "../../api/watch";
import { Act, Button, Callout, Input, Popover, Sel } from "../../components/ui";
import { bandRuleLabel, percentBps, referenceLabels } from "./presentation";
type Cond = "yield" | "daily" | "weekly";
type BandDraft = Omit<WatchApi.BandRule, "offsetBps"> & { offset: string };
type Draft = { minYield: string; daily: BandDraft; weekly: BandDraft };
const periods = { daily: "日线", weekly: "周线" } as const;
const modes = [
  ["near", "上下偏离以内"],
  ["at_or_below", "不高于"],
  ["at_or_above", "不低于"],
] as const;
const form = (r: WatchApi.WatchRules): Draft => ({
  minYield: String(r.minYieldBps / 100),
  daily: { ...r.daily, offset: String(r.daily.offsetBps / 100) },
  weekly: { ...r.weekly, offset: String(r.weekly.offsetBps / 100) },
});
const band = (d: BandDraft): WatchApi.BandRule | null => {
  const offsetBps = percentBps(d.offset);
  return offsetBps == null
    ? null
    : { reference: d.reference, mode: d.mode, offsetBps };
};
export function WatchRuleStrip({
  rules,
  defaults,
  disabled,
  onEdited,
  onClosed,
  onSaved,
  onReload,
}: {
  rules: WatchApi.WatchRules;
  defaults?: WatchApi.WatchRules;
  disabled: boolean;
  onEdited: () => void;
  onClosed: () => void;
  onSaved: (board: WatchApi.WatchBoard) => void;
  onReload: (board: WatchApi.WatchBoard) => void;
}) {
  const [editing, setEditing] = useState<Cond | null>(null),
    [expected, setExpected] = useState(rules),
    [draft, setDraft] = useState(() => form(rules)),
    [dirty, setDirty] = useState(false),
    [busy, setBusy] = useState(false),
    [error, setError] = useState("");
  const open = (c: Cond) => {
    setEditing(c);
    setExpected(rules);
    setDraft(form(rules));
    setDirty(false);
    setError("");
  };
  const close = () => {
    if (busy || (dirty && !window.confirm("放弃未保存的规则修改？"))) return;
    setEditing(null);
    setDirty(false);
    onClosed();
  };
  const change = (next: Draft) => {
    setDraft(next);
    setDirty(true);
    onEdited();
  };
  const exec = async (fn: () => Promise<void>) => {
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
  const save = () => {
    const minYieldBps = percentBps(draft.minYield),
      daily = band(draft.daily),
      weekly = band(draft.weekly);
    if (minYieldBps == null || !daily || !weekly)
      return setError("请输入百分比，最多两位小数。");
    void exec(async () => {
      const board = await WatchApi.saveWatchRules(
        { minYieldBps, daily, weekly },
        expected,
      );
      setEditing(null);
      setDirty(false);
      onSaved(board);
    });
  };
  const reload = () => {
    if (dirty && !window.confirm("重新读取将放弃当前规则草稿，确认继续？"))
      return;
    void exec(async () => {
      const board = await WatchApi.getWatchBoard();
      setExpected(board.rules);
      setDraft(form(board.rules));
      setDirty(false);
      onReload(board);
    });
  };
  const editor = (c: Cond) => {
    const label = c === "yield" ? "" : periods[c],
      rule = c === "yield" ? null : draft[c];
    const upd = (p: Partial<BandDraft>) =>
      c !== "yield" && change({ ...draft, [c]: { ...draft[c], ...p } });
    return (
      <fieldset className="watch-rule-editor" disabled={busy}>
        {error && (
          <Callout tone="danger">
            <span>{error}</span>
            <Act on={reload}>重新读取规则</Act>
          </Callout>
        )}
        {rule ? (
          <>
            <label>
              参考轨
              <Sel
                label={`${label}参考轨`}
                v={rule.reference}
                on={(v) =>
                  upd({ reference: v as WatchApi.BandRule["reference"] })
                }
                opts={Object.entries(referenceLabels)}
              />
            </label>
            <label>
              比较方式
              <Sel
                label={`${label}比较方式`}
                v={rule.mode}
                on={(v) => upd({ mode: v as WatchApi.BandRule["mode"] })}
                opts={modes}
              />
            </label>
            <label>
              {rule.mode === "near" ? "允许偏离（%）" : "参考轨偏移（%）"}
              <Input
                aria-label={`${label}偏移（%）`}
                type="number"
                step="0.01"
                min={rule.mode === "near" ? "0" : "-99"}
                max={rule.mode === "near" ? "99" : "100"}
                value={rule.offset}
                onChange={(e) => upd({ offset: e.target.value })}
              />
            </label>
          </>
        ) : (
          <label>
            最低税前 TTM 股息率（%）
            <Input
              aria-label="最低税前 TTM 股息率（%）"
              type="number"
              min="0.01"
              max="100"
              step="0.01"
              value={draft.minYield}
              onChange={(e) => change({ ...draft, minYield: e.target.value })}
            />
          </label>
        )}
        <div className="watch-rule-editor-actions">
          {defaults && (
            <Button
              type="text"
              size="small"
              onClick={() => {
                const fb = form(defaults);
                change(
                  c === "yield"
                    ? { ...draft, minYield: fb.minYield }
                    : { ...draft, [c]: fb[c] },
                );
              }}
            >
              恢复默认
            </Button>
          )}
          <Button size="small" onClick={close}>
            取消
          </Button>
          <Button type="primary" size="small" loading={busy} onClick={save}>
            保存规则
          </Button>
        </div>
      </fieldset>
    );
  };
  const chips: [Cond, string, string][] = [
    ["yield", "①", `TTM 税前股息 ≥${rules.minYieldBps / 100}%`],
    ["daily", "②", `日线${bandRuleLabel(rules.daily)}`],
    ["weekly", "③", `周线${bandRuleLabel(rules.weekly)}`],
  ];
  return (
    <div className="watch-rule-strip" role="group" aria-label="观察规则">
      {chips.map(([c, marker, label]) => (
        <Popover
          key={c}
          open={editing === c}
          onOpenChange={(next) => (next ? open(c) : close())}
          title={
            c === "yield"
              ? `${marker} 股息门槛`
              : `${marker} ${periods[c]} BOLL(20,2)`
          }
          content={editor(c)}
        >
          <Act
            c={`rule-${c}`}
            d={disabled || (editing !== null && editing !== c)}
            aria-expanded={editing === c}
            aria-haspopup="dialog"
            title="点击修改"
          >
            {marker} {label}
          </Act>
        </Popover>
      ))}
    </div>
  );
}
