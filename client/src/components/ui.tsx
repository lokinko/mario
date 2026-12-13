import * as I from "lucide-react";
import {
  Component,
  Suspense,
  cloneElement,
  createContext,
  forwardRef,
  isValidElement,
  useContext,
  useEffect,
  useId,
  useImperativeHandle,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type AnchorHTMLAttributes,
  type ButtonHTMLAttributes,
  type CSSProperties,
  type HTMLAttributes,
  type InputHTMLAttributes,
  type ReactElement,
  type ReactNode,
} from "react";
import { createPortal } from "react-dom";
const cx = (...p: (string | false | null | undefined)[]) =>
  p.filter(Boolean).join(" ");
export const DraftProtection = createContext({
  markEdited: (_s: string) => {},
  clearDraft: (_s: string) => {},
});
export const AmountPrivacy = createContext(false);
export type ThemePreference = "system" | "light" | "dark";
export interface DisplayPreferenceProps {
  pnl: "cn" | "intl";
  maskAmounts: boolean;
  theme: ThemePreference;
  setPnl: (pnl: "cn" | "intl") => void;
  setMaskAmounts: (mask: boolean) => void;
  setTheme: (theme: ThemePreference) => void;
}
type BtnBase = ButtonHTMLAttributes<HTMLButtonElement>;
export const Act = ({
  c,
  d,
  on,
  label,
  submit,
  children,
  ...r
}: Omit<BtnBase, "type" | "className" | "disabled" | "onClick"> & {
  c?: string;
  d?: boolean;
  on?: BtnBase["onClick"];
  label?: string;
  submit?: boolean;
}) => (
  <button
    {...r}
    type={submit ? "submit" : "button"}
    className={c}
    disabled={d}
    aria-label={label}
    onClick={on}
  >
    {children}
  </button>
);
export const Sel = (p: {
  v: string;
  on: (val: string) => void;
  d?: boolean;
  c?: string;
  style?: CSSProperties;
  label?: string;
  describedBy?: string;
  opts?: readonly (string | readonly [string, string])[];
  children?: ReactNode;
}) => (
  <select
    className={p.c}
    style={p.style}
    aria-label={p.label}
    aria-describedby={p.describedBy}
    value={p.v}
    disabled={p.d}
    onChange={(e) => p.on(e.target.value)}
  >
    {p.opts?.map((o) => {
      const [k, t] = typeof o === "string" ? [o, o] : o;
      return (
        <option key={k} value={k}>
          {t}
        </option>
      );
    })}
    {p.children}
  </select>
);
export function Button({
  type = "default",
  htmlType = "button",
  danger,
  size,
  icon,
  loading,
  href,
  download,
  className,
  disabled,
  children,
  ...r
}: Omit<BtnBase, "type"> & {
  type?: "primary" | "default" | "text" | "dashed" | "link";
  htmlType?: "button" | "submit" | "reset";
  danger?: boolean;
  size?: "small" | "middle" | "large";
  icon?: ReactNode;
  loading?: boolean;
  href?: string;
  download?: string;
}) {
  const cls = cx(
    "ui-btn",
    `ui-btn-${type}`,
    danger && "ui-btn-danger",
    size === "small" && "ui-btn-sm",
    loading && "ui-btn-loading ant-btn-loading",
    className,
  );
  const body = (
    <>
      {loading ? (
        <span className="ui-spinner" aria-hidden="true" />
      ) : (
        icon && <span className="ui-btn-icon">{icon}</span>
      )}
      {children}
    </>
  );
  return href ? (
    <a href={href} download={download} className={cls} title={r.title}>
      {body}
    </a>
  ) : (
    <button
      {...r}
      type={htmlType}
      disabled={disabled || loading}
      aria-busy={loading || undefined}
      className={cls}
    >
      {body}
    </button>
  );
}
export interface InputRef {
  input: HTMLInputElement | null;
  focus: (o?: FocusOptions) => void;
}
export type InputProps = Omit<
  InputHTMLAttributes<HTMLInputElement>,
  "size" | "prefix"
> & {
  size?: "small" | "middle" | "large";
  allowClear?: boolean;
  prefix?: ReactNode;
  suffix?: ReactNode;
};
export const Input = forwardRef<InputRef, InputProps>(
  (
    {
      size,
      allowClear,
      prefix,
      suffix,
      className,
      style,
      onChange,
      value,
      ...r
    },
    ref,
  ) => {
    const inner = useRef<HTMLInputElement>(null);
    useImperativeHandle(ref, () => ({
      get input() {
        return inner.current;
      },
      focus: (o) => inner.current?.focus(o),
    }));
    const cls = cx(size && `ui-input-${size}`, className);
    if (!prefix && !suffix && !allowClear)
      return (
        <input
          {...r}
          ref={inner}
          value={value}
          style={style}
          className={cx("ui-input", cls)}
          onChange={onChange}
        />
      );
    const clear = () => {
      const el = inner.current;
      if (!el) return;
      Object.getOwnPropertyDescriptor(
        HTMLInputElement.prototype,
        "value",
      )?.set?.call(el, "");
      el.dispatchEvent(new Event("input", { bubbles: true }));
      onChange?.({
        target: el,
        currentTarget: el,
      } as React.ChangeEvent<HTMLInputElement>);
    };
    return (
      <span className={cx("ui-input-affix", cls)} style={style}>
        {prefix && <span className="ui-input-prefix">{prefix}</span>}
        <input {...r} ref={inner} value={value} onChange={onChange} />
        {allowClear &&
          String(value ?? "").length > 0 &&
          !r.disabled &&
          !r.readOnly && (
            <Act c="ui-input-clear" label="清除" on={clear}>
              <I.X size={13} />
            </Act>
          )}
        {suffix && <span className="ui-input-suffix">{suffix}</span>}
      </span>
    );
  },
);
export function Tabs(p: {
  activeKey?: string;
  onChange?: (k: string) => void;
  items: {
    key: string;
    label: ReactNode;
    children?: ReactNode;
    disabled?: boolean;
  }[];
  keepAlive?: boolean;
  className?: string;
  size?: string;
  "aria-label"?: string;
}) {
  const uid = useId(),
    [inner, setInner] = useState(p.items[0]?.key ?? ""),
    active =
      p.items.find((i) => i.key === (p.activeKey ?? inner)) ?? p.items[0],
    [visited, setVisited] = useState<string[]>(() =>
      active ? [active.key] : [],
    );
  useEffect(() => {
    if (p.keepAlive && active?.key)
      setVisited((prev) =>
        prev.includes(active.key) ? prev : [...prev, active.key],
      );
  }, [p.keepAlive, active?.key]);
  const mountedKeys = useMemo(() => {
    const s = new Set(visited);
    if (active?.key) s.add(active.key);
    return s;
  }, [visited, active?.key]);
  return (
    <div className={cx("ui-tabs", p.className)}>
      <div className="ui-tabs-header">
        <div
          className="ui-tabs-nav"
          role="tablist"
          aria-label={p["aria-label"]}
        >
          {p.items.map((it) => {
            const sel = it.key === active?.key;
            return (
              <Act
                key={it.key}
                id={`${uid}-tab-${it.key}`}
                role="tab"
                aria-selected={sel}
                aria-controls={`${uid}-panel-${it.key}`}
                aria-disabled={it.disabled ? "true" : undefined}
                d={it.disabled}
                c={cx("ui-tab", sel && "is-active")}
                on={() => {
                  if (!it.disabled) {
                    if (p.activeKey === undefined) setInner(it.key);
                    p.onChange?.(it.key);
                  }
                }}
              >
                {it.label}
              </Act>
            );
          })}
        </div>
      </div>
      {p.keepAlive
        ? p.items.map(
            (it) =>
              it.children !== undefined &&
              mountedKeys.has(it.key) && (
                <div
                  key={it.key}
                  className="ui-tabs-panel"
                  role="tabpanel"
                  id={`${uid}-panel-${it.key}`}
                  aria-labelledby={`${uid}-tab-${it.key}`}
                  hidden={it.key !== active?.key}
                >
                  {it.children}
                </div>
              ),
          )
        : active?.children !== undefined && (
            <div
              className="ui-tabs-panel"
              role="tabpanel"
              id={`${uid}-panel-${active.key}`}
              aria-labelledby={`${uid}-tab-${active.key}`}
            >
              {active.children}
            </div>
          )}
    </div>
  );
}
export const Tag = (p: {
  color?: string;
  variant?: string;
  className?: string;
  title?: string;
  children?: ReactNode;
}) => (
  <span
    className={cx(
      "ui-tag",
      p.color && `ui-tag-${p.color}`,
      p.variant && `ui-tag-${p.variant}`,
      p.className,
    )}
    title={p.title}
  >
    {p.children}
  </span>
);
export const Badge = ({
  children,
  tone = "neutral",
  title,
}: {
  children: ReactNode;
  tone?: "neutral" | "warning" | "success" | "info";
  title?: string;
}) => (
  <Tag
    className={`badge badge-${tone}`}
    title={title}
    color={
      tone === "neutral" ? undefined : tone === "info" ? "processing" : tone
    }
  >
    {children}
  </Tag>
);
export function Segmented<T extends string | number = string>(p: {
  value?: T;
  options: (T | { label: ReactNode; value: T; disabled?: boolean })[];
  onChange?: (v: T) => void;
  size?: string;
  className?: string;
  "aria-label"?: string;
}) {
  const uid = useId(),
    list = p.options.map((o) =>
      typeof o === "object" && o !== null
        ? o
        : { label: String(o), value: o, disabled: false },
    ),
    [inner, setInner] = useState<T>(list[0]?.value),
    cur = p.value ?? inner;
  return (
    <div
      className={cx(
        "ui-segmented",
        p.size && `ui-segmented-${p.size}`,
        p.className,
      )}
      role="radiogroup"
      aria-label={p["aria-label"]}
    >
      {list.map((o) => (
        <label
          key={String(o.value)}
          className={cx(
            "ui-segmented-item",
            cur === o.value && "is-selected",
            o.disabled && "is-disabled",
          )}
        >
          <input
            type="radio"
            name={uid}
            value={String(o.value)}
            checked={cur === o.value}
            disabled={o.disabled}
            onChange={() => {
              if (p.value === undefined) setInner(o.value);
              p.onChange?.(o.value);
            }}
          />
          <span>{o.label}</span>
        </label>
      ))}
    </div>
  );
}
export const Card = (p: {
  title?: ReactNode;
  extra?: ReactNode;
  size?: "small" | "default";
  className?: string;
  style?: CSSProperties;
  children?: ReactNode;
}) => (
  <div
    className={cx("ui-card", p.size === "small" && "ui-card-sm", p.className)}
    style={p.style}
  >
    {(p.title || p.extra) && (
      <div className="ui-card-head">
        {p.title && <div className="ui-card-title">{p.title}</div>}
        {p.extra && <div className="ui-card-extra">{p.extra}</div>}
      </div>
    )}
    <div className="ui-card-body">{p.children}</div>
  </div>
);
export function Popover(p: {
  open?: boolean;
  onOpenChange?: (o: boolean) => void;
  title?: ReactNode;
  content?: ReactNode;
  children: ReactElement<{ onClick?: (e: React.MouseEvent) => void }>;
}) {
  const wrap = useRef<HTMLSpanElement>(null),
    [inner, setInner] = useState(false),
    visible = p.open ?? inner;
  const set = (next: boolean) => {
    if (p.open === undefined) setInner(next);
    p.onOpenChange?.(next);
  };
  useEffect(() => {
    if (!visible) return;
    const onDoc = (e: MouseEvent) =>
      !wrap.current?.contains(e.target as Node) && set(false);
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && set(false);
    document.addEventListener("mousedown", onDoc);
    window.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onDoc);
      window.removeEventListener("keydown", onKey);
    };
  }, [visible]);
  return (
    <span ref={wrap} className="ui-popover-wrap">
      {isValidElement(p.children)
        ? cloneElement(p.children, {
            onClick: (e: React.MouseEvent) => {
              p.children.props.onClick?.(e);
              set(!visible);
            },
          })
        : p.children}
      {visible && (
        <div className="ui-popover" role="dialog">
          {p.title && <div className="ui-popover-title">{p.title}</div>}
          <div className="ui-popover-body">{p.content}</div>
        </div>
      )}
    </span>
  );
}
export function Table<T extends object>(p: {
  dataSource: T[];
  columns: {
    title: ReactNode;
    key?: string;
    dataIndex?: keyof T & string;
    align?: "left" | "right" | "center";
    width?: number;
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    render?: (v: any, r: T, i: number) => ReactNode;
    sorter?: (a: T, b: T) => number;
  }[];
  rowKey: (keyof T & string) | ((r: T) => string);
  loading?: boolean;
  pagination?: false | { pageSize?: number; showSizeChanger?: boolean };
  scroll?: { x?: number };
  locale?: { emptyText?: ReactNode };
  size?: string;
  className?: string;
  "aria-label"?: string;
}) {
  const [page, setPage] = useState(1),
    [sort, setSort] = useState<{ key: string; dir: 1 | -1 } | null>(null),
    ps = p.pagination === false ? 0 : (p.pagination?.pageSize ?? 10);
  const sorted = useMemo(() => {
    const col =
      sort && p.columns.find((c) => (c.key ?? c.dataIndex) === sort.key);
    return col?.sorter && sort
      ? [...p.dataSource].sort((a, b) => col.sorter!(a, b) * sort.dir)
      : p.dataSource;
  }, [p.dataSource, p.columns, sort]);
  const pages = ps > 0 ? Math.max(1, Math.ceil(sorted.length / ps)) : 1,
    cur = Math.min(page, pages),
    rows = ps > 0 ? sorted.slice((cur - 1) * ps, cur * ps) : sorted;
  return (
    <div
      className={cx("ui-table-wrap", p.loading && "is-loading", p.className)}
    >
      <div className="ui-table-scroll">
        <table
          className="ui-table"
          aria-label={p["aria-label"]}
          style={p.scroll?.x ? { minWidth: p.scroll.x } : undefined}
        >
          <thead>
            <tr>
              {p.columns.map((c, i) => {
                const k = c.key ?? c.dataIndex ?? String(i);
                return (
                  <th
                    key={k}
                    style={{ textAlign: c.align, width: c.width }}
                    className={c.sorter ? "is-sortable" : undefined}
                    onClick={
                      c.sorter
                        ? () =>
                            setSort((s) =>
                              s?.key === k
                                ? s.dir === 1
                                  ? { key: k, dir: -1 }
                                  : null
                                : { key: k, dir: 1 },
                            )
                        : undefined
                    }
                  >
                    {c.title}
                  </th>
                );
              })}
            </tr>
          </thead>
          <tbody>
            {!rows.length ? (
              <tr>
                <td colSpan={p.columns.length} className="ui-table-empty">
                  {p.locale?.emptyText ?? "暂无数据"}
                </td>
              </tr>
            ) : (
              rows.map((r, i) => (
                <tr
                  key={
                    typeof p.rowKey === "function"
                      ? p.rowKey(r)
                      : String(r[p.rowKey] ?? i)
                  }
                >
                  {p.columns.map((c, j) => {
                    const v = c.dataIndex ? r[c.dataIndex] : undefined;
                    return (
                      <td
                        key={c.key ?? c.dataIndex ?? String(j)}
                        style={{ textAlign: c.align }}
                      >
                        {c.render ? c.render(v, r, i) : (v as ReactNode)}
                      </td>
                    );
                  })}
                </tr>
              ))
            )}
          </tbody>
        </table>
      </div>
      {ps > 0 && pages > 1 && (
        <div className="ui-pagination">
          <Act d={cur <= 1} on={() => setPage(cur - 1)}>
            上一页
          </Act>
          <span>
            {cur} / {pages}
          </span>
          <Act d={cur >= pages} on={() => setPage(cur + 1)}>
            下一页
          </Act>
        </div>
      )}
    </div>
  );
}
export const DataStamp = (p: { date?: string; source?: string }) => (
  <span className="data-stamp">
    <I.Clock3 size={13} aria-hidden="true" />
    {p.date || "时点待补"}
    {p.source && ` · ${p.source}`}
  </span>
);
export function ExternalLink({
  href,
  children,
  ...props
}: AnchorHTMLAttributes<HTMLAnchorElement>) {
  let safeUrl: string | undefined;
  try {
    const url = new URL(href || "");
    if (["https:", "http:"].includes(url.protocol)) safeUrl = url.href;
  } catch {}
  return safeUrl ? (
    <a target="_blank" rel="noreferrer" {...props} href={safeUrl}>
      {children}
    </a>
  ) : (
    <span>{children}</span>
  );
}
export const EmptyState = (p: {
  title: string;
  children?: ReactNode;
  action?: ReactNode;
}) => (
  <div className="empty-state">
    <I.BookOpen size={32} aria-hidden="true" />
    <strong>{p.title}</strong>
    {p.children && <p>{p.children}</p>}
    {p.action}
  </div>
);
export const PageHeader = (p: {
  title: string;
  description?: string;
  action?: ReactNode;
}) => (
  <header className="page-header">
    <div>
      <h1 tabIndex={-1}>{p.title}</h1>
      {p.description && <p>{p.description}</p>}
    </div>
    {p.action && <div className="page-actions">{p.action}</div>}
  </header>
);
export const Skeleton = ({ rows = 4 }: { rows?: number }) => (
  <div className="skeleton-list" role="status" aria-label="正在加载">
    <span className="sr-only">正在加载…</span>
    {Array.from({ length: rows }, (_, i) => (
      <div key={i} className="skeleton" />
    ))}
  </div>
);
export const ApplicationSkeleton = () => (
  <div className="app-skeleton" role="status" aria-label="正在加载投资档案">
    <aside className="skeleton" />
    <div>
      <div className="skeleton skeleton-heading" />
      <Skeleton rows={3} />
    </div>
  </div>
);
const CALLOUT_ICONS = {
  info: I.Info,
  success: I.CheckCircle2,
  warning: I.AlertTriangle,
  danger: I.XCircle,
};
export function Callout({
  tone = "info",
  title,
  children,
  action,
  onClose,
}: {
  tone?: keyof typeof CALLOUT_ICONS;
  title?: string;
  children: ReactNode;
  action?: ReactNode;
  onClose?: () => void;
}) {
  const Icon = CALLOUT_ICONS[tone];
  return (
    <div
      className={`callout callout-${tone}`}
      role={tone === "danger" ? "alert" : "status"}
    >
      <span className="callout-icon" aria-hidden="true">
        <Icon size={18} />
      </span>
      <div className="callout-content">
        {title ? (
          <>
            <div className="callout-title">{title}</div>
            <div className="callout-desc">{children}</div>
          </>
        ) : (
          <div className="callout-title">{children}</div>
        )}
      </div>
      {action && <div className="callout-action">{action}</div>}
      {onClose && (
        <Act c="callout-close" label="关闭提示" on={onClose}>
          <I.X size={16} />
        </Act>
      )}
    </div>
  );
}
export const LoadState = (p: {
  loading: boolean;
  error: string;
  onRetry: () => void;
}) =>
  p.loading ? (
    <Skeleton />
  ) : p.error ? (
    <Callout tone="danger">
      <span>{p.error}</span>
      <Button onClick={p.onRetry}>重新加载</Button>
    </Callout>
  ) : null;
class PageErrorBoundary extends Component<
  { children: ReactNode; onReload: () => void },
  { failed: boolean }
> {
  state = { failed: false };
  static getDerivedStateFromError() {
    return { failed: true };
  }
  render() {
    return !this.state.failed ? (
      this.props.children
    ) : (
      <Callout
        tone="danger"
        action={
          <Button
            onClick={() =>
              window.confirm("重新加载会清除尚未保存的输入，确认继续？") &&
              this.props.onReload()
            }
          >
            重新加载
          </Button>
        }
      >
        页面暂时无法打开，请重新加载后重试。
      </Callout>
    );
  }
}
export const DeferredPage = ({
  children,
  onReload = () => window.location.reload(),
}: {
  children: ReactNode;
  onReload?: () => void;
}) => (
  <PageErrorBoundary onReload={onReload}>
    <Suspense fallback={<Skeleton />}>{children}</Suspense>
  </PageErrorBoundary>
);
export const DisplayPreferences = (
  p: Pick<DisplayPreferenceProps, "pnl" | "theme" | "setPnl" | "setTheme">,
) => (
  <section
    className="panel form-panel"
    id="display-settings"
    data-presentation="true"
  >
    <div className="panel-title">
      <h2>显示偏好</h2>
    </div>
    <div className="form-grid">
      <label>
        <span>外观主题</span>
        <Sel
          v={p.theme}
          on={(v) => p.setTheme(v as ThemePreference)}
          opts={[
            ["system", "跟随系统"],
            ["light", "浅色"],
            ["dark", "深色"],
          ]}
        />
      </label>
      <label>
        <span>涨跌色</span>
        <Sel
          v={p.pnl}
          on={(v) => p.setPnl(v as "cn" | "intl")}
          opts={[
            ["cn", "红涨绿跌"],
            ["intl", "绿涨红跌"],
          ]}
        />
      </label>
    </div>
  </section>
);
export function Money({
  as: El = "span",
  children,
  ...props
}: HTMLAttributes<HTMLElement> & { as?: "span" | "strong" | "td" }) {
  const masked = useContext(AmountPrivacy);
  return (
    <El {...props} data-money>
      <span aria-hidden={masked || undefined} data-money-value>
        {children}
      </span>
      {masked && <span className="sr-only">金额已隐藏</span>}
    </El>
  );
}
export function PrivateNumberInput(
  props: InputProps & { "data-money-input"?: boolean | string },
) {
  const masked = useContext(AmountPrivacy) && !!props["data-money-input"],
    ref = useRef<InputRef>(null);
  const validate = (input: HTMLInputElement) => {
    let msg = "";
    if (masked) {
      const n = document.createElement("input");
      n.type = "number";
      for (const k of ["min", "max", "step"] as const)
        if (props[k] != null) n[k] = String(props[k]);
      n.required = !!props.required;
      n.value = input.value;
      msg = n.value !== input.value ? "请输入有效数字" : n.validationMessage;
    }
    input.setCustomValidity(msg);
  };
  useLayoutEffect(() => {
    if (ref.current?.input) validate(ref.current.input);
  });
  return (
    <Input
      {...props}
      ref={ref}
      type={masked ? "password" : "number"}
      inputMode="decimal"
      autoComplete={masked ? "off" : props.autoComplete}
      onChange={(e) => {
        validate(e.target);
        props.onChange?.(e);
      }}
    />
  );
}
export const NumberField = (p: {
  label: string;
  value: number | string;
  onChange: (v: string) => void;
  prefix?: string;
  suffix?: string;
}) => (
  <label>
    <span>{p.label}</span>
    <div className="input-affix">
      <PrivateNumberInput
        data-money-input={
          /^[A-Z]{3}$/.test(p.prefix || "") || /^[A-Z]{3}$/.test(p.suffix || "")
            ? true
            : undefined
        }
        type="number"
        inputMode="decimal"
        step="any"
        value={p.value}
        onChange={(e) => p.onChange(e.target.value)}
      />
      {(p.suffix || p.prefix) && <i>{p.suffix || p.prefix}</i>}
    </div>
  </label>
);
export function Menu(p: {
  label: string;
  disabled?: boolean;
  items: {
    label: string;
    action: () => void;
    danger?: boolean;
    disabled?: boolean;
  }[];
}) {
  const [open, setOpen] = useState(false),
    root = useRef<HTMLDivElement>(null),
    trigger = useRef<HTMLButtonElement>(null),
    id = useId();
  const close = () => {
    setOpen(false);
    trigger.current?.focus();
  };
  useEffect(() => {
    if (!open) return;
    root.current
      ?.querySelector<HTMLButtonElement>('[role="menuitem"]:not(:disabled)')
      ?.focus();
    const out = (e: PointerEvent) =>
      !root.current?.contains(e.target as Node) && setOpen(false);
    document.addEventListener("pointerdown", out);
    return () => document.removeEventListener("pointerdown", out);
  }, [open]);
  return (
    <div
      className="menu"
      ref={root}
      onClick={(e) => e.stopPropagation()}
      onKeyDown={(e) => {
        if (e.key === "Escape") {
          e.preventDefault();
          e.stopPropagation();
          close();
        } else if (!open && (e.key === "ArrowDown" || e.key === "ArrowUp")) {
          e.preventDefault();
          setOpen(true);
        } else if (
          open &&
          ["ArrowDown", "ArrowUp", "Home", "End"].includes(e.key)
        ) {
          e.preventDefault();
          const btns = Array.from(
            root.current?.querySelectorAll<HTMLButtonElement>(
              '[role="menuitem"]:not(:disabled)',
            ) ?? [],
          );
          const cur = btns.indexOf(document.activeElement as HTMLButtonElement);
          btns[
            e.key === "Home"
              ? 0
              : e.key === "End"
                ? btns.length - 1
                : (cur + (e.key === "ArrowDown" ? 1 : -1) + btns.length) %
                  btns.length
          ]?.focus();
        } else if (e.key === "Tab") setOpen(false);
      }}
    >
      <button
        ref={trigger}
        className="icon-button"
        type="button"
        disabled={p.disabled}
        aria-label={p.label}
        aria-haspopup="menu"
        aria-expanded={open}
        aria-controls={open ? id : undefined}
        onClick={() => setOpen(!open)}
      >
        <I.MoreHorizontal size={18} />
      </button>
      {open && (
        <div className="menu-popover" role="menu" id={id} aria-label={p.label}>
          {p.items.map((it) => (
            <Act
              key={it.label}
              role="menuitem"
              d={it.disabled}
              c={it.danger ? "menu-danger" : ""}
              on={() => {
                close();
                it.action();
              }}
            >
              {it.label}
            </Act>
          ))}
        </div>
      )}
    </div>
  );
}
const DrawerControls = createContext({
  markClean: () => {},
  setBusy: (_b: boolean) => {},
  confirmDiscard: (): boolean => true,
});
export const useDrawerControls = () => useContext(DrawerControls);
export function Drawer(p: {
  title: string;
  subtitle?: string;
  size?: "default" | "wide" | "xl";
  footer?: ReactNode;
  children: ReactNode;
  onClose: () => void;
  busy?: boolean;
  dirty?: boolean;
  resetKey?: unknown;
}) {
  const [nestedBusy, setNestedBusy] = useState(false),
    heading = useId(),
    drafts = useContext(DraftProtection),
    panel = useRef<HTMLDivElement>(null),
    returnFocus = useRef(document.activeElement as HTMLElement | null),
    changed = useRef(false),
    opt = useRef({ onClose: p.onClose, busy: false, dirty: false });
  opt.current = {
    onClose: p.onClose,
    busy: Boolean(p.busy || nestedBusy),
    dirty: Boolean(p.dirty),
  };
  const confirm = () =>
    !(changed.current || opt.current.dirty) ||
    window.confirm("有未保存的修改，确认放弃？");
  const controls = useMemo(
    () => ({
      markClean: () => {
        changed.current = false;
        drafts.clearDraft(heading);
      },
      setBusy: setNestedBusy,
      confirmDiscard: confirm,
    }),
    [drafts, heading],
  );
  useEffect(() => {
    changed.current = false;
    drafts.clearDraft(heading);
    return () => drafts.clearDraft(heading);
  }, [p.resetKey, drafts, heading]);
  const dismiss = () => {
    if (!opt.current.busy && confirm()) opt.current.onClose();
  };
  const close = useRef(dismiss);
  close.current = dismiss;
  useEffect(() => {
    const prev = returnFocus.current,
      ov = document.body.style.overflow;
    const sibs = Array.from(document.body.children).filter(
      (n): n is HTMLElement =>
        n instanceof HTMLElement && n !== panel.current?.parentElement,
    );
    const st = sibs.map((n) => n.inert);
    sibs.forEach((n) => (n.inert = true));
    document.body.style.overflow = "hidden";
    document.body.dataset.drawerOpen = "true";
    panel.current?.querySelector<HTMLElement>("button")?.focus();
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        if (
          (e.target as HTMLElement).closest?.(
            '[role="menu"], [aria-haspopup="menu"][aria-expanded="true"]',
          )
        )
          return;
        e.preventDefault();
        e.stopImmediatePropagation();
        close.current();
      }
      if (e.key !== "Tab") return;
      const ctrls = Array.from(
        panel.current?.querySelectorAll<HTMLElement>(
          'button:not(:disabled), input:not(:disabled), select:not(:disabled), textarea:not(:disabled), a[href], summary, [tabindex="0"]',
        ) ?? [],
      ).filter((n) => !n.closest("[hidden]") && n.getClientRects().length > 0);
      const first = ctrls[0],
        last = ctrls.at(-1);
      if (!first) {
        e.preventDefault();
        panel.current?.focus();
      } else if (
        e.shiftKey &&
        (document.activeElement === first ||
          document.activeElement === panel.current)
      ) {
        e.preventDefault();
        last?.focus();
      } else if (!e.shiftKey && document.activeElement === last) {
        e.preventDefault();
        first.focus();
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => {
      window.removeEventListener("keydown", onKey, true);
      sibs.forEach((n, i) => (n.inert = st[i]));
      document.body.style.overflow = ov;
      delete document.body.dataset.drawerOpen;
      (prev?.isConnected
        ? prev
        : document.querySelector<HTMLElement>(".page-header h1")
      )?.focus({ preventScroll: true });
    };
  }, []);
  return createPortal(
    <div className="drawer-layer">
      <div className="drawer-backdrop" onClick={dismiss} />
      <div
        ref={panel}
        className={`drawer drawer-${p.size ?? "default"}`}
        role="dialog"
        aria-modal="true"
        aria-labelledby={heading}
        data-draft-scope={heading}
        tabIndex={-1}
        onChangeCapture={(e) => {
          const t = e.target as HTMLElement;
          if (
            !t.closest("[data-presentation]") &&
            t.closest("[data-draft-scope]") === panel.current
          ) {
            changed.current = true;
            drafts.markEdited(heading);
          }
        }}
      >
        <header className="drawer-header">
          <div>
            <h2 id={heading}>{p.title}</h2>
            {p.subtitle && <p>{p.subtitle}</p>}
          </div>
          <Button
            type="text"
            icon={<I.X size={20} />}
            aria-label="关闭详情"
            disabled={p.busy || nestedBusy}
            onClick={dismiss}
          />
        </header>
        <DrawerControls.Provider value={controls}>
          <div className="drawer-body">{p.children}</div>
          {p.footer && <footer className="drawer-footer">{p.footer}</footer>}
        </DrawerControls.Provider>
      </div>
    </div>,
    document.body,
  );
}
