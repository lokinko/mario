import {
  useEffect,
  useId,
  useRef,
  useState,
  type CSSProperties,
  type PointerEvent,
} from "react";
import type { Observation, WatchTrendPoint } from "../../api/watch";
import { Sel } from "../../components/ui";
import { number } from "./presentation";
import "./watch.css";
type ValueKey =
  | "weeklyLower"
  | "weeklyMiddle"
  | "weeklyUpper"
  | "monthlyMiddle"
  | "ma20"
  | "ma60";
interface Series {
  key: ValueKey;
  label: string;
  color: string;
  dash?: string;
  shade?: "upper" | "lower";
}
const bands: Series[] = [
  {
    key: "weeklyUpper",
    label: "周线上轨",
    color: "var(--info)",
    shade: "upper",
  },
  {
    key: "weeklyLower",
    label: "周线下轨",
    color: "var(--info)",
    shade: "lower",
  },
  { key: "weeklyMiddle", label: "周线中轨", color: "var(--info)" },
  { key: "monthlyMiddle", label: "月线中轨", color: "var(--brand)" },
];
const averages: Series[] = [
  { key: "ma20", label: "20 周均线", color: "var(--brand)" },
  { key: "ma60", label: "60 周均线", color: "var(--info)", dash: "7 4" },
];
const RANGES = [
  ["26", "近半年"],
  ["52", "近一年"],
  ["104", "近两年"],
  ["156", "近三年"],
  ["0", "近五年"],
] as const;
const finite = (v: number | null): v is number =>
  v != null && Number.isFinite(v);
const H = 260,
  L = 58,
  T = 20,
  B = H - 34,
  ts = (d: string) => Date.parse(`${d}T00:00:00Z`);
type Point = [number, number];
const coord = ([px, py]: Point) => `${px.toFixed(2)},${py.toFixed(2)}`;
const curve = (pts: Point[]) =>
  pts
    .map((p, i) => {
      if (!i) return coord(p);
      const prev = pts[Math.max(i - 2, 0)],
        from = pts[i - 1],
        next = pts[Math.min(i + 1, pts.length - 1)],
        t = 0.5 / 6;
      return `C${coord([from[0] + (p[0] - prev[0]) * t, from[1] + (p[1] - prev[1]) * t])} ${coord([p[0] - (next[0] - from[0]) * t, p[1] - (next[1] - from[1]) * t])} ${coord(p)}`;
    })
    .join(" ");
const splitSegs = <T,>(items: T[], ok: (item: T) => boolean) => {
  const segs: T[][] = [];
  let cur: T[] = [];
  for (const item of items) {
    if (ok(item)) {
      if (!cur.length) segs.push(cur);
      cur.push(item);
    } else cur = [];
  }
  return segs;
};
function TrendChart({
  title,
  points,
  series,
  cross = false,
}: {
  title: string;
  points: WatchTrendPoint[];
  series: Series[];
  cross?: boolean;
}) {
  const id = useId(),
    host = useRef<HTMLElement>(null);
  const [width, setWidth] = useState(680),
    [selected, setSelected] = useState<string | null>(null);
  useEffect(() => {
    if (!host.current || typeof ResizeObserver === "undefined") return;
    const obs = new ResizeObserver(([e]) => {
      if (e.contentRect.width > 0)
        setWidth(Math.max(240, Math.round(e.contentRect.width)));
    });
    obs.observe(host.current);
    return () => obs.disconnect();
  }, []);
  const R = width - 16,
    si = points.findIndex((p) => p.day === selected),
    index = si < 0 ? points.length - 1 : si,
    point = points[index],
    lines = series.filter((s) => !s.shade),
    shades = series.filter((s) => s.shade),
    values = points.flatMap((p) =>
      series.flatMap((s) => (finite(p[s.key]) ? [p[s.key] as number] : [])),
    ),
    min = values.length ? Math.min(...values) : 0,
    max = values.length ? Math.max(...values) : 1,
    pad = Math.max((max - min) * 0.1, Math.abs(max) * 0.02, 0.01),
    low = min - pad,
    high = max + pad,
    start = ts(points[0].day),
    end = ts(points[points.length - 1].day);
  const x = (d: string) =>
    end === start
      ? (L + R) / 2
      : L + ((ts(d) - start) / (end - start)) * (R - L);
  const y = (v: number) => B - ((v - low) / (high - low)) * (B - T);
  const path = (k: ValueKey) =>
    splitSegs(points, (p) => finite(p[k]))
      .map((s) => `M${curve(s.map((p): Point => [x(p.day), y(p[k]!)]))}`)
      .join(" ");
  const area = (edge: ValueKey) =>
    splitSegs(points, (p) => finite(p[edge]) && finite(p.weeklyMiddle))
      .map(
        (s) =>
          `M${curve(s.map((p): Point => [x(p.day), y(p[edge]!)]))} L${curve(
            s
              .slice()
              .reverse()
              .map((p): Point => [x(p.day), y(p.weeklyMiddle!)]),
          )} Z`,
      )
      .join(" ");
  const choose = (e: PointerEvent<SVGSVGElement>) => {
    const rect = e.currentTarget.getBoundingClientRect();
    if (!rect.width) return;
    const pos = ((e.clientX - rect.left) / rect.width) * width;
    setSelected(
      points.reduce((a, b) =>
        Math.abs(x(a.day) - pos) < Math.abs(x(b.day) - pos) ? a : b,
      ).day,
    );
  };
  return (
    <section ref={host} className="watch-trend-chart" aria-labelledby={id}>
      <h4 id={id}>{title}</h4>
      {values.length ? (
        <svg
          viewBox={`0 0 ${width} ${H}`}
          role="img"
          aria-label={`${title}，${points[0].day} 至 ${points[points.length - 1].day}，单位元`}
          onPointerMove={choose}
          onPointerDown={choose}
          onPointerLeave={() => setSelected(null)}
        >
          <text x={L} y={12} className="watch-trend-axis">
            元
          </text>
          {[0, 1, 2, 3, 4].map((tick) => {
            const v = low + ((high - low) * tick) / 4;
            return (
              <g key={tick}>
                <line
                  x1={L}
                  x2={R}
                  y1={y(v)}
                  y2={y(v)}
                  className="watch-trend-grid"
                />
                <text
                  x={L - 8}
                  y={y(v) + 4}
                  textAnchor="end"
                  className="watch-trend-axis"
                >
                  {number(v)}
                </text>
              </g>
            );
          })}
          {[
            ...new Set([
              0,
              Math.floor((points.length - 1) / 2),
              points.length - 1,
            ]),
          ].map((i) => (
            <text
              key={i}
              x={x(points[i].day)}
              y={H - 10}
              textAnchor={
                i === 0 ? "start" : i === points.length - 1 ? "end" : "middle"
              }
              className="watch-trend-axis"
            >
              {points[i].day.slice(0, 7)}
            </text>
          ))}
          {shades.map((s) => (
            <path
              key={s.key}
              data-band={s.key}
              d={area(s.key)}
              className={`watch-trend-band watch-trend-band-${s.shade}`}
              fill={s.color}
              stroke="none"
            />
          ))}
          {lines.map((s) => (
            <path
              key={s.key}
              data-series={s.key}
              d={path(s.key)}
              fill="none"
              stroke={s.color}
              strokeWidth={cross ? 2 : 2.5}
              strokeDasharray={s.dash}
              vectorEffect="non-scaling-stroke"
            />
          ))}
          {cross &&
            points
              .filter((p) => p.goldenCross && finite(p.ma20))
              .map((p) => (
                <g
                  key={p.day}
                  className="watch-trend-cross"
                  aria-label={`${p.day} ${p.provisional ? "暂态金叉" : "金叉"}`}
                >
                  <circle cx={x(p.day)} cy={y(p.ma20!)} r={5} />
                  <title>
                    {p.day} ·{" "}
                    {p.provisional
                      ? "暂态金叉（本周未结束）"
                      : "20 周均线上穿 60 周均线"}
                  </title>
                </g>
              ))}
          <line
            x1={x(point.day)}
            x2={x(point.day)}
            y1={T}
            y2={B}
            className="watch-trend-cursor"
          />
          {lines
            .filter((s) => finite(point[s.key]))
            .map((s) => (
              <circle
                key={s.key}
                cx={x(point.day)}
                cy={y(point[s.key]!)}
                r={3}
                fill={s.color}
              />
            ))}
        </svg>
      ) : (
        <p className="watch-meta">当前没有可绘制的数据。</p>
      )}
      <input
        type="range"
        min={0}
        max={points.length - 1}
        value={index}
        disabled={points.length < 2}
        aria-label={`${title}查看日期`}
        aria-valuetext={point.day}
        onChange={(e) => setSelected(points[Number(e.target.value)].day)}
      />
      <dl className="watch-trend-legend">
        {series.map((s) => (
          <div
            key={s.key}
            style={{ "--series-color": s.color } as CSSProperties}
          >
            <dt>
              <i
                className={
                  s.shade
                    ? `watch-trend-band watch-trend-band-${s.shade}`
                    : undefined
                }
                style={
                  s.shade
                    ? { border: "none", background: s.color, height: 8 }
                    : { borderTopStyle: s.dash ? "dashed" : "solid" }
                }
              />
              {s.label}
            </dt>
            <dd>{number(point[s.key])}</dd>
          </div>
        ))}
      </dl>
    </section>
  );
}
export function WatchTrends({ latest }: { latest: Observation | null }) {
  const [weeks, setWeeks] = useState(0);
  const points = latest?.trends?.slice(-weeks) ?? [];
  return (
    <section
      className="watch-detail-section watch-trends"
      aria-label="股价趋势"
    >
      <div className="watch-section-title">
        <h3>股价趋势</h3>
        {points.length > 0 && (
          <label>
            范围{" "}
            <Sel
              label="趋势图范围"
              v={String(weeks)}
              on={(v) => setWeeks(Number(v))}
              opts={RANGES}
            />
          </label>
        )}
      </div>
      {points.length > 0 && (
        <>
          <TrendChart
            title="趋势图 · 月线中轨与周线 BOLL"
            points={points}
            series={bands}
          />
          <TrendChart
            title="金叉图 · 20 周与 60 周均线"
            points={points}
            series={averages}
            cross
          />
        </>
      )}
    </section>
  );
}
