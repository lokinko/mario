import { Button, Segmented } from "antd";
import { Download, Printer } from "lucide-react";
import { useContext, useMemo, useState } from "react";
import { AmountPrivacy, Money } from "../../components/AmountPrivacy";
import { Badge } from "../../components/Badge";
import { Callout } from "../../components/Callout";
import { Drawer } from "../../components/Drawer";
import { EmptyState } from "../../components/EmptyState";
import { saveDownload, saveTextDownload } from "../../lib/download";
import {
  formatAmount,
  formatMoney,
  formatNumber,
  formatSigned,
} from "../../lib/format";
import type { Snapshot } from "../../types/user";
import {
  buildPortfolioExportReport,
  formatPortfolioCsv,
  formatPortfolioMarkdown,
  portfolioExportFilename,
  printPortfolioReport,
  type PortfolioExportFormat,
} from "./portfolioExport";
import { renderPortfolioPdf } from "./portfolioPdf";

const formatOptions = [
  { value: "pdf", label: "PDF 报告" },
  { value: "csv", label: "CSV 表格" },
  { value: "markdown", label: "Markdown 文档" },
] as const;

const formatDescriptions: Record<PortfolioExportFormat, string> = {
  pdf: "默认格式：直接生成适合阅读、归档与打印的 A4 PDF 资产清单。",
  csv: "UTF-8（含 BOM）结构化表格，可用 Excel、Numbers 等电子表格软件打开。",
  markdown: "结构化纯文本报告，适合粘贴到笔记工具、文档或对话中复用。",
};

const formatLabels: Record<PortfolioExportFormat, string> = {
  pdf: "PDF",
  csv: "CSV",
  markdown: "Markdown",
};

function pnlClass(value: string | null): string {
  if (value == null || Number(value) === 0) return "";
  return Number(value) > 0 ? "gain" : "loss";
}

export function PortfolioExportDrawer({
  snapshot,
  onClose,
  flash,
}: {
  snapshot: Snapshot;
  onClose: () => void;
  flash: (message: string) => void;
}) {
  const [format, setFormat] = useState<PortfolioExportFormat>("pdf");
  const [includeClosed, setIncludeClosed] = useState(false);
  const [exporting, setExporting] = useState(false);
  const [error, setError] = useState("");
  const masked = useContext(AmountPrivacy);

  const report = useMemo(
    () => buildPortfolioExportReport(snapshot, { includeClosed }),
    [snapshot, includeClosed],
  );
  const { summary } = report;
  const base = summary.baseCurrency;
  const empty = report.totalItemCount === 0;

  const handleExport = async () => {
    if (empty || exporting) return;
    setExporting(true);
    setError("");
    try {
      const filename = portfolioExportFilename(report, format);
      if (format === "pdf") {
        const bytes = await renderPortfolioPdf(report);
        await saveDownload(filename, bytes, "application/pdf");
      } else if (format === "csv") {
        await saveTextDownload(
          filename,
          formatPortfolioCsv(report),
          "text/csv;charset=utf-8",
        );
      } else {
        await saveTextDownload(
          filename,
          formatPortfolioMarkdown(report),
          "text/markdown;charset=utf-8",
        );
      }
      flash(`已导出资产清单（${formatLabels[format]}）`);
    } catch (e) {
      setError(`导出失败：${e instanceof Error ? e.message : String(e)}`);
    } finally {
      setExporting(false);
    }
  };

  const handlePrint = () => {
    if (empty || exporting) return;
    setError("");
    try {
      printPortfolioReport(report);
    } catch (e) {
      setError(`打印失败：${e instanceof Error ? e.message : String(e)}`);
    }
  };

  return (
    <Drawer
      title="导出资产清单"
      subtitle={`${summary.exportDate} · 记账币种 ${base}`}
      size="wide"
      busy={exporting}
      onClose={onClose}
      footer={
        <div className="portfolio-export-footer">
          <Button
            autoInsertSpace={false}
            onClick={onClose}
            disabled={exporting}
          >
            取消
          </Button>
          {format === "pdf" && (
            <Button
              autoInsertSpace={false}
              icon={<Printer size={15} />}
              disabled={empty || exporting}
              onClick={handlePrint}
            >
              打印
            </Button>
          )}
          <Button
            autoInsertSpace={false}
            type="primary"
            icon={<Download size={15} />}
            loading={exporting}
            disabled={empty}
            onClick={() => void handleExport()}
          >
            {exporting ? "生成中…" : `导出 ${formatLabels[format]}`}
          </Button>
        </div>
      }
    >
      <div className="portfolio-export">
        <div className="portfolio-export-controls" data-presentation="true">
          <div className="portfolio-export-format-row">
            <span className="portfolio-export-label">导出格式</span>
            <Segmented
              aria-label="导出格式"
              value={format}
              options={[...formatOptions]}
              onChange={(value) => {
                setFormat(value as PortfolioExportFormat);
                setError("");
              }}
            />
          </div>
          <p className="portfolio-export-hint">{formatDescriptions[format]}</p>
          {summary.closedHoldingCount > 0 && (
            <label className="portfolio-export-toggle">
              <input
                type="checkbox"
                checked={includeClosed}
                disabled={exporting}
                onChange={(event) => setIncludeClosed(event.target.checked)}
              />
              <span>包含已清仓持仓（{summary.closedHoldingCount} 项）</span>
            </label>
          )}
        </div>

        {masked && (
          <Callout tone="info">
            当前已开启页面金额隐藏，导出的文件仍包含真实金额数据。
          </Callout>
        )}

        {report.issues.length > 0 && (
          <Callout tone="warning">
            有 {report.issues.length}{" "}
            项待核对事项（如缺少汇率或待核对账目），导出文件中将如实标注。
          </Callout>
        )}

        {error && <Callout tone="danger">{error}</Callout>}

        <section className="portfolio-export-preview" aria-label="导出内容预览">
          {empty ? (
            <EmptyState title="暂无可导出的持仓或存款账户">
              记录投资持仓或添加存款账户后，可在此生成格式化资产清单。
            </EmptyState>
          ) : (
            <>
              <div className="portfolio-export-summary-grid">
                <div className="portfolio-export-stat">
                  <span>总资产（{base}）</span>
                  <Money as="strong" className="num">
                    {summary.totalAssets == null
                      ? "—"
                      : formatMoney(summary.totalAssets, base)}
                  </Money>
                  {summary.liabilities != null && (
                    <small>
                      净资产{" "}
                      <Money className="num">
                        {summary.netAssets == null
                          ? "—"
                          : formatMoney(summary.netAssets, base)}
                      </Money>
                    </small>
                  )}
                </div>
                <div className="portfolio-export-stat">
                  <span>持仓市值</span>
                  <Money as="strong" className="num">
                    {summary.investments.value.value == null
                      ? "—"
                      : formatMoney(summary.investments.value.value, base)}
                  </Money>
                  <small>
                    {summary.openHoldingCount} 项持仓
                    {summary.investmentPct ? ` · ${summary.investmentPct}` : ""}
                  </small>
                </div>
                <div className="portfolio-export-stat">
                  <span>现金与存款</span>
                  <Money as="strong" className="num">
                    {summary.cash.value.value == null
                      ? "—"
                      : formatMoney(summary.cash.value.value, base)}
                  </Money>
                  <small>
                    {summary.cashAccountCount} 个账户
                    {summary.cashPct ? ` · ${summary.cashPct}` : ""}
                  </small>
                </div>
                <div className="portfolio-export-stat">
                  <span>浮动 / 已结算盈亏</span>
                  <Money
                    as="strong"
                    className={`num ${pnlClass(summary.investments.unrealized.value)}`}
                  >
                    {summary.investments.unrealized.value == null
                      ? "—"
                      : formatSigned(
                          summary.investments.unrealized.value,
                          (v) => formatMoney(v, base),
                        )}
                  </Money>
                  <small>
                    已结算{" "}
                    <Money className="num">
                      {summary.investments.realized.value == null
                        ? "—"
                        : formatSigned(
                            summary.investments.realized.value,
                            (v) => formatMoney(v, base),
                          )}
                    </Money>
                  </small>
                </div>
              </div>

              <div className="portfolio-export-section">
                <div className="portfolio-export-section-head">
                  <h3>投资持仓明细</h3>
                  <span>
                    {report.holdingGroups.reduce(
                      (sum, g) => sum + g.holdings.length,
                      0,
                    )}{" "}
                    项
                  </span>
                </div>
                {report.holdingGroups.length === 0 ? (
                  <p className="portfolio-export-empty-note">
                    当前无符合条件的投资持仓。
                  </p>
                ) : (
                  report.holdingGroups.map((group) => (
                    <div
                      key={group.currency}
                      className="portfolio-export-group"
                    >
                      <div className="portfolio-export-group-bar">
                        <strong>
                          {group.currency} 持仓（{group.holdings.length} 项）
                        </strong>
                        <span className="num">
                          原币{" "}
                          <Money>
                            {group.subtotalNative == null
                              ? "—"
                              : formatMoney(
                                  group.subtotalNative,
                                  group.currency,
                                )}
                          </Money>
                          {" · "}折合 {base}{" "}
                          <Money>
                            {group.subtotalBase == null
                              ? "待补汇率/估值"
                              : formatMoney(group.subtotalBase, base)}
                          </Money>
                        </span>
                      </div>
                      <div className="table-scroll">
                        <table className="portfolio-export-table">
                          <thead>
                            <tr>
                              <th>资产</th>
                              <th className="num">持仓数</th>
                              <th className="num">现价</th>
                              <th className="num">原币市值</th>
                              <th className="num">折合 {base}</th>
                              <th className="num">浮动盈亏</th>
                            </tr>
                          </thead>
                          <tbody>
                            {group.holdings.map((row) => (
                              <tr key={row.id}>
                                <td>
                                  <strong>{row.name}</strong>
                                  <div className="portfolio-export-sub">
                                    {[row.symbol, row.assetClass]
                                      .filter(Boolean)
                                      .join(" · ")}
                                    {row.notes.map((note) => (
                                      <Badge
                                        key={note}
                                        tone={
                                          note === "缺少汇率" ||
                                          note === "待核对"
                                            ? "warning"
                                            : "neutral"
                                        }
                                      >
                                        {note}
                                      </Badge>
                                    ))}
                                  </div>
                                </td>
                                <td className="num">
                                  {row.quantity == null
                                    ? "—"
                                    : formatNumber(row.quantity, 4)}
                                </td>
                                <td className="num">
                                  <Money>
                                    {row.currentPrice == null
                                      ? "—"
                                      : formatNumber(row.currentPrice, 2, true)}
                                  </Money>
                                </td>
                                <td className="num">
                                  <Money>
                                    {row.marketValue == null
                                      ? "—"
                                      : formatAmount(
                                          row.marketValue,
                                          row.currency,
                                        )}
                                  </Money>
                                </td>
                                <td className="num">
                                  <Money>
                                    {row.baseValue == null
                                      ? "—"
                                      : formatAmount(row.baseValue, base)}
                                  </Money>
                                </td>
                                <td
                                  className={`num ${pnlClass(row.unrealizedProfit)}`}
                                >
                                  <Money>
                                    {row.unrealizedProfit == null
                                      ? "—"
                                      : formatSigned(
                                          row.unrealizedProfit,
                                          (v) => formatAmount(v, row.currency),
                                        )}
                                  </Money>
                                </td>
                              </tr>
                            ))}
                          </tbody>
                        </table>
                      </div>
                    </div>
                  ))
                )}
              </div>

              {report.options.length > 0 && (
                <div className="portfolio-export-section">
                  <div className="portfolio-export-section-head">
                    <h3>关联期权合约</h3>
                    <span>
                      {report.options.length} 项（净值已合并计入标的）
                    </span>
                  </div>
                  <div className="table-scroll">
                    <table className="portfolio-export-table">
                      <thead>
                        <tr>
                          <th>合约</th>
                          <th>账户</th>
                          <th className="num">张数</th>
                          <th className="num">净市值</th>
                          <th className="num">浮动盈亏</th>
                        </tr>
                      </thead>
                      <tbody>
                        {report.options.map((opt) => (
                          <tr key={opt.id}>
                            <td>
                              <strong>
                                {opt.underlyingName} · {opt.strike}{" "}
                                {opt.optionType === "call" ? "认购" : "认沽"}{" "}
                                {opt.side === "long" ? "多头" : "空头"}
                              </strong>
                              <div className="portfolio-export-sub">
                                到期 {opt.expiresOn} · 乘数 {opt.multiplier}
                              </div>
                            </td>
                            <td>{opt.account || "—"}</td>
                            <td className="num">{opt.quantity}</td>
                            <td className="num">
                              <Money>
                                {opt.marketValue == null
                                  ? "—"
                                  : formatMoney(opt.marketValue, opt.currency)}
                              </Money>
                            </td>
                            <td
                              className={`num ${pnlClass(opt.unrealizedProfit)}`}
                            >
                              <Money>
                                {opt.unrealizedProfit == null
                                  ? "—"
                                  : formatSigned(opt.unrealizedProfit, (v) =>
                                      formatMoney(v, opt.currency),
                                    )}
                              </Money>
                            </td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                </div>
              )}

              <div className="portfolio-export-section">
                <div className="portfolio-export-section-head">
                  <h3>现金与存款账户</h3>
                  <span>{summary.cashAccountCount} 个</span>
                </div>
                {report.cashGroups.length === 0 ? (
                  <p className="portfolio-export-empty-note">
                    当前无现金或存款账户。
                  </p>
                ) : (
                  report.cashGroups.map((group) => (
                    <div
                      key={group.currency}
                      className="portfolio-export-group"
                    >
                      <div className="portfolio-export-group-bar">
                        <strong>
                          {group.currency} 存款账户（{group.accounts.length}{" "}
                          个）
                        </strong>
                        <span className="num">
                          原币{" "}
                          <Money>
                            {formatMoney(group.subtotalNative, group.currency)}
                          </Money>
                          {" · "}折合 {base}{" "}
                          <Money>
                            {group.subtotalBase == null
                              ? "待补汇率"
                              : formatMoney(group.subtotalBase, base)}
                          </Money>
                        </span>
                      </div>
                      <div className="table-scroll">
                        <table className="portfolio-export-table">
                          <thead>
                            <tr>
                              <th>账户名称</th>
                              <th className="num">余额</th>
                              <th className="num">折合 {base}</th>
                              <th className="num">核对日期</th>
                            </tr>
                          </thead>
                          <tbody>
                            {group.accounts.map((acc) => (
                              <tr key={acc.id}>
                                <td>
                                  <strong>{acc.name}</strong>
                                  {acc.notes.length > 0 && (
                                    <div className="portfolio-export-sub">
                                      {acc.notes.map((note) => (
                                        <Badge key={note} tone="warning">
                                          {note}
                                        </Badge>
                                      ))}
                                    </div>
                                  )}
                                </td>
                                <td className="num">
                                  <Money>
                                    {formatAmount(acc.amount, acc.currency)}
                                  </Money>
                                </td>
                                <td className="num">
                                  <Money>
                                    {acc.baseValue == null
                                      ? "—"
                                      : formatAmount(acc.baseValue, base)}
                                  </Money>
                                </td>
                                <td className="num">
                                  {acc.confirmedOn || "—"}
                                </td>
                              </tr>
                            ))}
                          </tbody>
                        </table>
                      </div>
                    </div>
                  ))
                )}
              </div>

              {report.fxRates.length > 0 && (
                <p className="portfolio-export-fx-note">
                  汇率参考（至 {base}）：
                  {report.fxRates
                    .map(
                      (fx) =>
                        `${fx.currency} = ${fx.rate ?? "缺失"}${fx.observedOn ? ` (${fx.observedOn})` : ""}`,
                    )
                    .join(" · ")}
                </p>
              )}
            </>
          )}
        </section>
      </div>
    </Drawer>
  );
}
