import { useCallback, useEffect, useRef, useState } from "react";
import { LoaderCircle, RefreshCw } from "lucide-react";
import {
  getAntigravityStatus,
  type AntigravityStatus,
} from "../../api/settings";
import { Badge } from "../../components/Badge";

export function AntigravityModelSelect({
  value,
  disabled,
  onChange,
}: {
  value: string;
  disabled: boolean;
  onChange: (value: string) => void;
}) {
  const [status, setStatus] = useState<AntigravityStatus | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");

  const requestIdRef = useRef(0);
  const valueRef = useRef(value);
  const onChangeRef = useRef(onChange);
  valueRef.current = value;
  onChangeRef.current = onChange;

  const loadStatus = useCallback(async () => {
    const requestId = ++requestIdRef.current;
    setLoading(true);
    setError("");
    try {
      const next = await getAntigravityStatus();
      if (requestIdRef.current !== requestId) return;
      setStatus(next);
      if (next.available && next.models.length > 0 && !valueRef.current) {
        const preferred =
          (next.defaultModel &&
            next.models.find((item) => item.model === next.defaultModel)
              ?.model) ||
          next.models.find((item) => item.isDefault)?.model ||
          next.models[0].model;
        if (preferred) onChangeRef.current(preferred);
      }
    } catch (nextError) {
      if (requestIdRef.current !== requestId) return;
      setStatus(null);
      setError(
        nextError instanceof Error ? nextError.message : String(nextError),
      );
    } finally {
      if (requestIdRef.current === requestId) setLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadStatus();
    return () => {
      requestIdRef.current += 1;
    };
  }, [loadStatus]);

  const models = status?.models ?? [];
  const available = !!status?.available && models.length > 0;
  const selected = models.find((item) => item.model === value);

  return (
    <div className="account-model-picker">
      <div className="account-model-actions">
        <Badge tone={loading ? "info" : available ? "success" : "warning"}>
          {loading
            ? "检查中"
            : available
              ? "Antigravity 已就绪"
              : "未检测到 Antigravity"}
        </Badge>
        <button
          type="button"
          className="secondary"
          disabled={disabled || loading}
          onClick={() => void loadStatus()}
        >
          {loading ? (
            <LoaderCircle size={14} className="spin" />
          ) : (
            <RefreshCw size={14} />
          )}
          刷新模型列表
        </button>
      </div>
      <label>
        <span>模型名称</span>
        <select
          aria-label="模型名称"
          value={value}
          disabled={disabled || loading || !available}
          onChange={(event) => onChange(event.target.value)}
        >
          <option value="" disabled>
            {loading ? "正在获取 Antigravity 模型…" : "请选择模型"}
          </option>
          {value && !selected && (
            <option value={value} disabled>
              {value}（已保存，待确认可用）
            </option>
          )}
          {models.map((item) => (
            <option key={item.model} value={item.model}>
              {item.displayName}
              {item.isDefault ? " · 默认" : ""}
            </option>
          ))}
        </select>
      </label>
      {!loading && (!available || error) && (
        <small className="account-model-hint">
          {error ||
            status?.error ||
            "当前未检测到可用的本机 Antigravity 模型目录。"}
          {
            " 请确认本机已安装并登录 agy CLI，或通过 Antigravity 插件启动 Mario 后点击「刷新模型列表」。"
          }
        </small>
      )}
    </div>
  );
}
