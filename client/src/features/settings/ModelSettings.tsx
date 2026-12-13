import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import * as I from "lucide-react";
import {
  Act,
  Badge,
  Callout,
  PageHeader,
  Sel,
  Tabs,
} from "../../components/ui";
import * as S from "../../api/settings";
import { serviceUrl } from "../../lib/service";
import type { ModelConfig, ModelProviderKind } from "../../types/ai";
import { AntigravityModelSelect } from "./AntigravityModelSelect";
const PROVIDERS = [
  [
    "openai-chat",
    "OpenAI 兼容 · Chat Completions",
    "https://api.openai.com/v1",
  ],
  ["openai-responses", "OpenAI Responses", "https://api.openai.com/v1"],
  ["anthropic", "Anthropic Messages", "https://api.anthropic.com/v1"],
  ["codex-bridge", "本机 ChatGPT 官方授权（OAuth）", "codex://bridge"],
  ["antigravity", "Antigravity 原生模型（免 API Key）", "antigravity://local"],
] as const;
const USAGE_URL = "https://chatgpt.com/settings/usage";
const blankStatus = (paired: boolean): S.CodexBridgeStatus => ({
  paired,
  online: false,
  model: null,
  mode: null,
  accountLabel: null,
  authRequired: false,
});
function launchCmd() {
  const api = new URL(serviceUrl(), window.location.origin);
  const ok =
    api.protocol === "https:" ||
    (api.protocol === "http:" &&
      ["localhost", "127.0.0.1", "[::1]"].includes(api.hostname));
  return ok && /^[\w.:/~[\]-]+$/.test(api.href)
    ? `npm run chatgpt:bridge -- --api-url "${api.href}"`
    : null;
}
function statusMeta(err: boolean, st: S.CodexBridgeStatus | null) {
  if (err)
    return [
      "warning",
      "状态不可用",
      "无法读取连接状态，请确认服务已部署新版并检查网络。",
    ] as const;
  if (!st) return ["neutral", "检查中", "正在检查连接状态…"] as const;
  if (st.online)
    return st.authRequired
      ? ([
          "warning",
          "待登录 ChatGPT",
          "本机桥接已连接 · 请点击下方按钮跳转 ChatGPT 完成 OAuth 授权",
        ] as const)
      : ([
          "success",
          st.mode === "chatgpt" ? "ChatGPT 官方授权" : "本机在线",
          `本机在线 · 默认模型 ${st.model}`,
        ] as const);
  return st.paired
    ? (["warning", "等待连接", "等待本机连接"] as const)
    : (["neutral", "未配对", "尚未配对或配对已过期"] as const);
}
function ServerModelSelect(p: {
  value: string;
  onChange: (v: string) => void;
  defaultModel: string;
  disabled: boolean;
}) {
  const [cat, setCat] = useState<S.ServerModelCatalog | null>(null),
    [loading, setLoading] = useState(true),
    [error, setError] = useState(""),
    [attempt, setAttempt] = useState(0);
  useEffect(() => {
    let active = true;
    setLoading(true);
    setError("");
    S.getServerModels()
      .then((n) => active && setCat(n))
      .catch(
        () =>
          active &&
          setError("模型目录暂时无法读取，当前选择仍保留。请稍后重新获取。"),
      )
      .finally(() => active && setLoading(false));
    return () => {
      active = false;
    };
  }, [attempt]);
  const preferred = cat?.defaultModel ?? p.defaultModel;
  const models = [
    ...new Set([preferred, p.value, ...(cat?.models ?? [])].filter(Boolean)),
  ];
  return (
    <div className="form-grid model-fields">
      <label>
        <span>站点模型</span>
        <Sel
          label="站点模型"
          v={p.value}
          d={p.disabled}
          on={p.onChange}
          opts={models.map((id) => [
            id,
            id +
              (id === preferred
                ? " · 站点默认"
                : cat && !cat.models.includes(id)
                  ? " · 已保存"
                  : ""),
          ])}
        />
        {(loading || error) && (
          <small>{loading ? "正在获取站点可用模型…" : error}</small>
        )}
      </label>
      <div>
        <Act
          c="secondary"
          d={p.disabled || loading}
          on={() => setAttempt((n) => n + 1)}
        >
          重新获取模型
        </Act>
      </div>
    </div>
  );
}
function CodexModelSelect(p: {
  value: string;
  onChange: (v: string) => void;
  bridgeStatus: S.CodexBridgeStatus | null;
}) {
  const models = p.bridgeStatus?.models ?? [],
    selected = models.find((m) => m.model === p.value);
  return (
    <div className="codex-model-picker">
      <label>
        <span>模型名称</span>
        <Sel
          label="模型名称"
          v={p.value}
          d={!p.bridgeStatus?.online || !models.length}
          on={p.onChange}
        >
          <option value="" disabled>
            请选择模型
          </option>
          {p.value && !selected && (
            <option value={p.value} disabled>
              {p.value}（已保存，待确认可用）
            </option>
          )}
          {models.map((m) => (
            <option key={m.model} value={m.model}>
              {m.displayName}
              {m.isDefault ? " · 默认" : ""}
            </option>
          ))}
        </Sel>
        {selected?.description && <small>{selected.description}</small>}
        {(!p.bridgeStatus?.online || !models.length) && (
          <small>
            {!p.bridgeStatus?.online
              ? "本机桥接未在线"
              : "请更新并重启本机桥接以读取模型列表"}
          </small>
        )}
      </label>
    </div>
  );
}
function AccountModelSelect(p: {
  provider: Exclude<ModelProviderKind, "codex-bridge" | "antigravity">;
  baseUrl: string;
  apiKey: string;
  value: string;
  savedModel: string;
  hasSavedBinding: boolean;
  disabled: boolean;
  onChange: (v: string) => void;
}) {
  const base = p.baseUrl.trim().replace(/\/+$/, ""),
    key = `${p.provider} ${base}`,
    trimmedKey = p.apiKey.trim();
  const [fetched, setFetched] = useState<string[]>([]),
    [hasFetched, setHasFetched] = useState(false),
    [custom, setCustom] = useState<string[]>([]),
    [loading, setLoading] = useState(false),
    [error, setError] = useState(""),
    [adding, setAdding] = useState(false),
    [draft, setDraft] = useState(""),
    [customError, setCustomError] = useState("");
  const reqId = useRef(0),
    autoKey = useRef("");
  const load = useCallback(
    async (override?: string) => {
      const effectiveKey = (override ?? trimmedKey) || undefined;
      if (!base || (!effectiveKey && !p.hasSavedBinding)) return;
      const id = ++reqId.current;
      setLoading(true);
      setError("");
      try {
        const res = await S.fetchAccountModels({
          provider: p.provider,
          baseUrl: base,
          apiKey: effectiveKey,
        });
        if (reqId.current !== id) return;
        setFetched(res.models);
        setHasFetched(true);
      } catch (e) {
        if (reqId.current === id)
          setError(e instanceof Error ? e.message : String(e));
      } finally {
        if (reqId.current === id) setLoading(false);
      }
    },
    [p.provider, base, trimmedKey, p.hasSavedBinding],
  );
  useEffect(() => {
    reqId.current += 1;
    setFetched([]);
    setHasFetched(false);
    setError("");
    setLoading(false);
    autoKey.current = "";
  }, [key]);
  useEffect(() => {
    if (!p.hasSavedBinding || trimmedKey || autoKey.current === key) return;
    autoKey.current = key;
    void load("");
  }, [key, p.hasSavedBinding, trimmedKey, load]);
  useEffect(
    () => () => {
      reqId.current += 1;
    },
    [],
  );
  const fSet = new Set(fetched),
    cOnly = custom.filter((id) => !fSet.has(id)),
    unlisted = p.value && !fSet.has(p.value) && !cOnly.includes(p.value);
  const commit = () => {
    const c = draft.trim();
    if (!c || /\s/.test(c))
      return setCustomError(
        c ? "模型名称不能包含空格" : "请输入自定义模型名称",
      );
    setCustom((prev) => (prev.includes(c) ? prev : [c, ...prev]));
    p.onChange(c);
    setDraft("");
    setCustomError("");
    setAdding(false);
  };
  return (
    <div className="account-model-picker">
      <label>
        <span>模型名称</span>
        <Sel
          label="模型名称"
          v={p.value}
          d={p.disabled || loading}
          on={p.onChange}
        >
          <option value="" disabled>
            {loading ? "正在获取可用模型…" : "请选择模型"}
          </option>
          {unlisted && (
            <option value={p.value}>
              {p.value}
              {p.value === p.savedModel ? " · 已保存" : " · 自定义"}
            </option>
          )}
          {cOnly.map((id) => (
            <option key={`custom:${id}`} value={id}>
              {id} · 自定义
            </option>
          ))}
          {fetched.map((id) => (
            <option key={id} value={id}>
              {id}
            </option>
          ))}
        </Sel>
      </label>
      {(loading || error || (hasFetched && !fetched.length)) && (
        <small className="account-model-hint">
          {loading
            ? "正在获取可用模型…"
            : error || "未返回可用模型，可手动添加自定义模型名。"}
        </small>
      )}
      <div className="account-model-actions">
        <Act
          c="secondary"
          d={
            p.disabled ||
            loading ||
            !base ||
            (!trimmedKey && !p.hasSavedBinding)
          }
          on={() => void load()}
        >
          {loading ? (
            <I.LoaderCircle size={14} className="spin" />
          ) : (
            <I.RefreshCw size={14} />
          )}
          {hasFetched ? "重新获取模型" : "获取可用模型"}
        </Act>
        <Act
          c="secondary"
          d={p.disabled}
          on={() => (setAdding((o) => !o), setCustomError(""))}
        >
          <I.Plus size={14} />
          添加自定义模型
        </Act>
      </div>
      {adding && (
        <div className="custom-model-entry">
          <div className="custom-model-row">
            <input
              aria-label="自定义模型名称"
              value={draft}
              disabled={p.disabled}
              placeholder="输入自定义模型 ID，例如 gpt-5.4"
              onChange={(e) => (
                setDraft(e.target.value),
                customError && setCustomError("")
              )}
              onKeyDown={(e) =>
                e.key === "Enter" && (e.preventDefault(), commit())
              }
            />
            <Act c="secondary" d={p.disabled || !draft.trim()} on={commit}>
              添加
            </Act>
            <Act
              c="secondary"
              d={p.disabled}
              on={() => (setAdding(false), setDraft(""), setCustomError(""))}
            >
              取消
            </Act>
          </div>
          {customError && <small className="field-error">{customError}</small>}
        </div>
      )}
    </div>
  );
}
function CodexBridge({
  onUpdate,
  disabled,
  onStatus,
}: {
  onUpdate: (model: ModelConfig) => void;
  disabled: boolean;
  onStatus?: (status: S.CodexBridgeStatus | null) => void;
}) {
  const cmd = launchCmd();
  const [status, setStatus] = useState<S.CodexBridgeStatus | null>(null),
    [code, setCode] = useState(""),
    [busy, setBusy] = useState(false),
    [msg, setMsg] = useState(""),
    [statusError, setStatusError] = useState(false);
  const alive = useRef(true),
    gen = useRef(0),
    cb = useRef(onStatus);
  cb.current = onStatus;
  useEffect(
    () => cb.current?.(statusError ? null : status),
    [status, statusError],
  );
  useEffect(() => {
    alive.current = true;
    let timer: ReturnType<typeof setTimeout>;
    const refresh = async () => {
      const g = gen.current;
      try {
        const next = await S.getCodexBridgeStatus();
        if (alive.current && g === gen.current) {
          setStatus(next);
          setStatusError(false);
          if (next.online || !next.paired) setCode("");
        }
      } catch {
        if (alive.current && g === gen.current)
          (setStatus(null), setStatusError(true));
      }
      if (alive.current) timer = setTimeout(refresh, 3000);
    };
    void refresh();
    return () => {
      alive.current = false;
      clearTimeout(timer);
    };
  }, []);
  const copy = async (text: string, ok: string) => {
    try {
      await navigator.clipboard.writeText(text);
      if (alive.current) setMsg(ok);
    } catch {
      if (alive.current) setMsg("复制失败，请手动选中复制。");
    }
  };
  const run = async (fn: () => Promise<void>, bump = false) => {
    setBusy(true);
    setMsg("");
    if (bump) gen.current++;
    try {
      await fn();
    } catch (e) {
      if (alive.current) setMsg(String(e));
    } finally {
      if (bump) gen.current++;
      if (alive.current) setBusy(false);
    }
  };
  const startOAuth = (newAccount: boolean) =>
    run(async () => {
      const { url } = await S.startCodexBridgeOAuth(newAccount);
      if (!alive.current) return;
      const p = new URL(url);
      if (
        p.origin !== "https://auth.openai.com" ||
        p.pathname !== "/api/accounts/authorize"
      )
        throw new Error("返回的 ChatGPT OAuth 授权地址无效");
      if (!window.open(url, "_blank", "noopener,noreferrer"))
        window.location.assign(url);
      setMsg(
        "已打开 ChatGPT 官方 OAuth 登录页，授权完成后将自动回跳本机 127.0.0.1 并刷新模型列表。",
      );
    });
  const act = (action: "pair" | "enable" | "revoke") =>
    run(async () => {
      if (action === "pair") {
        const n = await S.pairCodexBridge();
        if (!alive.current) return;
        setCode(n.pairingCode);
        setStatus(blankStatus(true));
        setMsg("配对码 10 分钟内有效。重新配对会断开原连接。");
      } else if (action === "enable") {
        const n = await S.enableCodexBridge();
        if (!alive.current) return;
        setCode("");
        onUpdate(n);
        setMsg("已启用本机模型，可点击下方测试已保存连接。");
      } else {
        await S.revokeCodexBridge();
        const n = await S.getModelConfig();
        if (!alive.current) return;
        onUpdate(n);
        setCode("");
        setStatus(blankStatus(false));
        setMsg("已撤销配对，本机进程无法继续接收请求。");
      }
    }, true);
  const [tone, badge, line] = statusMeta(statusError, status),
    dis = busy || disabled;
  return (
    <div className="codex-bridge-panel">
      <div className="codex-bridge-header">
        <strong>本机 ChatGPT 官方授权</strong>
        <Badge tone={tone}>{badge}</Badge>
      </div>
      <div className="codex-bridge-status-card">
        <div className="codex-bridge-status-main">
          <p role="status" className="codex-bridge-status-line">
            {line}
          </p>
          {status?.online && status.mode === "chatgpt" && (
            <div className="codex-bridge-account-meta">
              {!status.authRequired && (
                <span>
                  <I.ShieldCheck size={14} aria-hidden="true" />
                  {status.accountLabel
                    ? `已授权账号：${status.accountLabel}`
                    : "已通过本机 Sign in with ChatGPT 官方授权连接"}
                </span>
              )}
              <div className="codex-bridge-oauth-actions">
                <Act
                  c="secondary siwc-button"
                  data-oai-siwc-button=""
                  d={dis}
                  on={() => void startOAuth(false)}
                >
                  <span className="siwc-mark" aria-hidden="true" />
                  <span>
                    {status.authRequired
                      ? "跳转 ChatGPT OAuth 登录"
                      : "重新登录 ChatGPT"}
                  </span>
                </Act>
                {!status.authRequired && (
                  <Act c="secondary" d={dis} on={() => void startOAuth(true)}>
                    切换新 ChatGPT 账号
                  </Act>
                )}
                <a
                  className="codex-bridge-usage-link"
                  href={USAGE_URL}
                  target="_blank"
                  rel="noopener noreferrer"
                >
                  管理 ChatGPT 用量与授权
                  <I.ExternalLink size={13} aria-hidden="true" />
                </a>
              </div>
            </div>
          )}
        </div>
      </div>
      <ol className="codex-bridge-steps">
        <li>点击“生成配对码”。</li>
        <li>
          {cmd ? (
            <>
              在电脑的 Mario 目录运行以下命令。
              <ul className="codex-bridge-commands">
                <li>
                  <div className="codex-bridge-command-row">
                    <span>
                      <code>{cmd}</code>
                    </span>
                    <Act
                      c="ghost codex-bridge-copy"
                      d={dis}
                      label="复制 ChatGPT 官方登录启动命令"
                      on={() => void copy(cmd, "已复制桥接启动命令。")}
                    >
                      <I.Copy size={13} aria-hidden="true" />
                      复制命令
                    </Act>
                  </div>
                  <small>
                    在终端粘贴配对码。连接后点击“跳转 ChatGPT OAuth 登录”。
                  </small>
                </li>
              </ul>
            </>
          ) : (
            <span>
              无法为当前服务地址生成启动命令。请在终端运行{" "}
              <code>npm run chatgpt:bridge -- --api-url</code> 并附上当前 Mario
              API 的 HTTPS 地址。本机服务可使用 HTTP。
            </span>
          )}
        </li>
        <li>完成登录并显示在线后点击“启用本机模型”。</li>
      </ol>
      {code && (
        <label className="codex-bridge-pairing">
          配对码（仅本次显示）
          <div className="codex-bridge-pairing-row">
            <input
              aria-label="配对码"
              type="password"
              readOnly
              value={code}
              autoComplete="off"
            />
            <Act
              c="secondary"
              d={dis}
              on={() => void copy(code, "配对码已复制，请粘贴到本机桥接窗口。")}
            >
              复制配对码
            </Act>
          </div>
        </label>
      )}
      <div className="form-actions">
        <Act c="secondary" d={dis} on={() => void act("pair")}>
          {status?.paired ? "重新配对" : "生成配对码"}
        </Act>
        <Act
          c="secondary"
          d={dis || !status?.online || Boolean(status?.authRequired)}
          on={() => void act("enable")}
        >
          启用本机模型
        </Act>
        {status?.paired && (
          <Act c="danger-text" d={dis} on={() => void act("revoke")}>
            撤销配对
          </Act>
        )}
      </div>
      {msg && <p role="status">{msg}</p>}
      <small className="codex-bridge-note">
        授权仅在本机（127.0.0.1）完成，凭据由本机系统加密保管且不上传服务器；配对有效期
        12 小时。查看或撤销订阅额度请前往{" "}
        <a href={USAGE_URL} target="_blank" rel="noopener noreferrer">
          ChatGPT 设置 → Usage
        </a>
        。
      </small>
    </div>
  );
}
export function ModelSettings({
  model,
  displaySettings,
  accountSettings,
  onUpdate,
  onSaved,
  flash,
}: {
  model: ModelConfig;
  displaySettings?: ReactNode;
  accountSettings?: ReactNode;
  onUpdate: (m: ModelConfig) => void;
  onSaved?: () => void;
  flash: (s: string) => void;
}) {
  const [source, setSource] = useState(
    model.source ?? (model.serverModel ? "server" : "account"),
  );
  const usingServer = source === "server";
  const [serverModel, setServerModel] = useState(
    model.source === "server" ? model.model : (model.serverModel ?? ""),
  );
  const [provider, setProvider] = useState<ModelConfig["provider"]>(
    model.provider,
  );
  const [baseUrl, setBaseUrl] = useState(model.baseUrl),
    [modelName, setModelName] = useState(
      model.source === "server" ? "" : model.model,
    ),
    [bridgeStatus, setBridgeStatus] = useState<S.CodexBridgeStatus | null>(
      null,
    ),
    [showKey, setShowKey] = useState(false),
    [apiKey, setApiKey] = useState(""),
    [busy, setBusy] = useState<"save" | "test" | null>(null),
    [connRes, setConnRes] = useState(""),
    [error, setError] = useState("");
  const norm = (u: string) => u.trim().replace(/\/+$/, "");
  const hasSavedBinding =
    model.source !== "server" &&
    model.hasApiKey &&
    model.provider === provider &&
    norm(model.baseUrl) === norm(baseUrl);
  const run = async (kind: "save" | "test", fn: () => Promise<void>) => {
    setBusy(kind);
    setError("");
    setConnRes("");
    try {
      await fn();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(null);
    }
  };
  const persist = () =>
    run("save", async () => {
      onUpdate(
        await S.saveModelConfig({
          source,
          provider: usingServer ? "openai-responses" : provider,
          baseUrl: usingServer
            ? "https://api.openai.com/v1"
            : provider === "antigravity"
              ? "antigravity://local"
              : baseUrl,
          model: usingServer ? serverModel : modelName,
          apiKey:
            usingServer || provider === "antigravity"
              ? undefined
              : apiKey || undefined,
        }),
      );
      setApiKey("");
      onSaved?.();
      flash("模型配置已保存");
    });
  const testConnection = () =>
    run("test", async () => {
      const r = await S.testModelConnection();
      setConnRes(`${r.model} · ${r.latencyMs} ms`);
    });
  const clearKey = () =>
    window.confirm("确认从账户密钥存储中移除模型 API Key？") &&
    run("save", async () => {
      onUpdate(await S.deleteModelKey());
      onSaved?.();
      flash("模型密钥已移除");
    });
  const disabled = busy !== null;
  const modelPanel = (
    <section
      className="panel form-panel"
      id="model-settings"
      aria-label="模型连接"
    >
      <div className="settings-status-row">
        <span className="settings-status-summary">
          {model.hasApiKey
            ? `${usingServer ? "站点模型" : "个人模型"} · ${
                (usingServer ? serverModel : modelName) ||
                model.model ||
                "已连接"
              }`
            : "尚未完成模型连接配置"}
        </span>
        <Badge tone={model.hasApiKey ? "success" : "neutral"}>
          {model.hasApiKey ? "已配置" : "未配置"}
        </Badge>
      </div>
      <fieldset className="holding-fields" disabled={disabled}>
        {(model.serverModel || model.source === "server") && (
          <label>
            <span>调用方式</span>
            <Sel
              v={source}
              on={(v) => (
                setSource(v as "account" | "server"),
                setApiKey(""),
                setConnRes("")
              )}
            >
              <option value="server" disabled={!model.serverModel}>
                站点提供的 OpenAI（默认）
              </option>
              <option value="account">个人模型或本机桥接</option>
            </Sel>
          </label>
        )}
        {usingServer ? (
          model.serverModel ? (
            <ServerModelSelect
              value={serverModel}
              onChange={setServerModel}
              defaultModel={model.serverModel}
              disabled={disabled}
            />
          ) : (
            <p>站点 OpenAI 暂未启用，请联系管理员或切换个人模型。</p>
          )
        ) : (
          <div className="form-grid model-fields">
            <label>
              <span>模型接口</span>
              <Sel
                v={provider}
                opts={PROVIDERS.map(([k, l]) => [k, l])}
                on={(v) => {
                  const next = v as ModelConfig["provider"];
                  const changed = next !== provider;
                  setProvider(next);
                  setBaseUrl(PROVIDERS.find(([k]) => k === next)![2]);
                  if (changed) setModelName("");
                  setApiKey("");
                  setConnRes("");
                }}
              />
            </label>
            {provider !== "codex-bridge" && provider !== "antigravity" && (
              <>
                <label>
                  <span>API Base URL</span>
                  <input
                    aria-label="API Base URL"
                    value={baseUrl}
                    onChange={(e) => setBaseUrl(e.target.value)}
                    placeholder="https://api.openai.com/v1"
                  />
                </label>
                <label>
                  <span>API Key</span>
                  <div className="secure-input">
                    <I.KeyRound size={16} />
                    <input
                      type={showKey ? "text" : "password"}
                      value={apiKey}
                      onChange={(e) => setApiKey(e.target.value)}
                      placeholder={
                        model.source !== "server" && model.hasApiKey
                          ? "已保存，留空不修改"
                          : "输入 API Key"
                      }
                    />
                    <Act
                      c="icon-button"
                      label={showKey ? "隐藏模型密钥" : "显示模型密钥"}
                      on={() => setShowKey(!showKey)}
                    >
                      {showKey ? <I.EyeOff size={16} /> : <I.Eye size={16} />}
                    </Act>
                  </div>
                </label>
              </>
            )}
            {provider === "codex-bridge" ? (
              <CodexModelSelect
                value={modelName}
                onChange={setModelName}
                bridgeStatus={bridgeStatus}
              />
            ) : provider === "antigravity" ? (
              <AntigravityModelSelect
                value={modelName}
                disabled={disabled}
                onChange={setModelName}
              />
            ) : (
              <AccountModelSelect
                provider={provider}
                baseUrl={baseUrl}
                apiKey={apiKey}
                value={modelName}
                savedModel={model.source === "server" ? "" : model.model}
                hasSavedBinding={hasSavedBinding}
                disabled={disabled}
                onChange={setModelName}
              />
            )}
          </div>
        )}
      </fieldset>
      {!usingServer && provider === "codex-bridge" && (
        <CodexBridge
          onStatus={setBridgeStatus}
          disabled={disabled}
          onUpdate={(n) => (
            onUpdate(n),
            setProvider(n.provider),
            setBaseUrl(n.baseUrl),
            setModelName(n.model),
            setApiKey(""),
            setConnRes("")
          )}
        />
      )}
      {error && <Callout tone="danger">{error}</Callout>}
      {connRes && (
        <Callout tone="success">
          <span>
            <strong>连接成功</strong>
            {connRes}
          </span>
        </Callout>
      )}
      <div className="form-actions">
        <div className="key-actions">
          {model.source !== "server" &&
            model.hasApiKey &&
            model.provider !== "codex-bridge" &&
            model.provider !== "antigravity" && (
              <Act c="danger-text" d={disabled} on={clearKey}>
                <I.Trash2 size={14} />
                移除密钥
              </Act>
            )}
          <Act
            c="secondary"
            d={disabled || !model.hasApiKey}
            on={testConnection}
          >
            {busy === "test" ? (
              <I.LoaderCircle size={15} className="spin" />
            ) : (
              <I.Bot size={15} />
            )}
            测试已保存连接
          </Act>
        </div>
        <Act
          c="primary"
          d={
            disabled ||
            (usingServer
              ? !model.serverModel || !serverModel.trim()
              : !baseUrl.trim() || !modelName.trim())
          }
          on={persist}
        >
          <I.Save size={16} />
          {busy === "save" ? "保存中…" : "保存配置"}
        </Act>
      </div>
    </section>
  );
  const tabItems = [
    { key: "model", label: "模型连接", children: modelPanel },
    ...(accountSettings
      ? [
          {
            key: "account",
            label: "账号与数据",
            children: displaySettings ? (
              <div className="settings-stack">
                {accountSettings}
                {displaySettings}
              </div>
            ) : (
              accountSettings
            ),
          },
        ]
      : displaySettings
        ? [{ key: "display", label: "显示偏好", children: displaySettings }]
        : []),
  ];
  return (
    <div className="page narrow settings-page">
      <PageHeader title="设置" />
      {tabItems.length > 1 ? (
        <Tabs aria-label="设置分区" items={tabItems} />
      ) : (
        modelPanel
      )}
    </div>
  );
}
