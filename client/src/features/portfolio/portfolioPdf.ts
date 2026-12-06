import {
  formatAmount,
  formatMoney,
  formatNumber,
  formatSigned,
} from "../../lib/format";
import type { PortfolioExportReport } from "./portfolioExport";

export interface PdfJpegPage {
  widthPt: number;
  heightPt: number;
  widthPx: number;
  heightPx: number;
  jpegBytes: Uint8Array;
}

const encoder = new TextEncoder();

function concatChunks(chunks: Uint8Array[]): Uint8Array {
  let total = 0;
  for (const chunk of chunks) total += chunk.byteLength;
  const output = new Uint8Array(total);
  let offset = 0;
  for (const chunk of chunks) {
    output.set(chunk, offset);
    offset += chunk.byteLength;
  }
  return output;
}

export function buildPdfFromJpegPages(pages: PdfJpegPage[]): Uint8Array {
  if (pages.length === 0) {
    throw new Error("PDF 至少需要一页内容");
  }
  const chunks: Uint8Array[] = [];
  let cursor = 0;
  const pushBytes = (bytes: Uint8Array) => {
    chunks.push(bytes);
    cursor += bytes.byteLength;
  };
  const pushText = (text: string) => pushBytes(encoder.encode(text));

  // Standard PDF 1.4 header with 4-byte binary marker comment.
  pushBytes(
    new Uint8Array([
      0x25, 0x50, 0x44, 0x46, 0x2d, 0x31, 0x2e, 0x34, 0x0a, 0x25, 0xe2, 0xe3,
      0xcf, 0xd3, 0x0a,
    ]),
  );

  const offsets: number[] = [];
  const totalObjects = 2 + pages.length * 3;
  const pageObjIds = pages.map((_, i) => 3 + i * 3);

  const startObj = (id: number) => {
    offsets[id] = cursor;
    pushText(`${id} 0 obj\n`);
  };
  const endObj = () => pushText("\nendobj\n");

  startObj(1);
  pushText("<< /Type /Catalog /Pages 2 0 R >>");
  endObj();

  startObj(2);
  pushText(
    `<< /Type /Pages /Kids [${pageObjIds.map((id) => `${id} 0 R`).join(" ")}] /Count ${pages.length} >>`,
  );
  endObj();

  pages.forEach((page, index) => {
    const pageId = 3 + index * 3;
    const imgId = pageId + 1;
    const contentId = pageId + 2;
    const wPt = page.widthPt.toFixed(2);
    const hPt = page.heightPt.toFixed(2);
    const stream = `q ${wPt} 0 0 ${hPt} 0 0 cm /Im0 Do Q\n`;
    const streamBytes = encoder.encode(stream);

    startObj(pageId);
    pushText(
      `<< /Type /Page /Parent 2 0 R /MediaBox [0 0 ${wPt} ${hPt}] /Resources << /XObject << /Im0 ${imgId} 0 R >> >> /Contents ${contentId} 0 R >>`,
    );
    endObj();

    startObj(imgId);
    pushText(
      `<< /Type /XObject /Subtype /Image /Width ${page.widthPx} /Height ${page.heightPx} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length ${page.jpegBytes.byteLength} >>\nstream\n`,
    );
    pushBytes(page.jpegBytes);
    pushText("\nendstream");
    endObj();

    startObj(contentId);
    pushText(`<< /Length ${streamBytes.byteLength} >>\nstream\n`);
    pushBytes(streamBytes);
    pushText("endstream");
    endObj();
  });

  const xrefOffset = cursor;
  pushText(`xref\n0 ${totalObjects + 1}\n`);
  pushText("0000000000 65535 f \n");
  for (let id = 1; id <= totalObjects; id++) {
    pushText(`${String(offsets[id]).padStart(10, "0")} 00000 n \n`);
  }
  pushText(
    `trailer\n<< /Size ${totalObjects + 1} /Root 1 0 R >>\nstartxref\n${xrefOffset}\n%%EOF\n`,
  );
  return concatChunks(chunks);
}

const PAGE_W = 794;
const PAGE_H = 1123;
const PDF_WIDTH_PT = 595.28;
const PDF_HEIGHT_PT = 841.89;
const RENDER_SCALE = 2;
const MARGIN_X = 42;
const MARGIN_TOP = 42;
const MARGIN_BOTTOM = 54;
const CONTENT_W = PAGE_W - MARGIN_X * 2;

const PALETTE = {
  ink: "#16283b",
  ink2: "#34475b",
  muted: "#53667b",
  subtle: "#687a8d",
  brand: "#315bb1",
  heroBg: "#162d49",
  heroText: "#f5f8fd",
  heroMuted: "#b8cce6",
  line: "#dce4ee",
  surface: "#ffffff",
  surfaceSunken: "#f4f7fb",
  headerFill: "#eef3f9",
  warningBg: "#fdf8ee",
  warningLine: "#e6cfa3",
  warningInk: "#92651a",
};

type PageCanvas = {
  canvas: HTMLCanvasElement;
  ctx: CanvasRenderingContext2D;
};

type ColumnSpec = {
  label: string;
  width: number;
  align?: "left" | "right";
};

function drawRoundRect(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  r: number,
) {
  ctx.beginPath();
  if (typeof ctx.roundRect === "function") {
    ctx.roundRect(x, y, w, h, r);
  } else {
    ctx.rect(x, y, w, h);
  }
}

function truncateText(
  ctx: CanvasRenderingContext2D,
  text: string,
  maxWidth: number,
): string {
  if (ctx.measureText(text).width <= maxWidth) return text;
  const chars = Array.from(text);
  while (
    chars.length > 0 &&
    ctx.measureText(chars.join("") + "…").width > maxWidth
  ) {
    chars.pop();
  }
  return chars.length ? chars.join("") + "…" : "…";
}

function wrapText(
  ctx: CanvasRenderingContext2D,
  value: string,
  maxWidth: number,
): string[] {
  const tokens = value.match(/[A-Za-z0-9.+-]+|./gu) ?? [];
  const lines: string[] = [];
  let line = "";
  for (const token of tokens) {
    if (
      line &&
      ctx.measureText(line + token).width > maxWidth &&
      !/^[，。；、？！）]$/.test(token)
    ) {
      lines.push(line.trimEnd());
      line = token.trimStart();
    } else {
      line += token;
    }
  }
  if (line) lines.push(line.trimEnd());
  return lines;
}

async function blobToUint8Array(blob: Blob): Promise<Uint8Array> {
  if (typeof blob.arrayBuffer === "function") {
    return new Uint8Array(await blob.arrayBuffer());
  }
  return new Promise<Uint8Array>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(new Uint8Array(reader.result as ArrayBuffer));
    reader.onerror = () => reject(reader.error ?? new Error("读取图片失败"));
    reader.readAsArrayBuffer(blob);
  });
}

function canvasToJpegBytes(canvas: HTMLCanvasElement): Promise<Uint8Array> {
  return new Promise((resolve, reject) => {
    canvas.toBlob(
      (blob) => {
        if (!blob) {
          reject(new Error("PDF 页面编码失败"));
          return;
        }
        blobToUint8Array(blob).then(resolve, reject);
      },
      "image/jpeg",
      0.92,
    );
  });
}

export async function renderPortfolioPdf(
  report: PortfolioExportReport,
  options: { pnlScheme?: "cn" | "intl" } = {},
): Promise<Uint8Array> {
  const pnlScheme =
    options.pnlScheme ??
    (typeof document !== "undefined" &&
    document.documentElement.dataset.pnl === "intl"
      ? "intl"
      : "cn");
  const upColor = pnlScheme === "intl" ? "#2f7350" : "#b4382f";
  const downColor = pnlScheme === "intl" ? "#b4382f" : "#2f7350";
  const pnlColor = (value: string | null) => {
    if (value == null || Number(value) === 0) return PALETTE.ink;
    return Number(value) > 0 ? upColor : downColor;
  };

  const font =
    (typeof document !== "undefined" &&
      getComputedStyle(document.documentElement)
        .getPropertyValue("--font-sans")
        .trim()) ||
    '"PingFang SC", "Hiragino Sans GB", "Microsoft YaHei", system-ui, sans-serif';

  const pages: PageCanvas[] = [];
  let current!: PageCanvas;
  let cursorY = MARGIN_TOP;

  const setFont = (
    ctx: CanvasRenderingContext2D,
    size: number,
    weight = 400,
  ) => {
    ctx.font = `${weight} ${size}px ${font}`;
  };

  const drawText = (
    ctx: CanvasRenderingContext2D,
    value: string,
    x: number,
    y: number,
    size: number,
    color = PALETTE.ink,
    weight = 400,
    align: CanvasTextAlign = "left",
  ) => {
    ctx.fillStyle = color;
    setFont(ctx, size, weight);
    ctx.textAlign = align;
    ctx.textBaseline = "alphabetic";
    ctx.fillText(value, x, y);
  };

  const drawLine = (
    ctx: CanvasRenderingContext2D,
    x1: number,
    y1: number,
    x2: number,
    y2: number,
    color = PALETTE.line,
    width = 1,
  ) => {
    ctx.strokeStyle = color;
    ctx.lineWidth = width;
    ctx.beginPath();
    ctx.moveTo(x1, y1);
    ctx.lineTo(x2, y2);
    ctx.stroke();
  };

  const newPage = (continuation: boolean) => {
    const canvas = document.createElement("canvas");
    canvas.width = PAGE_W * RENDER_SCALE;
    canvas.height = PAGE_H * RENDER_SCALE;
    const ctx = canvas.getContext("2d");
    if (!ctx) throw new Error("Canvas 2D 上下文不可用");
    ctx.scale(RENDER_SCALE, RENDER_SCALE);
    ctx.fillStyle = PALETTE.surface;
    ctx.fillRect(0, 0, PAGE_W, PAGE_H);
    current = { canvas, ctx };
    pages.push(current);
    cursorY = MARGIN_TOP;
    if (continuation) {
      drawText(
        ctx,
        "mario · 个人资产清单",
        MARGIN_X,
        cursorY + 12,
        11,
        PALETTE.ink2,
        600,
      );
      drawText(
        ctx,
        `${report.summary.exportedAt} · 记账币种 ${report.summary.baseCurrency}`,
        PAGE_W - MARGIN_X,
        cursorY + 12,
        10,
        PALETTE.muted,
        400,
        "right",
      );
      drawLine(ctx, MARGIN_X, cursorY + 20, PAGE_W - MARGIN_X, cursorY + 20);
      cursorY += 34;
    }
  };

  const ensureSpace = (needed: number) => {
    if (cursorY + needed > PAGE_H - MARGIN_BOTTOM) {
      newPage(true);
    }
  };

  newPage(false);

  const { summary } = report;
  const base = summary.baseCurrency;
  const moneyOrDash = (value: string | null) =>
    value == null ? "—" : formatMoney(value, base);
  const signedOrDash = (value: string | null) =>
    value == null ? "—" : formatSigned(value, (v) => formatMoney(v, base));

  // 1. Hero card
  const heroH = summary.liabilities != null ? 104 : 88;
  drawRoundRect(current.ctx, MARGIN_X, cursorY, CONTENT_W, heroH, 10);
  current.ctx.fillStyle = PALETTE.heroBg;
  current.ctx.fill();
  drawText(
    current.ctx,
    "mario · 个人资产清单",
    MARGIN_X + 20,
    cursorY + 32,
    19,
    PALETTE.heroText,
    600,
  );
  drawText(
    current.ctx,
    `导出时间：${summary.exportedAt} · 记账币种：${base} · 估值日期：${summary.valuationDate ?? "未对齐"}`,
    MARGIN_X + 20,
    cursorY + 54,
    10.5,
    PALETTE.heroMuted,
    400,
  );
  drawText(
    current.ctx,
    `持仓 ${summary.openHoldingCount} 项（已清仓 ${summary.closedHoldingCount} 项）· 期权 ${summary.optionCount} 项 · 存款 ${summary.cashAccountCount} 个账户`,
    MARGIN_X + 20,
    cursorY + 72,
    10,
    PALETTE.heroMuted,
    400,
  );
  drawText(
    current.ctx,
    `总资产（${base}）`,
    PAGE_W - MARGIN_X - 20,
    cursorY + 28,
    10.5,
    PALETTE.heroMuted,
    400,
    "right",
  );
  drawText(
    current.ctx,
    moneyOrDash(summary.totalAssets),
    PAGE_W - MARGIN_X - 20,
    cursorY + 58,
    22,
    PALETTE.heroText,
    600,
    "right",
  );
  if (summary.liabilities != null) {
    drawText(
      current.ctx,
      `净资产 ${moneyOrDash(summary.netAssets)} · 已扣负债 ${moneyOrDash(summary.liabilities)}`,
      PAGE_W - MARGIN_X - 20,
      cursorY + 82,
      10,
      PALETTE.heroMuted,
      400,
      "right",
    );
  }
  cursorY += heroH + 14;

  // 2. KPI grid (4 cards)
  const gap = 10;
  const kpiW = (CONTENT_W - gap * 3) / 4;
  const kpiH = 66;
  const kpis = [
    {
      label: "持仓市值",
      value: moneyOrDash(summary.investments.value.value),
      note: summary.investmentPct ? `占总资产 ${summary.investmentPct}` : "—",
      color: PALETTE.ink,
    },
    {
      label: "现金与存款",
      value: moneyOrDash(summary.cash.value.value),
      note: summary.cashPct ? `占总资产 ${summary.cashPct}` : "—",
      color: PALETTE.ink,
    },
    {
      label: "浮动盈亏",
      value: signedOrDash(summary.investments.unrealized.value),
      note: `成本 ${moneyOrDash(summary.investments.cost.value)}`,
      color: pnlColor(summary.investments.unrealized.value),
    },
    {
      label: "已结算收益",
      value: signedOrDash(summary.investments.realized.value),
      note:
        summary.investments.value.missing + summary.cash.value.missing > 0
          ? `待补 ${summary.investments.value.missing + summary.cash.value.missing} 项`
          : "精确会计口径",
      color: pnlColor(summary.investments.realized.value),
    },
  ];
  kpis.forEach((kpi, index) => {
    const x = MARGIN_X + index * (kpiW + gap);
    drawRoundRect(current.ctx, x, cursorY, kpiW, kpiH, 8);
    current.ctx.fillStyle = PALETTE.surfaceSunken;
    current.ctx.fill();
    current.ctx.strokeStyle = PALETTE.line;
    current.ctx.lineWidth = 1;
    current.ctx.stroke();

    drawText(current.ctx, kpi.label, x + 12, cursorY + 20, 10, PALETTE.muted);
    setFont(current.ctx, 13.5, 600);
    drawText(
      current.ctx,
      truncateText(current.ctx, kpi.value, kpiW - 24),
      x + 12,
      cursorY + 41,
      13.5,
      kpi.color,
      600,
    );
    setFont(current.ctx, 9.5, 400);
    drawText(
      current.ctx,
      truncateText(current.ctx, kpi.note, kpiW - 24),
      x + 12,
      cursorY + 57,
      9.5,
      PALETTE.subtle,
    );
  });
  cursorY += kpiH + 16;

  // 3. Issues banner
  if (report.issues.length > 0) {
    setFont(current.ctx, 10, 400);
    const wrappedIssues = report.issues.flatMap((issue) =>
      wrapText(
        current.ctx,
        `• ${issue.target}：${issue.message}`,
        CONTENT_W - 24,
      ),
    );
    const bannerH = 28 + wrappedIssues.length * 15 + 10;
    ensureSpace(bannerH + 10);
    drawRoundRect(current.ctx, MARGIN_X, cursorY, CONTENT_W, bannerH, 8);
    current.ctx.fillStyle = PALETTE.warningBg;
    current.ctx.fill();
    current.ctx.strokeStyle = PALETTE.warningLine;
    current.ctx.lineWidth = 1;
    current.ctx.stroke();
    drawText(
      current.ctx,
      `待核对提醒（${report.issues.length} 项）`,
      MARGIN_X + 12,
      cursorY + 20,
      11,
      PALETTE.warningInk,
      600,
    );
    wrappedIssues.forEach((line, index) => {
      drawText(
        current.ctx,
        line,
        MARGIN_X + 12,
        cursorY + 37 + index * 15,
        10,
        PALETTE.ink2,
      );
    });
    cursorY += bannerH + 14;
  }

  const drawSectionHeading = (title: string) => {
    drawRoundRect(current.ctx, MARGIN_X, cursorY + 2, 3, 14, 1.5);
    current.ctx.fillStyle = PALETTE.brand;
    current.ctx.fill();
    drawText(
      current.ctx,
      title,
      MARGIN_X + 10,
      cursorY + 14,
      13.5,
      PALETTE.ink,
      600,
    );
    cursorY += 24;
  };

  const drawGroupBar = (leftLabel: string, rightLabel: string) => {
    const h = 24;
    drawRoundRect(current.ctx, MARGIN_X, cursorY, CONTENT_W, h, 4);
    current.ctx.fillStyle = PALETTE.headerFill;
    current.ctx.fill();
    current.ctx.strokeStyle = PALETTE.line;
    current.ctx.lineWidth = 1;
    current.ctx.stroke();
    drawText(
      current.ctx,
      leftLabel,
      MARGIN_X + 10,
      cursorY + 16,
      10.5,
      PALETTE.ink,
      600,
    );
    drawText(
      current.ctx,
      rightLabel,
      PAGE_W - MARGIN_X - 10,
      cursorY + 16,
      10,
      PALETTE.muted,
      400,
      "right",
    );
    cursorY += h;
  };

  const drawTableHeader = (cols: ColumnSpec[]) => {
    const h = 24;
    current.ctx.fillStyle = PALETTE.surfaceSunken;
    current.ctx.fillRect(MARGIN_X, cursorY, CONTENT_W, h);
    drawLine(
      current.ctx,
      MARGIN_X,
      cursorY + h,
      PAGE_W - MARGIN_X,
      cursorY + h,
    );
    let x = MARGIN_X;
    for (const col of cols) {
      const textX = col.align === "right" ? x + col.width - 8 : x + 8;
      drawText(
        current.ctx,
        col.label,
        textX,
        cursorY + 16,
        9.5,
        PALETTE.ink2,
        600,
        col.align === "right" ? "right" : "left",
      );
      x += col.width;
    }
    cursorY += h;
  };

  // 4. Holdings section
  const holdingCols: ColumnSpec[] = [
    { label: "资产名称 / 代码", width: 176, align: "left" },
    { label: "持仓数", width: 72, align: "right" },
    { label: "现价 / 成本价", width: 92, align: "right" },
    { label: "原币市值", width: 96, align: "right" },
    { label: `折合 ${base}`, width: 96, align: "right" },
    { label: "浮动盈亏", width: 94, align: "right" },
    { label: "已结算收益", width: 84, align: "right" },
  ];
  const holdingRowH = 34;

  ensureSpace(24 + 24 + 24 + holdingRowH);
  drawSectionHeading("投资持仓明细");

  if (report.holdingGroups.length === 0) {
    drawText(
      current.ctx,
      "当前无符合条件的投资持仓。",
      MARGIN_X,
      cursorY + 14,
      10.5,
      PALETTE.muted,
    );
    cursorY += 26;
  } else {
    report.holdingGroups.forEach((group, groupIndex) => {
      const rightSummary = `原币小计：${group.subtotalNative == null ? "—" : formatMoney(group.subtotalNative, group.currency)} · 折合 ${base}：${group.subtotalBase == null ? "待补汇率/估值" : formatMoney(group.subtotalBase, base)}`;
      if (groupIndex > 0) {
        ensureSpace(24 + 24 + holdingRowH);
      }
      drawGroupBar(
        `${group.currency} 持仓（${group.holdings.length} 项）`,
        rightSummary,
      );
      drawTableHeader(holdingCols);

      group.holdings.forEach((row) => {
        if (cursorY + holdingRowH > PAGE_H - MARGIN_BOTTOM) {
          newPage(true);
          drawGroupBar(`${group.currency} 持仓（续）`, rightSummary);
          drawTableHeader(holdingCols);
        }
        const yTop = cursorY;
        const primaryY = yTop + 14;
        const subY = yTop + 27;
        let x = MARGIN_X;

        // Col 1: name + meta
        setFont(current.ctx, 10, 600);
        drawText(
          current.ctx,
          truncateText(current.ctx, row.name, holdingCols[0].width - 14),
          x + 8,
          primaryY,
          10,
          PALETTE.ink,
          600,
        );
        const subMeta = [row.symbol, row.assetClass, ...row.notes]
          .filter(Boolean)
          .join(" · ");
        if (subMeta) {
          setFont(current.ctx, 8.5, 400);
          drawText(
            current.ctx,
            truncateText(current.ctx, subMeta, holdingCols[0].width - 14),
            x + 8,
            subY,
            8.5,
            PALETTE.subtle,
          );
        }
        x += holdingCols[0].width;

        // Col 2: quantity
        drawText(
          current.ctx,
          row.quantity == null ? "—" : formatNumber(row.quantity, 4),
          x + holdingCols[1].width - 8,
          primaryY,
          9.5,
          PALETTE.ink,
          400,
          "right",
        );
        x += holdingCols[1].width;

        // Col 3: price / cost
        drawText(
          current.ctx,
          row.currentPrice == null
            ? "—"
            : formatNumber(row.currentPrice, 2, true),
          x + holdingCols[2].width - 8,
          primaryY,
          9.5,
          PALETTE.ink,
          400,
          "right",
        );
        drawText(
          current.ctx,
          `成本 ${row.costPrice == null ? "—" : formatNumber(row.costPrice, 2, true)}`,
          x + holdingCols[2].width - 8,
          subY,
          8.5,
          PALETTE.subtle,
          400,
          "right",
        );
        x += holdingCols[2].width;

        // Col 4: native market value
        drawText(
          current.ctx,
          row.marketValue == null
            ? "—"
            : formatAmount(row.marketValue, row.currency),
          x + holdingCols[3].width - 8,
          primaryY,
          9.5,
          PALETTE.ink,
          600,
          "right",
        );
        drawText(
          current.ctx,
          row.currency,
          x + holdingCols[3].width - 8,
          subY,
          8.5,
          PALETTE.subtle,
          400,
          "right",
        );
        x += holdingCols[3].width;

        // Col 5: base value + weight
        drawText(
          current.ctx,
          row.baseValue == null ? "—" : formatAmount(row.baseValue, base),
          x + holdingCols[4].width - 8,
          primaryY,
          9.5,
          PALETTE.ink,
          400,
          "right",
        );
        if (row.weightPct) {
          drawText(
            current.ctx,
            row.weightPct,
            x + holdingCols[4].width - 8,
            subY,
            8.5,
            PALETTE.subtle,
            400,
            "right",
          );
        }
        x += holdingCols[4].width;

        // Col 6: unrealized PnL + pct
        drawText(
          current.ctx,
          row.unrealizedProfit == null
            ? "—"
            : formatSigned(row.unrealizedProfit, (v) =>
                formatAmount(v, row.currency),
              ),
          x + holdingCols[5].width - 8,
          primaryY,
          9.5,
          pnlColor(row.unrealizedProfit),
          400,
          "right",
        );
        if (row.unrealizedPct) {
          drawText(
            current.ctx,
            row.unrealizedPct,
            x + holdingCols[5].width - 8,
            subY,
            8.5,
            pnlColor(row.unrealizedProfit),
            400,
            "right",
          );
        }
        x += holdingCols[5].width;

        // Col 7: settled PnL
        drawText(
          current.ctx,
          row.settledProfit == null
            ? "—"
            : formatSigned(row.settledProfit, (v) =>
                formatAmount(v, row.currency),
              ),
          x + holdingCols[6].width - 8,
          primaryY,
          9.5,
          pnlColor(row.settledProfit),
          400,
          "right",
        );

        drawLine(
          current.ctx,
          MARGIN_X,
          yTop + holdingRowH,
          PAGE_W - MARGIN_X,
          yTop + holdingRowH,
        );
        cursorY += holdingRowH;
      });
      cursorY += 10;
    });
  }

  // 5. Options section (when present)
  if (report.options.length > 0) {
    const optCols: ColumnSpec[] = [
      { label: "标的 / 合约", width: 226, align: "left" },
      { label: "账户", width: 110, align: "left" },
      { label: "张数", width: 64, align: "right" },
      { label: "净市值", width: 104, align: "right" },
      { label: "浮动盈亏", width: 103, align: "right" },
      { label: "已结算盈亏", width: 103, align: "right" },
    ];
    const optRowH = 32;
    ensureSpace(24 + 24 + optRowH);
    drawSectionHeading(
      `关联期权合约明细（${report.options.length} 项 · 净值已合并计入标的）`,
    );
    drawTableHeader(optCols);

    report.options.forEach((opt) => {
      if (cursorY + optRowH > PAGE_H - MARGIN_BOTTOM) {
        newPage(true);
        drawSectionHeading("关联期权合约明细（续）");
        drawTableHeader(optCols);
      }
      const yTop = cursorY;
      const primaryY = yTop + 14;
      const subY = yTop + 26;
      let x = MARGIN_X;

      const label = `${opt.underlyingName} · ${opt.strike} ${opt.optionType === "call" ? "认购" : "认沽"} ${opt.side === "long" ? "多头" : "空头"}`;
      setFont(current.ctx, 10, 600);
      drawText(
        current.ctx,
        truncateText(current.ctx, label, optCols[0].width - 14),
        x + 8,
        primaryY,
        10,
        PALETTE.ink,
        600,
      );
      setFont(current.ctx, 8.5, 400);
      drawText(
        current.ctx,
        truncateText(
          current.ctx,
          [
            `到期 ${opt.expiresOn}`,
            `乘数 ${opt.multiplier}`,
            ...opt.notes,
          ].join(" · "),
          optCols[0].width - 14,
        ),
        x + 8,
        subY,
        8.5,
        PALETTE.subtle,
      );
      x += optCols[0].width;

      setFont(current.ctx, 9.5, 400);
      drawText(
        current.ctx,
        truncateText(current.ctx, opt.account || "—", optCols[1].width - 14),
        x + 8,
        primaryY,
        9.5,
        PALETTE.ink2,
      );
      x += optCols[1].width;

      drawText(
        current.ctx,
        opt.quantity,
        x + optCols[2].width - 8,
        primaryY,
        9.5,
        PALETTE.ink,
        400,
        "right",
      );
      x += optCols[2].width;

      drawText(
        current.ctx,
        opt.marketValue == null
          ? "—"
          : formatMoney(opt.marketValue, opt.currency),
        x + optCols[3].width - 8,
        primaryY,
        9.5,
        PALETTE.ink,
        600,
        "right",
      );
      x += optCols[3].width;

      drawText(
        current.ctx,
        opt.unrealizedProfit == null
          ? "—"
          : formatSigned(opt.unrealizedProfit, (v) =>
              formatMoney(v, opt.currency),
            ),
        x + optCols[4].width - 8,
        primaryY,
        9.5,
        pnlColor(opt.unrealizedProfit),
        400,
        "right",
      );
      x += optCols[4].width;

      drawText(
        current.ctx,
        opt.settledProfit == null
          ? "—"
          : formatSigned(opt.settledProfit, (v) =>
              formatMoney(v, opt.currency),
            ),
        x + optCols[5].width - 8,
        primaryY,
        9.5,
        pnlColor(opt.settledProfit),
        400,
        "right",
      );

      drawLine(
        current.ctx,
        MARGIN_X,
        yTop + optRowH,
        PAGE_W - MARGIN_X,
        yTop + optRowH,
      );
      cursorY += optRowH;
    });
    cursorY += 12;
  }

  // 6. Cash & deposits section
  const cashCols: ColumnSpec[] = [
    { label: "账户名称", width: 230, align: "left" },
    { label: "币种", width: 70, align: "left" },
    { label: "账户余额", width: 150, align: "right" },
    { label: `折合 ${base}`, width: 150, align: "right" },
    { label: "核对日期", width: 110, align: "right" },
  ];
  const cashRowH = 30;

  ensureSpace(24 + 24 + 24 + cashRowH);
  drawSectionHeading("现金与存款账户");

  if (report.cashGroups.length === 0) {
    drawText(
      current.ctx,
      "当前无现金或存款账户。",
      MARGIN_X,
      cursorY + 14,
      10.5,
      PALETTE.muted,
    );
    cursorY += 26;
  } else {
    report.cashGroups.forEach((group, groupIndex) => {
      const rightSummary = `原币小计：${formatMoney(group.subtotalNative, group.currency)} · 折合 ${base}：${group.subtotalBase == null ? "待补汇率" : formatMoney(group.subtotalBase, base)}`;
      if (groupIndex > 0) {
        ensureSpace(24 + 24 + cashRowH);
      }
      drawGroupBar(
        `${group.currency} 存款账户（${group.accounts.length} 个）`,
        rightSummary,
      );
      drawTableHeader(cashCols);

      group.accounts.forEach((acc) => {
        if (cursorY + cashRowH > PAGE_H - MARGIN_BOTTOM) {
          newPage(true);
          drawGroupBar(`${group.currency} 存款账户（续）`, rightSummary);
          drawTableHeader(cashCols);
        }
        const yTop = cursorY;
        const primaryY = yTop + 14;
        const subY = yTop + 25;
        let x = MARGIN_X;

        setFont(current.ctx, 10, 600);
        drawText(
          current.ctx,
          truncateText(current.ctx, acc.name, cashCols[0].width - 14),
          x + 8,
          primaryY,
          10,
          PALETTE.ink,
          600,
        );
        if (acc.notes.length > 0) {
          drawText(
            current.ctx,
            acc.notes.join(" · "),
            x + 8,
            subY,
            8.5,
            PALETTE.warningInk,
          );
        }
        x += cashCols[0].width;

        drawText(current.ctx, acc.currency, x + 8, primaryY, 9.5, PALETTE.ink2);
        x += cashCols[1].width;

        drawText(
          current.ctx,
          formatAmount(acc.amount, acc.currency),
          x + cashCols[2].width - 8,
          primaryY,
          9.5,
          PALETTE.ink,
          600,
          "right",
        );
        x += cashCols[2].width;

        drawText(
          current.ctx,
          acc.baseValue == null ? "—" : formatAmount(acc.baseValue, base),
          x + cashCols[3].width - 8,
          primaryY,
          9.5,
          PALETTE.ink,
          400,
          "right",
        );
        if (acc.weightPct) {
          drawText(
            current.ctx,
            acc.weightPct,
            x + cashCols[3].width - 8,
            subY,
            8.5,
            PALETTE.subtle,
            400,
            "right",
          );
        }
        x += cashCols[3].width;

        drawText(
          current.ctx,
          acc.confirmedOn || "—",
          x + cashCols[4].width - 8,
          primaryY,
          9.5,
          PALETTE.muted,
          400,
          "right",
        );

        drawLine(
          current.ctx,
          MARGIN_X,
          yTop + cashRowH,
          PAGE_W - MARGIN_X,
          yTop + cashRowH,
        );
        cursorY += cashRowH;
      });
      cursorY += 10;
    });
  }

  // 7. FX reference bar
  if (report.fxRates.length > 0) {
    const fxLine =
      `汇率参考（至 ${base}）：` +
      report.fxRates
        .map(
          (fx) =>
            `${fx.currency} = ${fx.rate ?? "缺失"}${fx.observedOn ? ` (${fx.observedOn})` : ""}`,
        )
        .join("  ｜  ");
    setFont(current.ctx, 9.5, 400);
    const wrappedFx = wrapText(current.ctx, fxLine, CONTENT_W);
    ensureSpace(wrappedFx.length * 14 + 14);
    cursorY += 4;
    drawLine(current.ctx, MARGIN_X, cursorY, PAGE_W - MARGIN_X, cursorY);
    cursorY += 14;
    wrappedFx.forEach((line, index) => {
      drawText(
        current.ctx,
        line,
        MARGIN_X,
        cursorY + index * 14,
        9.5,
        PALETTE.muted,
      );
    });
  }

  // Add page footers after total page count is known.
  const totalPages = pages.length;
  pages.forEach((page, index) => {
    drawLine(page.ctx, MARGIN_X, PAGE_H - 38, PAGE_W - MARGIN_X, PAGE_H - 38);
    drawText(
      page.ctx,
      "由 mario 个人投资工作台生成 · 仅供参考核对",
      MARGIN_X,
      PAGE_H - 22,
      9,
      PALETTE.subtle,
    );
    drawText(
      page.ctx,
      `第 ${index + 1} / ${totalPages} 页`,
      PAGE_W - MARGIN_X,
      PAGE_H - 22,
      9,
      PALETTE.subtle,
      400,
      "right",
    );
  });

  const encodedPages: PdfJpegPage[] = await Promise.all(
    pages.map(async (page) => ({
      widthPt: PDF_WIDTH_PT,
      heightPt: PDF_HEIGHT_PT,
      widthPx: page.canvas.width,
      heightPx: page.canvas.height,
      jpegBytes: await canvasToJpegBytes(page.canvas),
    })),
  );

  return buildPdfFromJpegPages(encodedPages);
}
