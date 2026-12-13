import {
  createContext,
  Fragment,
  useContext,
  useEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import * as I from "lucide-react";
import { probeService } from "../../api/account";
import { Act, Button, Callout, Input } from "../../components/ui";
import * as Svc from "../../lib/service";
import { requestJson } from "../../lib/transport";
import * as WS from "../../lib/webSession";
interface MarioLoginSession {
  token: string;
  userId: string;
  email: string;
  expiresAt: number;
}
interface OpenAiLoginResult {
  session: MarioLoginSession | null;
  linked: boolean;
  returnSearch?: string;
}
const sameOriginApi = () => {
  const base = Svc.serviceUrl();
  if (new URL(base, window.location.href).origin !== window.location.origin)
    throw new Error("ChatGPT 网站登录需要从同源部署的 Mario 页面发起。");
  return base;
};
async function openAiSignIn(link: boolean, signal: AbortSignal) {
  const base = sameOriginApi(),
    tok = WS.webToken();
  if (link && !tok) throw new Error("请先登录 Mario，再关联 ChatGPT。");
  const { url } = await requestJson<{ url: string }>(
    `${base}/auth/openai/start`,
    {
      method: "POST",
      signal,
      headers: {
        "Content-Type": "application/json",
        ...(link ? { Authorization: `Bearer ${tok}` } : {}),
      },
      body: JSON.stringify({ link }),
    },
  );
  signal.throwIfAborted();
  if (WS.webToken() !== tok || Svc.serviceUrl() !== base)
    throw new Error("Mario 账号已切换，请重新发起 ChatGPT 登录。");
  const target = new URL(url);
  if (target.origin !== "https://auth.openai.com")
    throw new Error("授权地址不属于 OpenAI。");
  sessionStorage.setItem(
    `mario.openai-login:${base}`,
    JSON.stringify({
      token: tok,
      createdAt: Date.now(),
      returnSearch: window.location.search,
    }),
  );
  return target.href;
}
async function completeOpenAiSignIn(): Promise<OpenAiLoginResult> {
  const base = sameOriginApi(),
    key = `mario.openai-login:${base}`;
  let ctx: {
    token?: string;
    createdAt?: number;
    returnSearch?: unknown;
  } | null = null;
  try {
    ctx = JSON.parse(sessionStorage.getItem(key) || "null");
  } catch {}
  sessionStorage.removeItem(key);
  if (
    !ctx ||
    ctx.token !== WS.webToken() ||
    !Number.isFinite(ctx.createdAt) ||
    Date.now() - ctx.createdAt! > 600000
  )
    throw new Error("Mario 账号已切换或登录上下文已过期，请重新登录。");
  const res = await requestJson<OpenAiLoginResult>(
    `${base}/auth/openai/complete`,
    { method: "POST" },
  );
  if (ctx.token !== WS.webToken() || base !== Svc.serviceUrl())
    throw new Error("Mario 账号已切换，请重新登录。");
  if (res.linked === true && res.session === null) return res;
  const s = res.session as MarioLoginSession | null;
  if (
    res.linked === false &&
    s &&
    typeof s.token === "string" &&
    /^[a-f0-9]{64}$/.test(s.token) &&
    typeof s.userId === "string" &&
    s.userId.length > 0 &&
    s.userId.length <= 100 &&
    typeof s.email === "string" &&
    s.email.length <= 254 &&
    Number.isFinite(s.expiresAt) &&
    s.expiresAt * 1000 > Date.now()
  )
    return {
      session: s,
      linked: false,
      returnSearch:
        typeof ctx.returnSearch === "string" ? ctx.returnSearch : undefined,
    };
  throw new Error("登录返回结果无效，请重新登录。");
}
function OpenAiSignIn({ link = false, disabled = false }) {
  const [enabled, setEnabled] = useState(false),
    [busy, setBusy] = useState(false),
    [msg, setMsg] = useState("");
  const ctrl = useRef<AbortController | null>(null),
    alive = useRef(false);
  useEffect(() => {
    alive.current = true;
    const ac = new AbortController();
    if (
      new URL(Svc.serviceUrl(), window.location.href).origin ===
      window.location.origin
    )
      void requestJson<{ enabled: boolean }>(
        `${Svc.serviceUrl()}/auth/openai/config`,
        { signal: ac.signal },
      )
        .then((v) => !ac.signal.aborted && setEnabled(v.enabled === true))
        .catch(() => {});
    return () => {
      alive.current = false;
      ac.abort();
      ctrl.current?.abort();
    };
  }, []);
  if (!enabled) return null;
  return (
    <div className="form-grid single-column">
      <Act
        c="secondary siwc-button"
        data-oai-siwc-button=""
        d={disabled || busy}
        on={async () => {
          const cur = (ctrl.current = new AbortController());
          setBusy(true);
          setMsg("");
          try {
            const url = await openAiSignIn(link, cur.signal);
            if (alive.current && !cur.signal.aborted)
              window.location.assign(url);
          } catch (e) {
            if (alive.current && !cur.signal.aborted)
              setMsg(
                e instanceof Error ? e.message : "ChatGPT 登录失败，请重试。",
              );
          } finally {
            if (alive.current) setBusy(false);
          }
        }}
      >
        <span className="siwc-mark" aria-hidden="true" />
        <span>
          {busy
            ? "等待 ChatGPT 授权…"
            : link
              ? "关联 ChatGPT 登录"
              : "Continue with ChatGPT"}
        </span>
      </Act>
      <small>仅用于 Mario 账号登录与关联；模型订阅授权单独开通。</small>
      {msg && <p role="status">{msg}</p>}
    </div>
  );
}
export function ServerAddress({
  onSwitched = () => window.location.reload(),
}: {
  onSwitched?: () => void;
}) {
  const [editing, setEditing] = useState(false),
    [value, setValue] = useState(Svc.serviceUrl),
    [busy, setBusy] = useState(false),
    [error, setError] = useState("");
  const apply = async (next: string | null) => {
    if (busy) return;
    setError("");
    let target: string;
    try {
      target = Svc.normalizeServiceUrl(next ?? Svc.defaultServiceUrl());
    } catch (e) {
      return setError(e instanceof Error ? e.message : String(e));
    }
    if (!window.confirm("切换服务器会重新加载页面，未保存的输入将丢失。"))
      return;
    setBusy(true);
    try {
      await probeService(target);
      Svc.setServiceUrl(next === null ? null : target);
      onSwitched();
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
      setBusy(false);
    }
  };
  const cancel = () => (
    setEditing(false),
    setValue(Svc.serviceUrl()),
    setError("")
  );
  return (
    <div className="server-address">
      <span>服务器地址</span>
      {editing ? (
        <div className="server-address-edit">
          <input
            aria-label="服务器地址"
            value={value}
            disabled={busy}
            autoFocus
            placeholder="https://example.com/api"
            onChange={(e) => setValue(e.target.value)}
            onKeyDown={(e) =>
              e.key === "Enter"
                ? (e.preventDefault(), void apply(value))
                : e.key === "Escape" && cancel()
            }
          />
          <Act
            c="primary"
            d={busy || !value.trim()}
            on={() => void apply(value)}
          >
            {busy ? "连接中…" : "保存并重新连接"}
          </Act>
          <Act c="text-button" d={busy} on={cancel}>
            取消
          </Act>
        </div>
      ) : (
        <div className="server-address-current">
          <code>{Svc.serviceUrl()}</code>
          <Act c="text-button" on={() => setEditing(true)}>
            修改
          </Act>
          {Svc.hasCustomServiceUrl() && (
            <Act c="text-button" d={busy} on={() => void apply(null)}>
              恢复默认
            </Act>
          )}
        </div>
      )}
      {error && <Callout tone="danger">{error}</Callout>}
    </div>
  );
}
const AccountAccess = createContext<{
  accounts: WS.WebAccount[];
  connected: string;
  picking: boolean;
  openPicker: () => void;
  closePicker: () => void;
  selectAccount: (token: string) => void;
  addAccount: () => void;
  disconnect: () => void;
  busy: boolean;
} | null>(null);
const SavedAccounts = (p: {
  accounts: WS.WebAccount[];
  currentToken?: string;
  busy: boolean;
  onSelect: (t: string) => void;
}) => (
  <div className="form-grid single-column" role="group" aria-label="已登录账号">
    {p.accounts.map((a) => (
      <Act
        key={a.token}
        c="secondary"
        d={p.busy || p.currentToken === a.token}
        on={() => p.onSelect(a.token)}
      >
        <I.UsersRound size={16} />
        {p.currentToken === a.token ? "当前账号：" : "切换到 "}
        {a.email || "已有账号"}
      </Act>
    ))}
  </div>
);
export function AccountSettings() {
  const acc = useContext(AccountAccess);
  if (!acc) return null;
  const currentEmail = acc.accounts.find(
    (item) => item.token === acc.connected,
  )?.email;
  return (
    <section className="panel form-panel account-panel" aria-label="账号">
      <div className="panel-title">
        <div className="account-identity">
          <h2>
            <I.UserRound size={16} />
            账号
          </h2>
          {currentEmail && (
            <span className="account-email">{currentEmail}</span>
          )}
        </div>
        <div className="account-actions">
          {!acc.picking && (
            <Act c="secondary" d={acc.busy} on={acc.openPicker}>
              <I.UsersRound size={16} />
              切换账号
            </Act>
          )}
          <Act c="secondary" d={acc.busy} on={acc.disconnect}>
            {acc.busy ? (
              <I.LoaderCircle size={16} className="spin" />
            ) : (
              <I.LogOut size={16} />
            )}
            退出账号
          </Act>
        </div>
      </div>
      <OpenAiSignIn link disabled={acc.busy} />
      {acc.picking && (
        <>
          <SavedAccounts
            accounts={acc.accounts}
            currentToken={acc.connected}
            busy={acc.busy}
            onSelect={acc.selectAccount}
          />
          <div className="form-actions">
            <Act c="secondary" d={acc.busy} on={acc.addAccount}>
              登录其他账号
            </Act>
            <Act c="text-button" d={acc.busy} on={acc.closePicker}>
              取消切换
            </Act>
          </div>
        </>
      )}
    </section>
  );
}
export function WebAccess({
  children,
  publicPreviewHref,
  onPreload,
}: {
  children: ReactNode;
  publicPreviewHref?: string;
  onPreload?: () => void;
}) {
  const [connected, setConnected] = useState(WS.webToken),
    [accounts, setAccounts] = useState(WS.savedWebAccounts),
    [picking, setPicking] = useState(false),
    [adding, setAdding] = useState(false),
    [register, setRegister] = useState(false),
    [email, setEmail] = useState(""),
    [password, setPassword] = useState(""),
    [error, setError] = useState(""),
    [notice, setNotice] = useState(""),
    [busy, setBusy] = useState(false);
  const [openAiReturn] = useState(() =>
    new URLSearchParams(window.location.hash.slice(1)).get("openai-login"),
  );
  const [completingOpenAi, setCompletingOpenAi] = useState(
    openAiReturn === "complete",
  );
  const openAiDone = useRef<Promise<OpenAiLoginResult> | null>(null),
    disconnecting = useRef(false);
  const resetCreds = () => (
    setEmail(""),
    setPassword(""),
    setRegister(false),
    setError("")
  );
  const applySession = (token: string | undefined) => {
    WS.currentSession().acceptRevision();
    WS.currentSession().blockStaleWrites(false);
    resetCreds();
    setConnected(token);
    setAccounts(WS.savedWebAccounts());
    setAdding(false);
    setPicking(false);
  };
  useEffect(() => {
    if (!openAiReturn) return;
    history.replaceState(null, "", location.pathname + location.search);
    if (openAiReturn !== "complete")
      return setError(
        openAiReturn === "conflict"
          ? "邮箱或 ChatGPT 身份已有账号关联。请先用原 Mario 账号登录，再在账号设置关联或核对。"
          : "ChatGPT 登录未完成、已取消或已过期，请重新发起。",
      );
    let disposed = false;
    setBusy(true);
    openAiDone.current ??= completeOpenAiSignIn();
    void openAiDone.current
      .then(
        ({ session, returnSearch }) => {
          if (disposed) return;
          if (session) {
            if (returnSearch) {
              const url = new URL(window.location.href);
              url.search = returnSearch;
              history.replaceState(null, "", url);
            }
            WS.setWebToken(session.token, session.expiresAt, session);
            applySession(session.token);
          } else
            setNotice("已关联 ChatGPT，下次可直接使用 ChatGPT 登录 Mario。");
        },
        () =>
          !disposed &&
          setError(
            "无法完成 ChatGPT 登录交接，账号可能已切换或交接已过期，请重新登录。",
          ),
      )
      .finally(() => !disposed && (setBusy(false), setCompletingOpenAi(false)));
    return () => {
      disposed = true;
    };
  }, []);
  const clear = () => {
    const t = WS.webToken();
    if (t) WS.forgetWebAccount(t);
    else WS.setWebToken();
    applySession(undefined);
  };
  const selectAccount = (token: string) => {
    if (busy) return;
    if (!WS.switchWebAccount(token))
      return (
        setAccounts(WS.savedWebAccounts()),
        setError("该账号的登录已过期，请重新登录。")
      );
    onPreload?.();
    applySession(token);
  };
  const disconnect = async () => {
    if (disconnecting.current || !connected) return;
    disconnecting.current = true;
    setBusy(true);
    setError("");
    try {
      await requestJson(`${Svc.serviceUrl()}/auth/logout`, {
        method: "POST",
        headers: { Authorization: `Bearer ${connected}` },
      });
      const cur = WS.webToken();
      WS.forgetWebAccount(connected);
      if (!cur || cur === connected) clear();
      else setAccounts(WS.savedWebAccounts());
    } catch {
      if (WS.webToken() === connected)
        setError("退出失败，请联网后重试以撤销服务端会话。");
    } finally {
      disconnecting.current = false;
      setBusy(false);
    }
  };
  useEffect(() => {
    const expire = () => (
      clear(),
      setError("该账号的登录已过期，请重新登录，或选择其他已登录账号。")
    );
    const restore = (e: StorageEvent) => {
      if (e.storageArea !== localStorage) return;
      if (e.key === Svc.serviceUrlStorageKey()) return window.location.reload();
      const t = WS.webToken();
      setAccounts(WS.savedWebAccounts());
      if (t !== connected) applySession(t);
    };
    window.addEventListener("mario:session-expired", expire);
    window.addEventListener("storage", restore);
    return () => {
      window.removeEventListener("mario:session-expired", expire);
      window.removeEventListener("storage", restore);
    };
  }, [connected]);
  useEffect(() => {
    if (connected || !onPreload) return;
    const t = window.setTimeout(() => onPreload(), 120);
    return () => window.clearTimeout(t);
  }, [connected, onPreload]);
  if (completingOpenAi)
    return (
      <div className="login-status">
        <p role="status">正在完成 ChatGPT 登录…</p>
      </div>
    );
  if (connected && !adding)
    return (
      <AccountAccess.Provider
        value={{
          accounts,
          connected,
          picking,
          busy,
          disconnect: () => void disconnect(),
          openPicker: () => (
            setAccounts(WS.savedWebAccounts()),
            setPicking(true),
            setError("")
          ),
          closePicker: () => setPicking(false),
          selectAccount,
          addAccount: () => (resetCreds(), setAdding(true)),
        }}
      >
        {(error || notice) && (
          <div className="account-banner-stack">
            {error && (
              <Callout tone="danger" onClose={() => setError("")}>
                {error}
              </Callout>
            )}
            {notice && (
              <Callout tone="success" onClose={() => setNotice("")}>
                {notice}
              </Callout>
            )}
          </div>
        )}
        <Fragment key={connected}>{children}</Fragment>
      </AccountAccess.Provider>
    );
  const submit = async (event: React.FormEvent) => {
    event.preventDefault();
    if (busy) return;
    setBusy(true);
    setError("");
    onPreload?.();
    const startToken = WS.webToken(),
      startServer = Svc.serviceUrl();
    try {
      const base = Svc.serviceUrl(),
        apiUrl = new URL(base, location.href);
      if (
        !["localhost", "127.0.0.1", "[::1]"].includes(apiUrl.hostname) &&
        apiUrl.protocol !== "https:"
      )
        throw new Error("远程访问请使用 HTTPS");
      const res = await requestJson<{
        token: string;
        expiresAt: number;
        email?: string;
        userId?: string;
      }>(`${base}/auth/${register ? "register" : "login"}`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ email, password }),
      });
      if (WS.webToken() !== startToken || Svc.serviceUrl() !== startServer)
        return;
      WS.setWebToken(res.token, res.expiresAt, {
        email: res.email || email,
        userId: res.userId,
      });
      applySession(res.token);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="web-access">
      <header className="login-wordmark">
        <img
          src={`${import.meta.env.BASE_URL}mario-mark.svg`}
          width="36"
          height="36"
          alt=""
        />
        <strong>mario</strong>
      </header>
      <section className="login-intro" aria-labelledby="login-intro-title">
        <h2 id="login-intro-title">个人投资工作台</h2>
        <p>跟踪关注的公司，记录真实交易，带着资料讨论投资判断。</p>
        {publicPreviewHref && !adding && (
          <a className="login-preview" href={publicPreviewHref}>
            <I.BookOpen size={21} aria-hidden="true" />
            <div>
              <strong>免登录查看红利观察</strong>
              <span>查 A 股历史分红与近一年股价</span>
            </div>
            <I.ArrowRight size={18} aria-hidden="true" />
          </a>
        )}
      </section>
      <form
        className="login-form"
        aria-labelledby="login-title"
        onSubmit={(e) => void submit(e)}
      >
        <h1 id="login-title">{register ? "创建 mario 账号" : "登录 mario"}</h1>
        <OpenAiSignIn disabled={busy} />
        {accounts.length > 0 && (
          <SavedAccounts
            accounts={accounts}
            busy={busy}
            onSelect={selectAccount}
          />
        )}
        <label>
          邮箱
          <Input
            type="email"
            placeholder="输入邮箱地址"
            required
            autoComplete="username"
            value={email}
            onChange={(e) => setEmail(e.target.value)}
          />
        </label>
        <label>
          密码
          <Input
            type="password"
            placeholder="输入密码（至少 12 位）"
            required
            minLength={12}
            maxLength={256}
            autoComplete={register ? "new-password" : "current-password"}
            value={password}
            onChange={(e) => setPassword(e.target.value)}
          />
        </label>
        <details
          className="server-address-details login-server-details"
          open={
            Boolean(localStorage.getItem(Svc.serviceUrlStorageKey())) ||
            undefined
          }
        >
          <summary>自定义服务器地址</summary>
          <div className="server-address-details-body">
            <ServerAddress />
          </div>
        </details>
        {error && <Callout tone="danger">{error}</Callout>}
        <Button
          type="primary"
          htmlType="submit"
          disabled={busy}
          loading={busy}
          className="ui-btn-block"
        >
          {busy ? "连接中…" : register ? "创建账号" : "登录"}
        </Button>
        <Act
          c="text-button"
          d={busy}
          on={() => (setRegister(!register), setError(""))}
        >
          {register ? "已有账号，去登录" : "注册新账号"}
        </Act>
        {connected && (
          <Act c="text-button" d={busy} on={() => selectAccount(connected)}>
            返回当前账号
          </Act>
        )}
      </form>
    </div>
  );
}
