export type ThemePreference = "system" | "light" | "dark";

export interface DisplayPreferenceProps {
  pnl: "cn" | "intl";
  maskAmounts: boolean;
  theme: ThemePreference;
  setPnl: (pnl: "cn" | "intl") => void;
  setMaskAmounts: (mask: boolean) => void;
  setTheme: (theme: ThemePreference) => void;
}
export function DisplayPreferences({
  pnl,
  theme,
  setPnl,
  setTheme,
}: Pick<DisplayPreferenceProps, "pnl" | "theme" | "setPnl" | "setTheme">) {
  return (
    <section
      className="panel form-panel display-preferences"
      id="display-settings"
      aria-label="显示偏好"
      data-presentation="true"
    >
      <div className="form-grid display-preferences-grid">
        <label>
          <span>外观主题</span>
          <select
            value={theme}
            onChange={(event) =>
              setTheme(event.target.value as ThemePreference)
            }
          >
            <option value="system">跟随系统</option>
            <option value="light">浅色</option>
            <option value="dark">深色</option>
          </select>
        </label>
        <label>
          <span>涨跌色</span>
          <select
            value={pnl}
            onChange={(event) => setPnl(event.target.value as "cn" | "intl")}
          >
            <option value="cn">红涨绿跌</option>
            <option value="intl">绿涨红跌</option>
          </select>
        </label>
      </div>
    </section>
  );
}
