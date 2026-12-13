import { Download, Printer } from "lucide-react";
import { useContext, useMemo, useState } from "react";
import {
  AmountPrivacy,
  Button,
  Callout,
  Drawer,
  EmptyState,
  Money,
  Segmented,
} from "../../components/ui";
import { saveDownload, saveTextDownload } from "../../lib/download";
import type { Snapshot } from "../../types/user";
import * as PE from "./portfolioExport";
import { renderPortfolioPdf } from "./portfolioPdf";
const FORMATS = [
  [
    "pdf",
    "PDF 报告",
    "PDF",
    "默认格式：直接生成适合阅读、归档与打印的 A4 PDF 资产清单。",
  ],
  [
    "csv",
    "CSV 表格",
    "CSV",
    "UTF-8（含 BOM）结构化表格，可用 Excel、Numbers 等电子表格软件打开。",
  ],
  [
    "markdown",
    "Markdown 文档",
    "Markdown",
    "结构化纯文本报告，适合粘贴到笔记工具、文档或对话中复用。",
  ],
] as const;
const pnlCls = (v: string | null) =>
  !v || Number(v) === 0 ? "" : Number(v) > 0 ? "gain" : "loss";
export function PortfolioExportDrawer({
  snapshot,
  onClose,
  flash,
}: {
  snapshot: Snapshot;
  onClose: () => void;
  flash: (message: string) => void;
}) {
  const [format, setFormat] = useState<PE.PortfolioExportFormat>("pdf"),
    [includeClosed, setIncludeClosed] = useState(false),
    [exporting, setExporting] = useState(false),
    [error, setError] = useState(""),
    masked = useContext(AmountPrivacy),
    report = useMemo(
      () => PE.buildPortfolioExportReport(snapshot, { includeClosed }),
      [snapshot, includeClosed],
    ),
    { summary: s } = report,
    base = s.baseCurrency,
    empty = !report.totalItemCount,
    [, , short, desc] = FORMATS.find(([v]) => v === format)!;
  const handleExport = async () => {
    if (empty || exporting) return;
    setExporting(true);
    setError("");
    try {
      const name = PE.portfolioExportFilename(report, format);
      if (format === "pdf")
        await saveDownload(
          name,
          await renderPortfolioPdf(report),
          "application/pdf",
        );
      else
        await saveTextDownload(
          name,
          format === "csv"
            ? PE.formatPortfolioCsv(report)
            : PE.formatPortfolioMarkdown(report),
          `text/${format};charset=utf-8`,
        );
      flash(`已导出资产清单（${short}）`);
    } catch (e) {
      setError(`导出失败：${e instanceof Error ? e.message : String(e)}`);
    } finally {
      setExporting(false);
    }
  };
  return (
    <Drawer
      title="导出资产清单"
      subtitle={`${s.exportDate} · 记账币种 ${base}`}
      size="wide"
      busy={exporting}
      onClose={onClose}
      footer={
        <div className="portfolio-export-footer">
          <Button onClick={onClose} disabled={exporting}>
            取消
          </Button>
          {format === "pdf" && (
            <Button
              icon={<Printer size={15} />}
              disabled={empty || exporting}
              onClick={() => {
                setError("");
                try {
                  PE.printPortfolioReport(report);
                } catch (e) {
                  setError(
                    `打印失败：${e instanceof Error ? e.message : String(e)}`,
                  );
                }
              }}
            >
              打印
            </Button>
          )}
          <Button
            type="primary"
            icon={<Download size={15} />}
            loading={exporting}
            disabled={empty}
            onClick={() => void handleExport()}
          >
            {exporting ? "生成中…" : `导出 ${short}`}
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
              options={FORMATS.map(([value, label]) => ({ value, label }))}
              onChange={(v) => {
                setFormat(v as PE.PortfolioExportFormat);
                setError("");
              }}
            />
          </div>
          <p className="portfolio-export-hint">{desc}</p>
          {s.closedHoldingCount > 0 && (
            <label className="portfolio-export-toggle">
              <input
                type="checkbox"
                checked={includeClosed}
                disabled={exporting}
                onChange={(e) => setIncludeClosed(e.target.checked)}
              />
              <span>包含已清仓持仓（{s.closedHoldingCount} 项）</span>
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
                {[
                  [
                    `总资产（${base}）`,
                    PE.moneyDash(s.totalAssets, base),
                    s.liabilities != null && (
                      <>
                        净资产{" "}
                        <Money className="num">
                          {PE.moneyDash(s.netAssets, base)}
                        </Money>
                      </>
                    ),
                    "",
                  ],
                  [
                    "持仓市值",
                    PE.moneyDash(s.investments.value.value, base),
                    s.investmentPct && `占总资产 ${s.investmentPct}`,
                    "",
                  ],
                  [
                    "现金与存款",
                    PE.moneyDash(s.cash.value.value, base),
                    s.cashPct && `占总资产 ${s.cashPct}`,
                    "",
                  ],
                  [
                    "浮动盈亏",
                    PE.signedDash(s.investments.unrealized.value, base),
                    null,
                    pnlCls(s.investments.unrealized.value),
                  ],
                ].map(([label, val, sub, cls]) => (
                  <div className="portfolio-export-stat" key={String(label)}>
                    <span>{label}</span>
                    <Money as="strong" className={`num ${cls}`}>
                      {val}
                    </Money>
                    {sub && <small>{sub}</small>}
                  </div>
                ))}
              </div>
              {PE.buildReportSections(report, pnlCls)
                .flatMap((sec) => sec.tables)
                .map((t, ti) => (
                  <div
                    className="portfolio-export-group"
                    key={`${t.barL}-${ti}`}
                  >
                    <div className="portfolio-export-group-head">
                      <strong>{t.barL}</strong>
                      {t.barR && <Money className="num">{t.barR}</Money>}
                    </div>
                    <div className="table-scroll">
                      <table className="portfolio-export-table">
                        <thead>
                          <tr>
                            {t.cols.map(([h, , num]) => (
                              <th key={h} className={num ? "num" : undefined}>
                                {h}
                              </th>
                            ))}
                          </tr>
                        </thead>
                        <tbody>
                          {t.rows.map((row, ri) => (
                            <tr key={ri}>
                              {row.map(([val, sub, cls], ci) => {
                                const [label, , num] = t.cols[ci];
                                const body = (
                                  <>
                                    {ci === 0 ? <strong>{val}</strong> : val}
                                    {sub && (
                                      <div className="portfolio-export-sub">
                                        {sub}
                                      </div>
                                    )}
                                  </>
                                );
                                return num && !/数量|张数|日期/.test(label) ? (
                                  <Money
                                    as="td"
                                    key={ci}
                                    className={`num ${cls ?? ""}`}
                                  >
                                    {body}
                                  </Money>
                                ) : (
                                  <td
                                    key={ci}
                                    className={num ? "num" : undefined}
                                  >
                                    {body}
                                  </td>
                                );
                              })}
                            </tr>
                          ))}
                        </tbody>
                      </table>
                    </div>
                  </div>
                ))}
            </>
          )}
        </section>
      </div>
    </Drawer>
  );
}
