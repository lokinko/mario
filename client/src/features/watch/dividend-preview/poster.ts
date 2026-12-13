import type { DividendCard } from "./card";
const ink = "#172c47",
  muted = "#506581",
  left = 60,
  right = 900;
const blocks = {
  outlook: { fill: "#f5ecd9", edge: "rgba(146, 101, 26, 0.16)" },
  drivers: { fill: "#e6ecf0", edge: "rgba(61, 95, 120, 0.16)" },
  performance: { fill: "#e5eee6", edge: "rgba(59, 107, 77, 0.16)" },
};
export function wrapPosterText(value: string, fits: (line: string) => boolean) {
  const lines: string[] = [];
  let line = "";
  for (const token of value.match(/[A-Za-z0-9.+-]+|./gu) ?? []) {
    if (line && !fits(line + token) && !/^[，。；、？！）]$/.test(token)) {
      lines.push(line.trimEnd());
      line = token.trimStart();
    } else line += token;
  }
  if (line) lines.push(line.trimEnd());
  return lines;
}
export function createDividendPoster(
  card: DividendCard,
  qr?: HTMLCanvasElement,
): Promise<Blob> {
  const canvas = document.createElement("canvas"),
    ctx = canvas.getContext("2d");
  if (!ctx) return Promise.reject(new Error("Canvas unavailable"));
  const font =
    getComputedStyle(document.documentElement)
      .getPropertyValue("--font-sans")
      .trim() || "system-ui, sans-serif";
  const { name, symbol, sections } = card,
    [
      headingSize,
      bodySize,
      lineHeight,
      blockGap,
      blockPadding,
      headerTop,
      qrSize,
    ] = [28, 26, 50, 24, 32, 36, 128],
    [blockLeft, blockWidth, qrLeft, qrTop] = [
      left - 20,
      right - left + 40,
      right - qrSize,
      headerTop + 20,
    ],
    qrCaption = qrTop + qrSize + 26,
    headerBottom = qrCaption + 18;
  let nextTop = headerBottom + blockGap;
  ctx.font = `400 ${bodySize}px ${font}`;
  const layout = sections.map((section) => {
    const lines = wrapPosterText(
        section.text,
        (l) => ctx.measureText(l).width <= right - left - bodySize,
      ),
      top = nextTop,
      heading = top + blockPadding + headingSize,
      body = heading + lineHeight;
    let last = body + (lines.length - 1) * lineHeight,
      metrics;
    if (section.kind === "performance") {
      const label = last + 60,
        value = label + 40,
        note = value + 30;
      metrics = { items: section.metrics, label, value, note };
      last = section.metrics.some(({ date }) => date) ? note + 29 : note;
    }
    const bottom = last + blockPadding - 4;
    nextTop = bottom + blockGap;
    return { ...section, lines, top, bottom, heading, body, metrics };
  });
  canvas.width = 960;
  canvas.height = nextTop - blockGap + headerTop;
  ctx.textBaseline = "alphabetic";
  const text = (
    v: string,
    x: number,
    y: number,
    size: number,
    color = ink,
    weight = 400,
  ) => {
    ctx.fillStyle = color;
    ctx.font = `${weight} ${size}px ${font}`;
    ctx.fillText(v, x, y);
  };
  ctx.fillStyle = "#ffffff";
  ctx.fillRect(0, 0, canvas.width, canvas.height);
  ctx.fillStyle = "#f6e7de";
  ctx.beginPath();
  ctx.roundRect(blockLeft, headerTop, blockWidth, headerBottom - headerTop, 20);
  ctx.fill();
  const hdr = "#743f2f";
  text("mario  红利观察", left, headerTop + 58, 24, hdr, 500);
  text(name, left, headerTop + 118, 36, ink, 600);
  text(`A 股 ${symbol}`, left, headerTop + 162, 24, hdr);
  if (qr) {
    ctx.imageSmoothingEnabled = false;
    ctx.drawImage(qr, qrLeft, qrTop, qrSize, qrSize);
    ctx.textAlign = "center";
    text("扫码查看详情", qrLeft + qrSize / 2, qrCaption, 18, hdr);
    ctx.textAlign = "left";
  }
  for (const s of layout) {
    const { fill, edge } = blocks[s.kind];
    ctx.beginPath();
    ctx.roundRect(blockLeft, s.top, blockWidth, s.bottom - s.top, 20);
    ctx.fillStyle = fill;
    ctx.fill();
    ctx.strokeStyle = edge;
    ctx.lineWidth = 2;
    ctx.stroke();
    text(s.title, left, s.heading, headingSize, ink, 600);
    s.lines.forEach((l, i) =>
      text(l, left, s.body + lineHeight * i, bodySize, ink),
    );
    if (!s.metrics) continue;
    const { items, label, value, note } = s.metrics,
      w = (right - left) / items.length;
    items.forEach((m, i) => {
      const x = left + i * w;
      text(m.label, x, label, 20, muted);
      text(m.value, x, value, 30, ink, 600);
      text(m.note, x, note, 20, muted);
      if (m.date)
        text(`${m.date.label} ${m.date.value}`, x, note + 29, 20, muted);
    });
  }
  return new Promise((res, rej) =>
    canvas.toBlob(
      (b) => (b ? res(b) : rej(new Error("PNG export failed"))),
      "image/png",
    ),
  );
}
