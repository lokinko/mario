import { useState } from "react";
import { Download, LoaderCircle, Upload } from "lucide-react";
import { Act, Callout, Drawer, Sel } from "../../components/ui";
import * as Acc from "../../api/account";
import type { SyncState } from "../../lib/autoSync";
import { localDateValue } from "../../lib/dates";
import { saveTextDownload } from "../../lib/download";
import { serviceUrlStorageKey } from "../../lib/service";
import { useRequestGuard } from "../../lib/useRequestGuard";
import { AccountSettings, ServerAddress } from "./WebAccess";
export function ServerData({
  flash,
  onRestore,
  autoState,
  onRetryAuto,
}: {
  flash: (s: string) => void;
  onRestore: () => void | Promise<void>;
  autoState: SyncState;
  onRetryAuto: () => void;
}) {
  const [op, setOp] = useState<"export" | "import" | null>(null),
    busy = op !== null,
    [error, setError] = useState(""),
    [replace, setReplace] = useState(false),
    requests = useRequestGuard(),
    [pending, setPending] = useState<{
      data: unknown;
      replace: boolean;
    } | null>(null),
    [selectedAccount, setSelectedAccount] = useState(""),
    [backupConfirmed, setBackupConfirmed] = useState(false),
    [hasCustomServer] = useState(() =>
      Boolean(localStorage.getItem(serviceUrlStorageKey())),
    );
  const source = pending ? describeImport(pending.data) : null,
    selectedSource = source?.accounts.find((a) => a.id === selectedAccount),
    ready = !source || !!selectedSource;
  const runOp = async (
    kind: "export" | "import",
    fn: (cur: () => boolean) => Promise<void>,
    onFinally?: () => void,
  ) => {
    const cur = kind === "import" ? requests.begin() : () => true;
    setOp(kind);
    setError("");
    try {
      await fn(cur);
    } catch (e) {
      if (cur()) setError(String(e));
    } finally {
      if (cur()) setOp(null);
      onFinally?.();
    }
  };
  const confirmImport = () => {
    if (!pending || busy || !ready || (pending.replace && !backupConfirmed))
      return;
    const data = source?.hasAccounts
      ? { ...(pending.data as object), selectedAccountId: selectedAccount }
      : pending.data;
    return runOp("import", async (cur) => {
      if (pending.replace) {
        const backup = await Acc.prepareDataReplacement();
        if (!cur()) return;
        await saveTextDownload(
          `mario-before-import-${new Date().toISOString().replace(/[:.]/g, "-")}.json`,
          JSON.stringify(backup.data),
          "application/json",
        );
        if (!cur()) return;
        await backup.replace(data);
      } else await Acc.importData(data);
      if (!cur()) return;
      await onRestore();
      if (cur()) {
        setPending(null);
        flash(
          pending.replace ? "数据已覆盖导入，覆盖前备份已下载" : "数据已导入",
        );
      }
    });
  };
  const chooseFile = (input: HTMLInputElement) => {
    const file = input.files?.[0];
    if (!file) return;
    return runOp(
      "import",
      async (cur) => {
        if (file.size > 64 * 1024 * 1024) throw new Error("文件超过 64 MB");
        const data = JSON.parse(await file.text());
        if (!cur()) return;
        const desc = describeImport(data);
        setSelectedAccount(
          desc?.accounts.length === 1 ? desc.accounts[0].id : "",
        );
        setPending({ data, replace });
        setBackupConfirmed(false);
      },
      () => {
        input.value = "";
      },
    );
  };
  const exportBackup = () =>
    runOp("export", async () => {
      const data = await Acc.exportData();
      await saveTextDownload(
        `mario-data-${localDateValue(new Date())}.json`,
        JSON.stringify(data),
        "application/json",
      );
    });
  return (
    <div className="account-data" id="account-settings">
      <AccountSettings />
      {["offline", "attention", "paused"].includes(autoState.phase) && (
        <Callout
          tone="warning"
          action={
            <Act c="text-button" d={busy} on={onRetryAuto}>
              重试同步
            </Act>
          }
        >
          {autoState.message}
        </Callout>
      )}
      <section className="panel data-transfer" aria-label="备份与导入">
        <div className="data-transfer-row">
          <h3>
            <Download size={16} />
            导出备份
          </h3>
          <Act c="secondary" d={busy} on={() => void exportBackup()}>
            {op === "export" ? (
              <LoaderCircle size={16} className="spin" />
            ) : (
              <Download size={16} />
            )}
            {op === "export" ? "导出中…" : "导出我的数据"}
          </Act>
        </div>
        <div className="data-transfer-row data-import">
          <h3>
            <Upload size={16} />
            导入数据
          </h3>
          <div className="data-import-body">
            <div className="data-import-controls">
              <div
                className="data-import-mode"
                role="radiogroup"
                aria-label="导入方式"
                data-presentation="true"
              >
                {(
                  [
                    [false, "导入到空账号"],
                    [true, "覆盖当前账号"],
                  ] as const
                ).map(([r, label]) => (
                  <label
                    key={label}
                    className={replace === r ? "selected" : ""}
                  >
                    <input
                      type="radio"
                      name="data-import-mode"
                      checked={replace === r}
                      disabled={busy}
                      onChange={() => setReplace(r)}
                    />
                    {label}
                  </label>
                ))}
              </div>
              <div className="data-import-actions">
                <label
                  className={`secondary file-import-button ${busy ? "disabled" : ""}`}
                >
                  {op === "import" ? (
                    <LoaderCircle size={16} className="spin" />
                  ) : (
                    <Upload size={16} />
                  )}
                  {op === "import" ? "导入中…" : "选择 JSON 文件"}
                  <input
                    type="file"
                    accept="application/json,.json"
                    disabled={busy}
                    onChange={(e) => void chooseFile(e.currentTarget)}
                  />
                </label>
              </div>
            </div>
            {replace && (
              <Callout tone="warning">
                将替换当前账号的全部业务数据，不做合并；覆盖前会自动下载当前数据的备份。
              </Callout>
            )}
          </div>
        </div>
      </section>
      <details
        className="panel server-address-details"
        open={hasCustomServer || undefined}
      >
        <summary>高级：自定义服务器地址</summary>
        <div className="server-address-details-body">
          <ServerAddress />
        </div>
      </details>
      {pending && (
        <Drawer
          title={pending.replace ? "确认覆盖当前账号数据" : "确认导入数据"}
          busy={busy}
          onClose={() => (setPending(null), setError(""))}
        >
          <Callout tone={pending.replace ? "warning" : "info"}>
            {pending.replace
              ? "将替换当前账号的全部业务数据（不做合并），覆盖前会自动下载当前备份；失败会整体回滚。"
              : "将此文件导入当前空账号，失败会整体回滚。"}
          </Callout>
          {source && (
            <>
              <label data-presentation="true">
                <span>来源账户</span>
                <Sel
                  label="来源账户"
                  v={selectedAccount}
                  d={busy}
                  on={setSelectedAccount}
                >
                  <option value="" disabled>
                    请选择账户
                  </option>
                  {source.accounts.map((a) => (
                    <option key={a.id} value={a.id}>
                      {a.name}
                    </option>
                  ))}
                </Sel>
              </label>
              {selectedSource && (
                <p role="status">
                  将导入 {selectedSource.stocks} 只自选证券、
                  {selectedSource.transactions} 条交易记录（成本按交易重算）。
                </p>
              )}
            </>
          )}
          {pending.replace && (
            <label className="data-replacement-option" data-presentation="true">
              <input
                type="checkbox"
                checked={backupConfirmed}
                disabled={busy}
                onChange={(e) => setBackupConfirmed(e.target.checked)}
              />
              我确认覆盖当前账号的全部业务数据（覆盖前将自动下载备份）
            </label>
          )}
          {error && <Callout tone="danger">{error}</Callout>}
          <div className="form-actions">
            <Act c="secondary" d={busy} on={() => setPending(null)}>
              取消
            </Act>
            <Act
              c={`primary${pending.replace ? " danger" : ""}`}
              d={busy || !ready || (pending.replace && !backupConfirmed)}
              on={() => void confirmImport()}
            >
              {busy ? "导入中…" : pending.replace ? "确认覆盖导入" : "确认导入"}
            </Act>
          </div>
        </Drawer>
      )}
      {error && !pending && <Callout tone="danger">{error}</Callout>}
    </div>
  );
}
function describeImport(data: unknown) {
  if (!data || typeof data !== "object" || !("version" in data)) return null;
  const root = data as {
    version?: unknown;
    data?: { accounts?: unknown; watchlist?: unknown };
  };
  if (!/^[12](\.|$)/.test(String(root.version)) || !root.data)
    throw new Error("仅支持 version 为 1.x 或 2.x 的自选 JSON");
  const hasAccounts = root.data.accounts !== undefined;
  const accounts = hasAccounts
    ? root.data.accounts
    : [{ id: "default", name: "导入账户", watchlist: root.data.watchlist }];
  if (!Array.isArray(accounts) || !accounts.length)
    throw new Error("JSON 缺少账户或自选列表");
  const ids = new Set<string>();
  return {
    hasAccounts,
    accounts: accounts.map((a) => {
      if (
        !a ||
        typeof a !== "object" ||
        typeof a.id !== "string" ||
        !a.id.trim() ||
        ids.has(a.id) ||
        typeof a.name !== "string" ||
        !Array.isArray(a.watchlist)
      )
        throw new Error("来源账户格式无效或编号重复");
      ids.add(a.id);
      return {
        id: a.id,
        name: a.name,
        stocks: a.watchlist.length,
        transactions: a.watchlist.reduce(
          (sum: number, s: { transactions?: unknown }) =>
            sum + (Array.isArray(s?.transactions) ? s.transactions.length : 0),
          0,
        ),
      };
    }),
  };
}
