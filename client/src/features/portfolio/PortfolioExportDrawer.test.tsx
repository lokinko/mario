// @vitest-environment jsdom
import { beforeEach, expect, it, vi } from "vitest";
import { AmountPrivacy, DraftProtection } from "../../components/ui";
import * as downloadLib from "../../lib/download";
import * as F from "../../test/fixtures";
import { PortfolioExportDrawer } from "./PortfolioExportDrawer";
import * as pdfModule from "./portfolioPdf";
const snap = () => {
  const s1 = F.mkHolding({ id: "s1" });
  const cash = F.mkHolding({
    id: "cash-1",
    name: "招商银行卡",
    assetClass: "现金",
    marketValue: 20000,
  });
  return F.mkSnapshot({
    holdings: [
      s1,
      F.mkHolding({
        id: "c1",
        name: "已清仓股票",
        symbol: "601398.SS",
        quantity: 0,
        marketValue: 0,
        costBasis: 0,
      }),
      cash,
    ],
    holdingTradeSummaries: {
      c1: F.mkTradeSummary({
        quantity: "0",
        costBasis: "0",
        averageCost: "0",
        realizedProfit: "1200",
        settledProfit: "1200",
      }),
    },
    accounting: {
      totalValue: "50000",
      holdings: { s1: F.mkAccHolding(s1), "cash-1": F.mkAccHolding(cash) },
      investments: F.mkTotals("30000", "25000", "5000", "1200"),
      cash: F.mkTotals("20000", "20000"),
    },
  });
};
beforeEach(() => {
  vi.spyOn(downloadLib, "saveDownload").mockResolvedValue();
  vi.spyOn(downloadLib, "saveTextDownload").mockResolvedValue();
  vi.spyOn(pdfModule, "renderPortfolioPdf").mockResolvedValue(
    new Uint8Array([0x25, 0x50, 0x44, 0x46]),
  );
});
it("exports PDF, CSV, Markdown with privacy notice, closed toggle, empty state, and no dirty-draft prompt", async () => {
  const [flash, markEdited, onClose] = [vi.fn(), vi.fn(), vi.fn()];
  const { rerender } = F.render(
    <DraftProtection.Provider value={{ markEdited, clearDraft: vi.fn() }}>
      <AmountPrivacy.Provider value={true}>
        <PortfolioExportDrawer
          snapshot={snap()}
          onClose={onClose}
          flash={flash}
        />
      </AmountPrivacy.Provider>
    </DraftProtection.Provider>,
  );
  expect(F.screen.getByText(/页面金额隐藏/)).toBeTruthy();
  F.click("导出 PDF");
  await F.waitFor(() =>
    expect(downloadLib.saveDownload).toHaveBeenCalledWith(
      expect.stringMatching(/\.pdf$/),
      expect.any(Uint8Array),
      "application/pdf",
    ),
  );
  F.click("包含已清仓持仓（1 项）", "checkbox");
  expect(F.screen.getByLabelText("导出内容预览").textContent).toContain(
    "已清仓股票",
  );
  for (const [tab, label, ext, text, mime] of [
    ["CSV 表格", "导出 CSV", /\.csv$/, "长江电力", "text/csv;charset=utf-8"],
    [
      "Markdown 文档",
      "导出 Markdown",
      /\.md$/,
      "# Mario 个人资产清单",
      "text/markdown;charset=utf-8",
    ],
  ] as const) {
    F.fireEvent.click(F.screen.getByText(tab));
    F.click(label);
    await F.waitFor(() =>
      expect(downloadLib.saveTextDownload).toHaveBeenCalledWith(
        expect.stringMatching(ext),
        expect.stringContaining(text),
        mime,
      ),
    );
  }
  F.click("关闭详情");
  expect(markEdited).not.toHaveBeenCalled();
  expect(onClose).toHaveBeenCalledOnce();
  rerender(
    <PortfolioExportDrawer
      snapshot={F.mkSnapshot()}
      onClose={vi.fn()}
      flash={vi.fn()}
    />,
  );
  expect(F.btn("导出 PDF").disabled).toBe(true);
});
