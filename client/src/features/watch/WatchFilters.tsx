import { Search, SlidersHorizontal } from "lucide-react";
import type { WatchIndustry } from "../../api/watch";
import { Act, Input, Sel } from "../../components/ui";
import * as Pres from "./presentation";

type Props = {
  criteria: Pres.WatchCriteria;
  onChange: (value: Pres.WatchCriteria) => void;
  group: string;
  industries: WatchIndustry[];
  setGroup: (s: string) => void;
  sort: Pres.WatchSort;
  setSort: (s: Pres.WatchSort) => void;
  reset: () => void;
  missing: number;
  visible: number;
  total: number;
};

export function WatchFilters(p: Props) {
  const { query, ownership, met, fundamentals } = p.criteria;
  const change = (patch: Partial<Pres.WatchCriteria>) =>
    p.onChange({ ...p.criteria, ...patch });
  const own = p.group === "favorites";
  const filtered =
    query ||
    ownership !== "all" ||
    met !== "all" ||
    fundamentals.length > 0 ||
    (!own && p.group !== "all");
  return (
    <div className="watch-toolbar" data-presentation>
      <div className="watch-search">
        <Input
          prefix={<Search size={16} />}
          aria-label="搜索观察公司"
          placeholder={own ? "搜索名称、代码或关注理由" : "搜索名称或代码"}
          value={query}
          onChange={(e) => change({ query: e.target.value })}
        />
      </div>
      {!own && (
        <Sel
          c="watch-group"
          label="行业筛选"
          v={p.group}
          on={p.setGroup}
          opts={[
            ["all", "全部行业"],
            ...p.industries.map(
              (i) => [i.id, `${i.name} · ${i.companies.length}`] as const,
            ),
          ]}
        />
      )}
      <label className="watch-select">
        <SlidersHorizontal size={15} />
        <Sel
          label="持仓筛选"
          v={ownership}
          on={(ownership) => change({ ownership })}
          opts={[
            ["all", "全部持仓状态"],
            ["held", "已持有"],
            ["unheld", "未持有"],
          ]}
        />
      </label>
      <Sel
        label="达标项数"
        v={met}
        on={(met) => change({ met })}
        opts={Pres.metOptions}
      />
      <label className="watch-sort">
        排序
        <Sel
          label="观察排序"
          v={p.sort}
          on={(v) => p.setSort(v as Pres.WatchSort)}
          opts={Object.entries(Pres.sortOptions).map(
            ([key, label]) =>
              [
                key,
                key === "default" && !own ? "达标项数优先" : label,
              ] as const,
          )}
        />
      </label>
      <div className="watch-filters" role="group" aria-label="基本面筛选">
        {Pres.fundamentalKeys.map((key) => (
          <label key={key}>
            <input
              type="checkbox"
              checked={fundamentals.includes(key)}
              onChange={(e) =>
                change({
                  fundamentals: e.target.checked
                    ? [...fundamentals, key]
                    : fundamentals.filter((k) => k !== key),
                })
              }
            />
            {Pres.fundamentalOptions[key]}
          </label>
        ))}
        <span className="watch-filter-count" aria-live="polite">
          {own ? "自选" : "目录"} {p.visible} / {p.total} 家
          {p.missing > 0 && ` · 基本面数据不足，已略过 ${p.missing} 家`}
        </span>
        {filtered && (
          <Act c="text-button watch-clear-filter" on={p.reset}>
            清除筛选
          </Act>
        )}
      </div>
    </div>
  );
}
