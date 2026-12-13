import { formatMoney } from "../../lib/format";
import * as PE from "./portfolioExport";
type PdfJpegPage = {
  widthPt: number;
  heightPt: number;
  widthPx: number;
  heightPx: number;
  jpegBytes: Uint8Array;
};
const enc = new TextEncoder();
const PDF_HDR = new Uint8Array([
  37, 80, 68, 70, 45, 49, 46, 52, 10, 37, 226, 227, 207, 211, 10,
]);
function buildPdfFromJpegPages(pages: PdfJpegPage[]): Uint8Array {
  if (!pages.length) throw new Error("PDF 至少需要一页内容");
  const chunks: Uint8Array[] = [],
    offsets: number[] = [];
  let cursor = 0;
  const push = (b: Uint8Array) => (chunks.push(b), (cursor += b.byteLength));
  const text = (s: string) => push(enc.encode(s));
  const obj = (id: number, body: () => void) => (
    (offsets[id] = cursor),
    text(`${id} 0 obj\n`),
    body(),
    text("\nendobj\n")
  );
  push(PDF_HDR);
  const total = 2 + pages.length * 3;
  obj(1, () => text("<< /Type /Catalog /Pages 2 0 R >>"));
  obj(2, () =>
    text(
      `<< /Type /Pages /Kids [${pages.map((_, i) => `${3 + i * 3} 0 R`).join(" ")}] /Count ${pages.length} >>`,
    ),
  );
  pages.forEach((p, i) => {
    const pid = 3 + i * 3,
      w = p.widthPt.toFixed(2),
      h = p.heightPt.toFixed(2);
    const stream = enc.encode(`q ${w} 0 0 ${h} 0 0 cm /Im0 Do Q\n`);
    obj(pid, () =>
      text(
        `<< /Type /Page /Parent 2 0 R /MediaBox [0 0 ${w} ${h}] /Resources << /XObject << /Im0 ${pid + 1} 0 R >> >> /Contents ${pid + 2} 0 R >>`,
      ),
    );
    obj(
      pid + 1,
      () => (
        text(
          `<< /Type /XObject /Subtype /Image /Width ${p.widthPx} /Height ${p.heightPx} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length ${p.jpegBytes.byteLength} >>\nstream\n`,
        ),
        push(p.jpegBytes),
        text("\nendstream")
      ),
    );
    obj(
      pid + 2,
      () => (
        text(`<< /Length ${stream.byteLength} >>\nstream\n`),
        push(stream),
        text("endstream")
      ),
    );
  });
  const xref = cursor;
  text(
    `xref\n0 ${total + 1}\n0000000000 65535 f \n` +
      offsets
        .slice(1)
        .map((o) => `${String(o).padStart(10, "0")} 00000 n \n`)
        .join(""),
  );
  text(
    `trailer\n<< /Size ${total + 1} /Root 1 0 R >>\nstartxref\n${xref}\n%%EOF\n`,
  );
  const out = new Uint8Array(cursor);
  let off = 0;
  for (const c of chunks) (out.set(c, off), (off += c.byteLength));
  return out;
}
const W = 794,
  H = 1123,
  SCALE = 2,
  MX = 42,
  CW = W - MX * 2;
const FONT = '"Inter",-apple-system,"PingFang SC","Microsoft YaHei",sans-serif';
export async function renderPortfolioPdf(
  report: PE.PortfolioExportReport,
  options: { pnlScheme?: "cn" | "intl" } = {},
): Promise<Uint8Array> {
  const { summary: s } = report,
    base = s.baseCurrency;
  const scheme =
    options.pnlScheme ??
    (document.documentElement.dataset.pnl === "intl" ? "intl" : "cn");
  const [up, down] =
    scheme === "intl" ? ["#2f7350", "#b4382f"] : ["#b4382f", "#2f7350"];
  const pnl = (v: string | null) =>
    !v || Number(v) === 0 ? "#16283b" : Number(v) > 0 ? up : down;
  const pages: { canvas: HTMLCanvasElement; ctx: CanvasRenderingContext2D }[] =
    [];
  let y = 42;
  const newPage = () => {
    const canvas = document.createElement("canvas");
    canvas.width = W * SCALE;
    canvas.height = H * SCALE;
    const c = canvas.getContext("2d");
    if (!c) throw new Error("浏览器不支持 Canvas 绘图，无法生成 PDF");
    c.scale(SCALE, SCALE);
    c.fillStyle = "#ffffff";
    c.fillRect(0, 0, W, H);
    c.textBaseline = "alphabetic";
    pages.push({ canvas, ctx: c });
    y = 42;
    return c;
  };
  let ctx = newPage();
  const ensure = (need: number) => {
    if (y + need > H - 54) ctx = newPage();
  };
  const txt = (
    str: string,
    x: number,
    yy: number,
    size: number,
    color: string,
    f = "",
    maxW?: number,
  ) => {
    ctx.font = `${f.includes("b") ? 600 : 400} ${size}px ${FONT}`;
    ctx.fillStyle = color;
    ctx.textAlign = f.includes("r") ? "right" : "left";
    let t = str;
    if (maxW && ctx.measureText(t).width > maxW) {
      while (t.length > 1 && ctx.measureText(t + "…").width > maxW)
        t = t.slice(0, -1);
      t += "…";
    }
    ctx.fillText(t, x, yy);
    ctx.textAlign = "left";
  };
  const rect = (
    x: number,
    yy: number,
    w: number,
    h: number,
    fill?: string,
    stroke?: string,
  ) => {
    if (fill) ((ctx.fillStyle = fill), ctx.fillRect(x, yy, w, h));
    if (stroke) ((ctx.strokeStyle = stroke), ctx.strokeRect(x, yy, w, h));
  };
  const drawTable = ({ barL, barR, cols, rows }: PE.ReportTable) => {
    const header = () => {
      rect(MX, y, CW, 24, "#eef3f9", "#dce4ee");
      txt(barL, MX + 8, y + 16, 11, "#16283b", "b");
      if (barR) txt(barR, MX + CW - 8, y + 16, 10, "#53667b", "r");
      y += 24;
      rect(MX, y, CW, 24, "#f4f7fb", "#dce4ee");
      for (let x = MX, i = 0; i < cols.length; x += cols[i][1], i++) {
        const [label, w, r] = cols[i];
        txt(
          label,
          r ? x + w - 6 : x + 6,
          y + 16,
          10,
          "#34475b",
          r ? "br" : "b",
          w - 10,
        );
      }
      y += 24;
    };
    ensure(80);
    header();
    for (const cells of rows) {
      const rh = cells.some((c) => c[1]) ? 32 : 24;
      if (y + rh > H - 54) ((ctx = newPage()), header());
      rect(MX, y, CW, rh, undefined, "#dce4ee");
      for (let x = MX, i = 0; i < cells.length; x += cols[i][1], i++) {
        const [, w, r] = cols[i],
          [t, sub, color] = cells[i],
          tx = r ? x + w - 6 : x + 6;
        txt(
          t,
          tx,
          y + (sub ? 13 : 16),
          10,
          color ?? "#16283b",
          `${i === 0 ? "b" : ""}${r ? "r" : ""}`,
          w - 10,
        );
        if (sub) txt(sub, tx, y + 26, 9, "#687a8d", r ? "r" : "", w - 10);
      }
      y += rh;
    }
    y += 10;
  };
  rect(MX, y, CW, 76, "#162d49");
  txt("mario · 个人资产清单", MX + 16, y + 28, 18, "#f5f8fd", "b");
  txt(
    `导出时间：${s.exportedAt} · 记账币种：${base} · 估值基准日：${s.valuationDate ?? "未对齐"}`,
    MX + 16,
    y + 50,
    10,
    "#b8cce6",
  );
  txt(`总资产（${base}）`, MX + CW - 16, y + 24, 10, "#b8cce6", "r");
  txt(
    PE.moneyDash(s.totalAssets, base),
    MX + CW - 16,
    y + 48,
    18,
    "#f5f8fd",
    "br",
  );
  if (s.liabilities != null)
    txt(
      `净资产 ${PE.moneyDash(s.netAssets, base)} · 已扣负债 ${formatMoney(s.liabilities, base)}`,
      MX + CW - 16,
      y + 66,
      9,
      "#b8cce6",
      "r",
    );
  y += 88;
  const kw = (CW - 24) / 4;
  [
    [
      "持仓市值",
      PE.moneyDash(s.investments.value.value, base),
      s.investmentPct ?? "—",
      "#16283b",
    ],
    [
      "现金与存款",
      PE.moneyDash(s.cash.value.value, base),
      s.cashPct ?? "—",
      "#16283b",
    ],
    [
      "浮动盈亏",
      PE.signedDash(s.investments.unrealized.value, base),
      `成本 ${PE.moneyDash(s.investments.cost.value, base)}`,
      pnl(s.investments.unrealized.value),
    ],
    [
      "已结算收益",
      PE.signedDash(s.investments.realized.value, base),
      `持仓 ${s.openHoldingCount} 项 · 存款 ${s.cashAccountCount} 户`,
      pnl(s.investments.realized.value),
    ],
  ].forEach(([label, val, sub, color], i) => {
    const kx = MX + i * (kw + 8);
    rect(kx, y, kw, 54, "#f4f7fb", "#dce4ee");
    txt(label, kx + 10, y + 16, 10, "#53667b");
    txt(val, kx + 10, y + 34, 13, color, "b", kw - 16);
    txt(sub, kx + 10, y + 47, 9, "#687a8d", "", kw - 16);
  });
  y += 66;
  if (report.issues.length) {
    const ih = 24 + report.issues.length * 15;
    ensure(ih + 10);
    rect(MX, y, CW, ih, "#fdf8ee", "#e6cfa3");
    txt(
      `待核对提醒（${report.issues.length} 项）`,
      MX + 10,
      y + 16,
      10,
      "#92651a",
      "b",
    );
    report.issues.forEach((it, idx) =>
      txt(
        `• ${it.target}：${it.message}`,
        MX + 10,
        y + 32 + idx * 15,
        9,
        "#92651a",
        "",
        CW - 20,
      ),
    );
    y += ih + 10;
  }
  for (const sec of PE.buildReportSections(report, pnl)) {
    ensure(46);
    y += 10;
    rect(MX, y, 3, 15, "#315bb1");
    txt(sec.heading, MX + 10, y + 12, 13, "#16283b", "b");
    y += 24;
    for (const t of sec.tables) drawTable(t);
  }
  if (report.fxRates.length) {
    ensure(28);
    txt(
      `汇率参考（至 ${base}）：${report.fxRates.map((f) => `${f.currency} = ${f.rate ?? "缺失"}${f.observedOn ? ` (${f.observedOn})` : ""}`).join(" ｜ ")}`,
      MX,
      y + 14,
      9,
      "#53667b",
      "",
      CW,
    );
  }
  const jpegs: PdfJpegPage[] = [];
  for (let i = 0; i < pages.length; i++) {
    const p = pages[i];
    p.ctx.font = `400 9px ${FONT}`;
    p.ctx.fillStyle = "#687a8d";
    p.ctx.textAlign = "right";
    p.ctx.fillText(`第 ${i + 1} / ${pages.length} 页`, W - MX, H - 22);
    const blob = await new Promise<Blob>((res, rej) =>
      p.canvas.toBlob(
        (b) => (b ? res(b) : rej(new Error("生成 PDF 页面失败"))),
        "image/jpeg",
        0.92,
      ),
    );
    const buf =
      typeof blob.arrayBuffer === "function"
        ? await blob.arrayBuffer()
        : await new Promise<ArrayBuffer>((res, rej) => {
            const r = new FileReader();
            r.onload = () => res(r.result as ArrayBuffer);
            r.onerror = () => rej(new Error("读取 PDF 页面失败"));
            r.readAsArrayBuffer(blob);
          });
    jpegs.push({
      widthPt: 595.28,
      heightPt: 841.89,
      widthPx: p.canvas.width,
      heightPx: p.canvas.height,
      jpegBytes: new Uint8Array(buf),
    });
  }
  return buildPdfFromJpegPages(jpegs);
}
