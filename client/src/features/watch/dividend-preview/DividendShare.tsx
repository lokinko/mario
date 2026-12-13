import { Button, Callout, Drawer, Input } from "../../../components/ui";
import { Download, Share2 } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import type { DividendCard } from "./card";
import { createDividendPoster } from "./poster";
import { dividendShareUrl } from "./route";
const QR_META: [number, number, number[]][] = [
  [19, 7, []],
  [34, 10, [6, 18]],
  [55, 15, [6, 22]],
  [80, 20, [6, 26]],
  [108, 26, [6, 30]],
  [136, 18, [6, 34]],
];
const gf = (a: number, b: number) => {
  let r = 0;
  for (let i = 0; i < 8; i++, b >>= 1) {
    if (b & 1) r ^= a;
    a = (a << 1) ^ (a & 0x80 ? 0x11d : 0);
  }
  return r;
};
function encodeQr(text: string): boolean[][] {
  const bytes = [...new TextEncoder().encode(text)],
    ver = QR_META.findIndex(([c]) => bytes.length + 2 <= c) + 1 || 6;
  const [cap, ec, align] = QR_META[ver - 1],
    blocks = ver === 6 ? 2 : 1,
    sz = ver * 4 + 17,
    len = Math.min(bytes.length, cap - 2),
    cw: number[] = [];
  let buf = (4 << 8) | len,
    bLen = 12;
  const emit = (v: number, n: number) => {
    buf = (buf << n) | v;
    for (bLen += n; bLen >= 8; bLen -= 8) cw.push((buf >> (bLen - 8)) & 255);
  };
  for (let i = 0; i < len; i++) emit(bytes[i], 8);
  emit(0, Math.min(4, cap * 8 - cw.length * 8 - bLen));
  if (bLen) emit(0, 8 - bLen);
  for (let p = 0; cw.length < cap; p++) cw.push(p % 2 ? 0x11 : 0xec);
  let gen = [1];
  for (let i = 0, pow = 1; i < ec; i++, pow = gf(pow, 2))
    gen = gen.reduce(
      (n, g, j) => ((n[j] ^= g), (n[j + 1] ^= gf(g, pow)), n),
      Array(gen.length + 1).fill(0),
    );
  const per = cap / blocks,
    ds = Array.from({ length: blocks }, (_, i) =>
      cw.slice(i * per, (i + 1) * per),
    ),
    es = ds.map((d) => {
      const rem = Array(ec).fill(0);
      for (const b of d) {
        const f = b ^ rem.shift()!;
        rem.push(0);
        for (let j = 0; j < ec; j++) rem[j] ^= gf(gen[j + 1], f);
      }
      return rem;
    });
  const stream = [
      ...Array.from({ length: per }, (_, i) => ds.map((b) => b[i])).flat(),
      ...Array.from({ length: ec }, (_, i) => es.map((b) => b[i])).flat(),
    ],
    mat = Array.from({ length: sz }, () => Array<boolean>(sz).fill(false)),
    res = Array.from({ length: sz }, () => Array<boolean>(sz).fill(false)),
    set = (r: number, c: number, v: boolean) => {
      if (r >= 0 && c >= 0 && r < sz && c < sz)
        ((mat[r][c] = v), (res[r][c] = true));
    };
  for (const [r0, c0] of [
    [0, 0],
    [0, sz - 7],
    [sz - 7, 0],
  ])
    for (let dr = -1; dr <= 7; dr++)
      for (let dc = -1; dc <= 7; dc++) {
        const m = Math.max(Math.abs(dr - 3), Math.abs(dc - 3));
        set(r0 + dr, c0 + dc, m <= 1 || m === 3);
      }
  for (let i = 8; i < sz - 8; i++) (set(6, i, !(i % 2)), set(i, 6, !(i % 2)));
  for (const r of align)
    for (const c of align)
      if (!res[r][c])
        for (let dr = -2; dr <= 2; dr++)
          for (let dc = -2; dc <= 2; dc++)
            set(r + dr, c + dc, Math.max(Math.abs(dr), Math.abs(dc)) !== 1);
  for (let i = 0; i < 15; i++) {
    const b = Boolean((0x77c4 >> i) & 1);
    set(i < 6 ? i : i < 8 ? i + 1 : sz - 15 + i, 8, b);
    set(8, i < 8 ? sz - 1 - i : i === 8 ? 7 : 14 - i, b);
  }
  set(sz - 8, 8, true);
  for (let col = sz - 1, bi = 0; col > 0; col -= 2) {
    if (col === 6) col--;
    const up = ((sz - 1 - col) >> 1) % 2 === 0;
    for (let s = 0; s < sz; s++)
      for (let dc = 0, r = up ? sz - 1 - s : s; dc < 2; dc++) {
        const c = col - dc;
        if (res[r][c]) continue;
        const b =
          bi < stream.length * 8 &&
          Boolean((stream[bi >> 3] >> (7 - (bi & 7))) & 1);
        mat[r][c] = (r + c) % 2 === 0 ? !b : b;
        bi++;
      }
  }
  return mat;
}
function QRCode(p: {
  value: string;
  size?: number;
  color?: string;
  bgColor?: string;
  marginSize?: number;
  "aria-label"?: string;
}) {
  const {
    value,
    size = 160,
    color = "#000000",
    bgColor = "#ffffff",
    marginSize = 4,
  } = p;
  const ref = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const ctx = ref.current?.getContext("2d");
    if (!ctx) return;
    const mat = encodeQr(value),
      cell = size / (mat.length + marginSize * 2);
    ctx.fillStyle = bgColor;
    ctx.fillRect(0, 0, size, size);
    ctx.fillStyle = color;
    mat.forEach((row, r) =>
      row.forEach(
        (on, c) =>
          on &&
          ctx.fillRect(
            Math.floor((c + marginSize) * cell),
            Math.floor((r + marginSize) * cell),
            Math.ceil(cell),
            Math.ceil(cell),
          ),
      ),
    );
  }, [value, size, color, bgColor, marginSize]);
  return (
    <canvas ref={ref} width={size} height={size} aria-label={p["aria-label"]} />
  );
}
export function DividendShare({
  card,
  onDismiss,
}: {
  card: DividendCard;
  onDismiss: () => void;
}) {
  const qr = useRef<HTMLDivElement>(null);
  const posterUrl = useRef<string | undefined>(undefined);
  const [includeQr, setIncludeQr] = useState(false);
  const [poster, setPoster] = useState<{
    file: File;
    href: string;
    includeQr: boolean;
  }>();
  const [message, setMessage] = useState("");
  const url = dividendShareUrl(card.symbol);
  useEffect(
    () => () => {
      if (posterUrl.current) URL.revokeObjectURL(posterUrl.current);
    },
    [],
  );
  useEffect(() => {
    let active = true;
    const frame = window.requestAnimationFrame(async () => {
      try {
        let code: HTMLCanvasElement | undefined;
        if (includeQr) {
          code = qr.current?.querySelector("canvas") ?? undefined;
          if (!code) throw new Error("QR unavailable");
        }
        const blob = await createDividendPoster(card, code);
        if (!active) return;
        const file = new File([blob], `mario-${card.symbol}.png`, {
          type: "image/png",
        });
        const href = URL.createObjectURL(file);
        const previous = posterUrl.current;
        posterUrl.current = href;
        setMessage("");
        setPoster({ file, href, includeQr });
        if (previous) URL.revokeObjectURL(previous);
      } catch {
        if (active) setMessage("图片生成失败，可以复制下方链接分享。");
      }
    });
    return () => {
      active = false;
      window.cancelAnimationFrame(frame);
    };
  }, [card, includeQr]);
  const files = poster ? [poster.file] : [];
  const canShare = !!(
    poster &&
    typeof navigator.share === "function" &&
    navigator.canShare?.({ files })
  );
  const headings = card.sections.map(({ title }) => title).join("、");
  return (
    <Drawer title={`分享 ${card.name} 的分红卡`} onClose={onDismiss}>
      {includeQr && (
        <div ref={qr} className="dividend-share-qr" hidden={!!poster}>
          <QRCode
            value={url}
            size={256}
            color="#172c47"
            bgColor="#ffffff"
            marginSize={4}
            aria-label="扫码打开分红详情"
          />
        </div>
      )}
      {poster && (
        <div
          className="dividend-share-preview"
          role="region"
          aria-label="长图预览"
          tabIndex={0}
        >
          <img
            className="dividend-share-image"
            src={poster.href}
            alt={
              poster.includeQr
                ? `${card.name} 红利长图，含${headings}和详情二维码。`
                : `${card.name} 红利长图，含${headings}。`
            }
          />
        </div>
      )}
      <label className="dividend-share-toggle" data-presentation="true">
        <input
          type="checkbox"
          checked={includeQr}
          onChange={(event) => setIncludeQr(event.target.checked)}
        />
        导出时附带二维码
      </label>
      <div className="dividend-share-options">
        {canShare && (
          <Button
            type="primary"
            icon={<Share2 size={16} aria-hidden="true" />}
            onClick={async () => {
              try {
                await navigator.share({
                  files,
                  title: `${card.name}分红观察`,
                });
              } catch (error) {
                if (!(error instanceof Error && error.name === "AbortError"))
                  setMessage("系统分享暂不可用，可以保存图片后转发。");
              }
            }}
          >
            分享图片
          </Button>
        )}
        {poster && (
          <Button
            href={poster.href}
            download={poster.file.name}
            icon={<Download size={16} aria-hidden="true" />}
          >
            保存图片
          </Button>
        )}
      </div>
      <label className="dividend-share-url">
        卡片链接
        <Input
          readOnly
          value={url}
          onFocus={(event) => event.currentTarget.select()}
        />
      </label>
      {message && <Callout tone="warning">{message}</Callout>}
    </Drawer>
  );
}
