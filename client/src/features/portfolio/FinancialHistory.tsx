import { useEffect, useState } from "react";
import * as PortfolioApi from "../../api/portfolio";
import { Act } from "../../components/ui";
import type { Holding, Snapshot } from "../../types/user";
export function FinancialHistory(p: {
  holding: Holding;
  snapshot: Snapshot;
  onUpdate: (snapshot: Snapshot) => void;
  declaring: boolean;
  onDeclareDone: () => void;
}) {
  const { holding, snapshot, onUpdate, declaring, onDeclareDone } = p;
  const [history, setHistory] = useState<Awaited<
      ReturnType<typeof PortfolioApi.getFinancialHistory>
    > | null>(null),
    [reason, setReason] = useState(""),
    [error, setError] = useState(""),
    [busy, setBusy] = useState(false),
    [split, setSplit] = useState({
      effectiveOn: "",
      numerator: "",
      denominator: "",
    }),
    [requestId, setRequestId] = useState(() => crypto.randomUUID());
  useEffect(() => {
    let active = true;
    PortfolioApi.getFinancialHistory(holding.id)
      .then((d) => active && setHistory(d))
      .catch((e) => active && setError(String(e)));
    return () => {
      active = false;
    };
  }, [holding.id, snapshot.updatedAt]);
  const rev = snapshot.holdingRevisions?.[holding.id] ?? "";
  const exec = async (fn: () => Promise<Snapshot>, after?: () => void) => {
    setBusy(true);
    setError("");
    try {
      onUpdate(await fn());
      after?.();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };
  const actions = (snapshot.corporateActions ?? []).filter(
      (a) => a.holdingId === holding.id,
    ),
    pending = actions.filter((a) => !a.applied && !a.dismissed),
    applied = actions.filter((a) => a.applied),
    needsReview = snapshot.valuationStatus.issues.some(
      (i) =>
        i.holdingIds.includes(holding.id) &&
        ["quarantinedTrades", "pendingCorporateAction"].includes(i.code),
    );
  if (
    !needsReview &&
    !declaring &&
    !error &&
    !pending.length &&
    !applied.length &&
    !history?.quarantine
  )
    return null;
  const actBtn = (id: string, label: string, mode?: "reject" | "revert") => (
    <Act
      d={busy || !reason.trim()}
      on={() =>
        void exec(() =>
          PortfolioApi.confirmCorporateAction(id, rev, reason, mode),
        )
      }
    >
      {label}
    </Act>
  );
  return (
    <section
      className="investment-help financial-history"
      aria-label="数据核对"
    >
      {error && <p role="alert">{error}</p>}
      {pending.map((a) => (
        <section key={a.id}>
          <p>
            拆合股比例：{a.split.effectiveOn}，每 {a.split.denominator} 股变为{" "}
            {a.split.numerator} 股。
          </p>
          {a.sourceUrl && (
            <a href={a.sourceUrl} target="_blank" rel="noopener noreferrer">
              核对行情来源
            </a>
          )}
          <label>
            核对依据
            <input value={reason} onChange={(e) => setReason(e.target.value)} />
          </label>
          {actBtn(a.id, "确认比例并重建持仓")}
          {actBtn(a.id, "来源有误，否决此记录", "reject")}
          <p>
            总成本与现金保持不变，原始成交不改写；确认后请重新刷新行情。零碎股与现金替代分配需另行核对。
          </p>
        </section>
      ))}
      {applied.map((a) => (
        <section key={a.id}>
          <p>
            已确认公司行动：{a.split.effectiveOn} · {a.split.denominator} 股变为{" "}
            {a.split.numerator} 股
          </p>
          <label>
            撤回依据
            <input value={reason} onChange={(e) => setReason(e.target.value)} />
          </label>
          {actBtn(a.id, "撤回此调整并重建", "revert")}
        </section>
      ))}
      {declaring && (
        <form aria-label="登记拆合股" onSubmit={(e) => e.preventDefault()}>
          <p>
            适用于未上市证券或行情缺少公司行动。原始成交保留，补充后仍需单独核对确认。零碎股现金分配须按实际单据处理。
          </p>
          <fieldset disabled={busy}>
            {(
              [
                ["effectiveOn", "生效日期", "date"],
                ["denominator", "原股数", "decimal"],
                ["numerator", "新股数", "decimal"],
              ] as const
            ).map(([k, label, mode]) => (
              <label key={k}>
                {label}
                <input
                  type={mode === "date" ? "date" : "text"}
                  inputMode={mode === "decimal" ? "decimal" : undefined}
                  value={split[k]}
                  onChange={(e) =>
                    setSplit((s) => ({ ...s, [k]: e.target.value }))
                  }
                />
              </label>
            ))}
            <label>
              券商通知与核对依据
              <input
                value={reason}
                onChange={(e) => setReason(e.target.value)}
              />
            </label>
            <Act
              d={
                !split.effectiveOn ||
                !split.numerator ||
                !split.denominator ||
                !reason.trim()
              }
              on={() =>
                void exec(
                  () =>
                    PortfolioApi.declareCorporateAction(holding.id, {
                      requestId,
                      expectedRevision: rev,
                      split,
                      reason,
                    }),
                  () => {
                    setRequestId(crypto.randomUUID());
                    onDeclareDone();
                  },
                )
              }
            >
              登记待核对公司行动
            </Act>
            <Act on={onDeclareDone}>取消</Act>
          </fieldset>
        </form>
      )}
      {history?.quarantine && (
        <section>
          <p role="alert">
            {history.quarantine.reason}
            。当前余额和原始记录均已保留。请导出备份或核对原始成交后通过数据接口修复。
          </p>
          <details>
            <summary>查看隔离原文</summary>
            <pre>{history.quarantine.payload}</pre>
          </details>
        </section>
      )}
    </section>
  );
}
