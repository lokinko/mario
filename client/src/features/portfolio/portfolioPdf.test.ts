// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from "vitest";
import emptySnapshot from "../../test/emptySnapshot.json";
import type { Snapshot } from "../../types/user";
import { emptyHolding } from "./forms";
import { buildPortfolioExportReport } from "./portfolioExport";
import { buildPdfFromJpegPages, renderPortfolioPdf } from "./portfolioPdf";

const baseSnapshot = emptySnapshot as Snapshot;

type MockCanvasContext = {
  fillRect: ReturnType<typeof vi.fn>;
  scale: ReturnType<typeof vi.fn>;
  beginPath: ReturnType<typeof vi.fn>;
  roundRect: ReturnType<typeof vi.fn>;
  rect: ReturnType<typeof vi.fn>;
  moveTo: ReturnType<typeof vi.fn>;
  lineTo: ReturnType<typeof vi.fn>;
  fill: ReturnType<typeof vi.fn>;
  stroke: ReturnType<typeof vi.fn>;
  fillText: ReturnType<typeof vi.fn>;
  measureText: ReturnType<typeof vi.fn>;
  fillStyle: string;
  strokeStyle: string;
  lineWidth: number;
  font: string;
  textAlign: string;
  textBaseline: string;
};

afterEach(() => {
  vi.restoreAllMocks();
});

describe("buildPdfFromJpegPages", () => {
  it("builds a valid single-page and multi-page PDF 1.4 binary with accurate xref offsets", () => {
    const dummyJpeg = new Uint8Array([
      0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10, 0xff, 0xd9,
    ]);
    const pdf = buildPdfFromJpegPages([
      {
        widthPt: 595.28,
        heightPt: 841.89,
        widthPx: 1588,
        heightPx: 2246,
        jpegBytes: dummyJpeg,
      },
      {
        widthPt: 595.28,
        heightPt: 841.89,
        widthPx: 1588,
        heightPx: 2246,
        jpegBytes: dummyJpeg,
      },
    ]);
    const text = new TextDecoder("latin1").decode(pdf);
    expect(text.startsWith("%PDF-1.4\n")).toBe(true);
    expect(text).toContain("/Count 2");
    expect(text).toContain("/Kids [3 0 R 6 0 R]");
    expect(text).toContain("/MediaBox [0 0 595.28 841.89]");
    expect(text).toContain("/Filter /DCTDecode");
    expect(text).toContain("%%EOF");

    // Verify every xref entry points to the exact "<id> 0 obj" offset in bytes.
    const xrefMatch = /xref\n0 9\n([\s\S]+?)trailer/.exec(text);
    expect(xrefMatch).toBeTruthy();
    const entries = xrefMatch![1].trim().split("\n");
    expect(entries).toHaveLength(9);
    for (let id = 1; id <= 8; id++) {
      const offset = Number(entries[id].slice(0, 10));
      expect(text.slice(offset, offset + `${id} 0 obj`.length)).toBe(
        `${id} 0 obj`,
      );
    }
    const startxrefMatch = /startxref\n(\d+)\n%%EOF/.exec(text);
    expect(startxrefMatch).toBeTruthy();
    const xrefOffset = Number(startxrefMatch![1]);
    expect(text.slice(xrefOffset, xrefOffset + 4)).toBe("xref");
  });

  it("rejects empty page list", () => {
    expect(() => buildPdfFromJpegPages([])).toThrow("PDF 至少需要一页内容");
  });
});

describe("renderPortfolioPdf", () => {
  function mockCanvas() {
    const contexts: MockCanvasContext[] = [];
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(
      () => {
        const ctx: MockCanvasContext = {
          fillRect: vi.fn(),
          scale: vi.fn(),
          beginPath: vi.fn(),
          roundRect: vi.fn(),
          rect: vi.fn(),
          moveTo: vi.fn(),
          lineTo: vi.fn(),
          fill: vi.fn(),
          stroke: vi.fn(),
          fillText: vi.fn(),
          measureText: vi.fn((text: string) => ({ width: text.length * 7 })),
          fillStyle: "",
          strokeStyle: "",
          lineWidth: 1,
          font: "",
          textAlign: "left",
          textBaseline: "alphabetic",
        };
        contexts.push(ctx);
        return ctx as unknown as CanvasRenderingContext2D;
      },
    );
    vi.spyOn(HTMLCanvasElement.prototype, "toBlob").mockImplementation(
      (callback) => {
        callback(
          new Blob([new Uint8Array([0xff, 0xd8, 0xff, 0xd9])], {
            type: "image/jpeg",
          }),
        );
      },
    );
    return contexts;
  }

  it("renders summary, holdings, options, cash accounts, fx reference, and paginates large portfolios", async () => {
    const contexts = mockCanvas();
    const snapshot = structuredClone(baseSnapshot);
    snapshot.holdings = [
      ...Array.from({ length: 30 }, (_, index) => ({
        ...emptyHolding("CNY"),
        id: `h-${index}`,
        name: `股票持仓-${index + 1}`,
        symbol: `6000${String(index).padStart(2, "0")}.SS`,
        assetClass: "股票" as const,
        quantity: 100,
        currentPrice: 12.5,
        costPrice: 10,
        marketValue: 1250,
        costBasis: 1000,
        valuationDate: "2026-12-05",
      })),
      {
        ...emptyHolding("USD"),
        id: "opt-1",
        name: "Test Put",
        symbol: "TST261218P10",
        assetClass: "期权",
        quantity: 2,
        marketValue: 400,
        costBasis: 300,
      },
      {
        ...emptyHolding("USD"),
        id: "cash-usd",
        name: "美元账户",
        assetClass: "现金",
        marketValue: 5000,
        fxRateToBase: 7.2,
        fxRateObservedOn: "2026-12-05",
        valuationDate: "2026-12-05",
      },
    ];
    snapshot.optionContracts = {
      "opt-1": {
        underlyingId: "h-0",
        account: "IBKR",
        optionType: "put",
        side: "long",
        strike: "10",
        expiresOn: "2026-12-18",
        multiplier: "100",
      },
    };
    snapshot.holdingTradeSummaries = {
      "opt-1": {
        account: "IBKR",
        quantity: "2",
        costBasis: "300",
        averageCost: "1.5",
        realizedProfit: "0",
        dividendIncome: "0",
        settledProfit: "0",
        totalFees: "0",
        totalTaxes: "0",
        netCashFlow: "-300",
        profits: {},
        cashFlows: {},
      },
    };
    snapshot.accounting = {
      totalValue: "73500",
      holdings: Object.fromEntries(
        snapshot.holdings.map((h) => [
          h.id,
          {
            priceStatus: "confirmed",
            marketValue: String(h.marketValue),
            costBasis: String(h.costBasis),
            quantity: h.assetClass === "现金" ? null : String(h.quantity),
            costPrice: h.assetClass === "现金" ? null : "10",
            currentPrice: h.assetClass === "现金" ? null : "12.5",
            fxRate: h.currency === "USD" ? "7.2" : "1",
            unrealizedProfit: h.assetClass === "现金" ? null : "250",
            settledProfit: h.assetClass === "现金" ? null : "0",
            usable: true,
          },
        ]),
      ),
      investments: {
        value: { value: "37500", missing: 0 },
        cost: { value: "30000", missing: 0 },
        unrealized: { value: "7500", missing: 0 },
        realized: { value: "0", missing: 0 },
      },
      cash: {
        value: { value: "36000", missing: 0 },
        cost: { value: "36000", missing: 0 },
        unrealized: { value: "0", missing: 0 },
        realized: { value: "0", missing: 0 },
      },
    };
    snapshot.valuationStatus.issues = [
      {
        code: "cashNeedsReconciliation",
        holdingIds: ["cash-usd"],
        currency: "USD",
        message: "请核对美元账户余额",
      },
    ];

    const report = buildPortfolioExportReport(snapshot, {
      now: new Date(2026, 11, 6, 14, 5, 0),
    });
    const pdfBytes = await renderPortfolioPdf(report, { pnlScheme: "cn" });
    const pdfText = new TextDecoder("latin1").decode(pdfBytes);

    expect(pdfText.startsWith("%PDF-1.4")).toBe(true);
    expect(contexts.length).toBeGreaterThan(1);
    expect(pdfText).toContain(`/Count ${contexts.length}`);

    const drawnTexts = contexts.flatMap((ctx) =>
      ctx.fillText.mock.calls.map(([value]) => String(value)),
    );
    expect(drawnTexts).toContain("mario · 个人资产清单");
    expect(drawnTexts).toContain("投资持仓明细");
    expect(drawnTexts.some((t) => t.startsWith("关联期权合约明细"))).toBe(true);
    expect(drawnTexts).toContain("现金与存款账户");
    expect(drawnTexts).toContain("股票持仓-1");
    expect(drawnTexts).toContain("股票持仓-30");
    expect(drawnTexts).toContain("美元账户");
    expect(drawnTexts.some((t) => t.includes("汇率参考"))).toBe(true);
    expect(drawnTexts).toContain(`第 1 / ${contexts.length} 页`);
    expect(drawnTexts).toContain(
      `第 ${contexts.length} / ${contexts.length} 页`,
    );
  });
});
