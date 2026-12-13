import type * as UserTypes from "../../types/user";
const DEC_RE = /^-?\d+(?:\.\d+)?$/;
const parseDec = (raw: string) => {
  const s = raw.trim();
  if (!DEC_RE.test(s))
    return { neg: false, whole: "0", frac: "", valid: false };
  const [whole, frac = ""] = s.replace(/^-/, "").split(".");
  return { neg: s.startsWith("-"), whole, frac, valid: true };
};
const fmtScaled = (val: bigint, scale: number) => {
  if (val === 0n) return "0";
  const neg = val < 0n,
    abs = (neg ? -val : val).toString().padStart(scale + 1, "0");
  if (!scale) return (neg ? "-" : "") + abs;
  const frac = abs.slice(-scale).replace(/0+$/, "");
  return (neg ? "-" : "") + abs.slice(0, -scale) + (frac ? "." + frac : "");
};
const toUnits = (p: ReturnType<typeof parseDec>, scale: number) => {
  const u =
    BigInt(p.whole) * 10n ** BigInt(scale) +
    BigInt(p.frac.padEnd(scale, "0") || "0");
  return p.neg ? -u : u;
};
export function sumDecimalStrings(values: string[]): string {
  const parts = values.map(parseDec);
  const scale = parts.reduce((m, p) => Math.max(m, p.frac.length), 0);
  return fmtScaled(
    parts.reduce((t, p) => t + toUnits(p, scale), 0n),
    scale,
  );
}
export function multiplyDecimalStrings(a: string, b: string): string {
  const l = parseDec(a),
    r = parseDec(b);
  if (!l.valid || !r.valid) return "0";
  return fmtScaled(
    (l.neg !== r.neg ? -1n : 1n) *
      BigInt(l.whole + l.frac) *
      BigInt(r.whole + r.frac),
    l.frac.length + r.frac.length,
  );
}
export const subtractDecimalStrings = (a: string, b: string) => {
  const l = parseDec(a),
    r = parseDec(b);
  if (!l.valid && !r.valid) return "0";
  const scale = Math.max(l.frac.length, r.frac.length);
  return fmtScaled(toUnits(l, scale) - toUnits(r, scale), scale);
};
export const isClosedHolding = (h: UserTypes.Holding, hasTrades: boolean) =>
  hasTrades && h.quantity === 0;
export const unrealizedProfit = (h: UserTypes.Holding, hasTrades: boolean) =>
  isClosedHolding(h, hasTrades)
    ? 0
    : h.costBasis > 0
      ? h.marketValue - h.costBasis
      : null;
export function mergeOptionAccounting(
  snapshot: UserTypes.Snapshot,
): Record<string, UserTypes.AccountingHolding> {
  const out: Record<string, UserTypes.AccountingHolding> = {
    ...(snapshot.accounting?.holdings ?? {}),
  };
  for (const [id, t] of Object.entries(snapshot.stockOptionTotals ?? {})) {
    const cur = out[id];
    if (!cur) continue;
    const prov = Object.entries(snapshot.optionContracts ?? {}).some(
      ([ch, c]) =>
        c.underlyingId === id &&
        ["provisional", "unconfirmed"].includes(
          snapshot.accounting?.holdings[ch]?.priceStatus ?? "",
        ),
    );
    out[id] = {
      ...cur,
      priceStatus: prov ? "provisional" : cur.priceStatus,
      marketValue: t.marketValue,
      costBasis: t.costBasis,
      unrealizedProfit: t.unrealizedProfit,
      settledProfit: t.settledProfit,
      usable: t.usable,
    };
  }
  return out;
}
const newestFirst = (a: UserTypes.HoldingTrade, b: UserTypes.HoldingTrade) =>
  b.occurredOn.localeCompare(a.occurredOn) ||
  b.sequence - a.sequence ||
  b.createdAt.localeCompare(a.createdAt);
export function sortInvestmentHoldings(
  holdings: UserTypes.Holding[],
  snapshot: Pick<
    UserTypes.Snapshot,
    | "profile"
    | "holdingTradeSummaries"
    | "holdingTrades"
    | "stockOptionTotals"
    | "accounting"
  >,
  order:
    "value-desc" | "value-asc" | "pnl-desc" | "pnl-asc" | "name" = "value-desc",
) {
  const last = new Map<string, UserTypes.HoldingTrade>();
  for (const t of snapshot.holdingTrades ?? []) {
    const prev = last.get(t.holdingId);
    if (!prev || newestFirst(t, prev) < 0) last.set(t.holdingId, t);
  }
  const valBase = (h: UserTypes.Holding) => {
    const mv = Number(
      snapshot.stockOptionTotals?.[h.id]?.marketValue ?? h.marketValue,
    );
    if (h.currency === snapshot.profile.baseCurrency) return mv;
    return h.fxRateToBase != null &&
      Number.isFinite(h.fxRateToBase) &&
      h.fxRateToBase > 0
      ? mv * h.fxRateToBase
      : null;
  };
  const closed = (h: UserTypes.Holding) =>
    isClosedHolding(
      h,
      Boolean(
        snapshot.holdingTradeSummaries?.[h.id] ||
        snapshot.stockOptionTotals?.[h.id],
      ) && !snapshot.stockOptionTotals?.[h.id]?.openContracts,
    );
  const cmpNull = (a: number | null, b: number | null, asc: boolean) =>
    a == null || b == null
      ? a == null
        ? b == null
          ? 0
          : 1
        : -1
      : asc
        ? a - b
        : b - a;
  return [...holdings].sort((a, b) => {
    const ac = closed(a),
      bc = closed(b);
    if (ac !== bc) return ac ? 1 : -1;
    if (order === "name") return a.name.localeCompare(b.name, "zh-CN");
    if (ac) {
      const at = last.get(a.id),
        bt = last.get(b.id);
      return at && bt ? newestFirst(at, bt) : at ? -1 : bt ? 1 : 0;
    }
    if (order === "pnl-desc" || order === "pnl-asc") {
      const pnl = (h: UserTypes.Holding) => {
        const v =
          snapshot.stockOptionTotals?.[h.id]?.unrealizedProfit ??
          snapshot.accounting?.holdings[h.id]?.unrealizedProfit;
        return v == null ? null : Number(v);
      };
      return cmpNull(pnl(a), pnl(b), order === "pnl-asc");
    }
    return cmpNull(valBase(a), valBase(b), order === "value-asc");
  });
}
