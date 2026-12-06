// @vitest-environment jsdom
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AmountPrivacy } from "../../components/AmountPrivacy";
import { DraftProtection } from "../../components/DraftProtection";
import * as downloadLib from "../../lib/download";
import emptySnapshot from "../../test/emptySnapshot.json";
import type { Snapshot } from "../../types/user";
import { emptyHolding } from "./forms";
import { PortfolioExportDrawer } from "./PortfolioExportDrawer";
import * as pdfModule from "./portfolioPdf";

const baseSnapshot = emptySnapshot as Snapshot;

function makeSnapshot(): Snapshot {
  const s = structuredClone(baseSnapshot);
  s.holdings = [
    {
      ...emptyHolding("CNY"),
      id: "stock-1",
      name: "长江电力",
      symbol: "600900.SS",
      assetClass: "股票",
      quantity: 1000,
      currentPrice: 30,
      costPrice: 25,
      marketValue: 30000,
      costBasis: 25000,
      valuationDate: "2026-12-05",
    },
    {
      ...emptyHolding("CNY"),
      id: "closed-1",
      name: "已清仓股票",
      symbol: "601398.SS",
      assetClass: "股票",
      quantity: 0,
      marketValue: 0,
      costBasis: 0,
    },
    {
      ...emptyHolding("CNY"),
      id: "cash-1",
      name: "招商银行卡",
      assetClass: "现金",
      marketValue: 20000,
      valuationDate: "2026-12-05",
    },
  ];
  s.holdingTradeSummaries = {
    "closed-1": {
      account: "券商",
      quantity: "0",
      costBasis: "0",
      averageCost: "0",
      realizedProfit: "1200",
      dividendIncome: "0",
      settledProfit: "1200",
      totalFees: "0",
      totalTaxes: "0",
      netCashFlow: "1200",
      profits: {},
      cashFlows: {},
    },
  };
  s.accounting = {
    totalValue: "50000",
    holdings: {
      "stock-1": {
        priceStatus: "confirmed",
        marketValue: "30000",
        costBasis: "25000",
        quantity: "1000",
        costPrice: "25",
        currentPrice: "30",
        fxRate: "1",
        unrealizedProfit: "5000",
        settledProfit: "0",
        usable: true,
      },
      "cash-1": {
        priceStatus: "confirmed",
        marketValue: "20000",
        costBasis: "20000",
        quantity: null,
        costPrice: null,
        currentPrice: null,
        fxRate: "1",
        unrealizedProfit: null,
        settledProfit: null,
        usable: true,
      },
    },
    investments: {
      value: { value: "30000", missing: 0 },
      cost: { value: "25000", missing: 0 },
      unrealized: { value: "5000", missing: 0 },
      realized: { value: "1200", missing: 0 },
    },
    cash: {
      value: { value: "20000", missing: 0 },
      cost: { value: "20000", missing: 0 },
      unrealized: { value: "0", missing: 0 },
      realized: { value: "0", missing: 0 },
    },
  };
  return s;
}

beforeEach(() => {
  vi.spyOn(downloadLib, "saveDownload").mockResolvedValue();
  vi.spyOn(downloadLib, "saveTextDownload").mockResolvedValue();
  vi.spyOn(pdfModule, "renderPortfolioPdf").mockResolvedValue(
    new Uint8Array([0x25, 0x50, 0x44, 0x46]),
  );
});

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe("PortfolioExportDrawer", () => {
  it("defaults to PDF format, exports PDF via saveDownload, and flashes confirmation", async () => {
    const flash = vi.fn();
    render(
      <PortfolioExportDrawer
        snapshot={makeSnapshot()}
        onClose={vi.fn()}
        flash={flash}
      />,
    );

    const exportBtn = screen.getByRole("button", { name: "导出 PDF" });
    expect(screen.getByRole("button", { name: "打印" })).toBeTruthy();
    expect(screen.getByLabelText("导出内容预览").textContent).toContain(
      "长江电力",
    );
    expect(screen.getByLabelText("导出内容预览").textContent).toContain(
      "招商银行卡",
    );

    fireEvent.click(exportBtn);
    await waitFor(() =>
      expect(downloadLib.saveDownload).toHaveBeenCalledWith(
        expect.stringMatching(/^mario-资产清单-\d{4}-\d{2}-\d{2}\.pdf$/),
        expect.any(Uint8Array),
        "application/pdf",
      ),
    );
    expect(flash).toHaveBeenCalledWith("已导出资产清单（PDF）");
  });

  it("switches to CSV and Markdown formats and downloads with real amounts", async () => {
    const flash = vi.fn();
    render(
      <AmountPrivacy.Provider value={true}>
        <PortfolioExportDrawer
          snapshot={makeSnapshot()}
          onClose={vi.fn()}
          flash={flash}
        />
      </AmountPrivacy.Provider>,
    );

    expect(
      screen.getByText(
        "当前已开启页面金额隐藏，导出的文件仍包含真实金额数据。",
      ),
    ).toBeTruthy();
    expect(screen.getAllByText("金额已隐藏").length).toBeGreaterThan(0);

    fireEvent.click(screen.getByText("CSV 表格"));
    expect(screen.queryByRole("button", { name: "打印" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "导出 CSV" }));
    await waitFor(() =>
      expect(downloadLib.saveTextDownload).toHaveBeenCalledWith(
        expect.stringMatching(/\.csv$/),
        expect.stringContaining("长江电力"),
        "text/csv;charset=utf-8",
      ),
    );

    fireEvent.click(screen.getByText("Markdown 文档"));
    fireEvent.click(screen.getByRole("button", { name: "导出 Markdown" }));
    await waitFor(() =>
      expect(downloadLib.saveTextDownload).toHaveBeenCalledWith(
        expect.stringMatching(/\.md$/),
        expect.stringContaining("# Mario 个人资产清单"),
        "text/markdown;charset=utf-8",
      ),
    );
  });

  it("toggles closed holdings and format without triggering draft confirmation on close", () => {
    const confirmSpy = vi.spyOn(window, "confirm").mockReturnValue(true);
    const markEdited = vi.fn();
    const clearDraft = vi.fn();
    const onClose = vi.fn();
    render(
      <DraftProtection.Provider value={{ markEdited, clearDraft }}>
        <PortfolioExportDrawer
          snapshot={makeSnapshot()}
          onClose={onClose}
          flash={vi.fn()}
        />
      </DraftProtection.Provider>,
    );

    expect(screen.getByLabelText("导出内容预览").textContent).not.toContain(
      "已清仓股票",
    );
    fireEvent.click(
      screen.getByRole("checkbox", { name: "包含已清仓持仓（1 项）" }),
    );
    expect(screen.getByLabelText("导出内容预览").textContent).toContain(
      "已清仓股票",
    );
    fireEvent.click(screen.getByText("CSV 表格"));
    fireEvent.click(screen.getByRole("button", { name: "关闭详情" }));

    expect(markEdited).not.toHaveBeenCalled();
    expect(confirmSpy).not.toHaveBeenCalled();
    expect(onClose).toHaveBeenCalledOnce();
  });

  it("disables export and print buttons when there are no holdings or cash accounts", () => {
    render(
      <PortfolioExportDrawer
        snapshot={structuredClone(baseSnapshot)}
        onClose={vi.fn()}
        flash={vi.fn()}
      />,
    );

    expect(screen.getByText("暂无可导出的持仓或存款账户")).toBeTruthy();
    expect(
      (screen.getByRole("button", { name: "导出 PDF" }) as HTMLButtonElement)
        .disabled,
    ).toBe(true);
    expect(
      (screen.getByRole("button", { name: "打印" }) as HTMLButtonElement)
        .disabled,
    ).toBe(true);
  });
});
