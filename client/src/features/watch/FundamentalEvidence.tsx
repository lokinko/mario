import type { WatchScreen } from "../../api/watch";
import { ExternalLink } from "../../components/ui";
import { formatNumber } from "../../lib/format";
import { fundamentalKeys, fundamentalOptions } from "./presentation";

const outcome = (value: boolean | null | undefined) =>
  value == null ? "未知" : value ? "满足" : "未满足";
const averageLabel = (value: string, passed: boolean | null) => {
  const rounded = formatNumber(value, 4);
  return !passed && rounded === "10" ? "低于 10%（未取整）" : rounded + "%";
};
const fetched = (at: string) =>
  new Date(at).toLocaleString("zh-CN", {
    timeZone: "Asia/Shanghai",
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
    hour12: false,
  });

export function FundamentalEvidence({
  screen,
  loading,
}: {
  screen?: WatchScreen | null;
  loading: boolean;
}) {
  const evidence = screen?.evidence;
  return (
    <section
      className="watch-detail-section watch-fundamentals"
      aria-label="基本面核对"
    >
      <h3>基本面核对</h3>
      <div className="watch-checks">
        {fundamentalKeys.map((k) => (
          <span key={k} className={screen?.[k] ? "met" : ""}>
            {fundamentalOptions[k]} · {outcome(screen?.[k])}
          </span>
        ))}
      </div>
      {screen?.annualRefreshFailed && (
        <p className="watch-data-issue">
          年报更新失败，
          {screen.lastReportYear
            ? `保留截至 ${screen.lastReportYear} 年的资料。`
            : "暂无可用年报。"}
        </p>
      )}
      {evidence ? (
        <>
          <div className="table-scroll">
            <table className="watch-events" aria-label="年度现金分红">
              <caption>
                按除息日归入最近五个完整自然年，只计已实施的现金分红。
              </caption>
              <thead>
                <tr>
                  <th>年份</th>
                  <th>派现</th>
                  <th>除息日 · 每十股税前派现 / 元</th>
                </tr>
              </thead>
              <tbody>
                {evidence.dividends.map((y) => (
                  <tr key={y.year}>
                    <td>{y.year}</td>
                    <td>{y.paid == null ? "未知" : y.paid ? "有" : "无"}</td>
                    <td>
                      {y.events.length
                        ? y.events.map((e) => (
                            <div key={e.exDate + "-" + e.reportDate}>
                              {e.exDate} · {e.cashPerTen}
                            </div>
                          ))
                        : "—"}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          <p className="watch-meta">
            {screen?.dividendAsOf
              ? `分红资料截至 ${screen.dividendAsOf}`
              : "暂无完整分红资料"}
            {evidence.dividendFetchedAt &&
              ` · 采集于 ${fetched(evidence.dividendFetchedAt)}`}
            {evidence.dividendSources.map((href, i) => (
              <ExternalLink key={href} href={href}>
                分红来源{evidence.dividendSources.length > 1 ? i + 1 : ""}
              </ExternalLink>
            ))}
          </p>
          {evidence.reports.length > 0 ? (
            <div className="table-scroll">
              <table className="watch-events" aria-label="年报盈利与加权 ROE">
                <caption>
                  {screen?.averageRoe != null
                    ? `近三年加权 ROE 算术平均值 ${averageLabel(screen.averageRoe, screen.roePassed)}`
                    : "连续三年可用年报或加权 ROE 数据不足"}
                </caption>
                <thead>
                  <tr>
                    <th>年报</th>
                    <th>披露日期</th>
                    <th>扣非归母净利润 / 元</th>
                    <th>加权 ROE</th>
                  </tr>
                </thead>
                <tbody>
                  {evidence.reports.map((r) => (
                    <tr key={r.period}>
                      <td>{r.period.slice(0, 4)}</td>
                      <td>{r.disclosedOn}</td>
                      <td>
                        {r.adjustedProfit == null
                          ? "未知"
                          : formatNumber(r.adjustedProfit, 2, true)}
                      </td>
                      <td>
                        {r.weightedRoe == null ? "未知" : r.weightedRoe + "%"}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          ) : (
            <p className="watch-meta">尚无可核实的年度财务数据。</p>
          )}
          <p className="watch-meta">
            {evidence.fetchedAt &&
              `年报指标采集于 ${fetched(evidence.fetchedAt)}`}
            {evidence.annualSource && (
              <ExternalLink href={evidence.annualSource}>
                东方财富年报指标
              </ExternalLink>
            )}
          </p>
        </>
      ) : (
        !loading && <p className="watch-meta">逐年资料暂不可用。</p>
      )}
    </section>
  );
}
