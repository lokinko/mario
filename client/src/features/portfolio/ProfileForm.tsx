import { Save } from "lucide-react";
import { saveProfile } from "../../api/portfolio";
import { Button, Callout, NumberField, Sel } from "../../components/ui";
import type * as U from "../../types/user";
const FIELDS: U.ProfileField[] = [
  "monthlyIncome",
  "monthlyExpense",
  "emergencyFund",
  "liabilities",
  "horizonYears",
  "maxDrawdownPct",
];
type ProfileAmount =
  "monthlyIncome" | "monthlyExpense" | "emergencyFund" | "liabilities";
const provided = (p: U.FinancialProfile, k: U.ProfileField) =>
  p.providedFields
    ? p.providedFields.includes(k)
    : p[k] > 0 &&
      !(k === "horizonYears" && p[k] === 5) &&
      !(k === "maxDrawdownPct" && p[k] === 15);
const validProfile = (p: U.FinancialProfile) =>
  [p.monthlyIncome, p.monthlyExpense, p.liabilities, p.emergencyFund].every(
    (v) => Number.isFinite(v) && v >= 0 && v <= 1e15,
  ) &&
  Number.isInteger(p.horizonYears) &&
  p.horizonYears >= 0 &&
  p.horizonYears <= 80 &&
  Number.isFinite(p.maxDrawdownPct) &&
  p.maxDrawdownPct >= 0 &&
  p.maxDrawdownPct <= 100;
export function ProfileForm(p: {
  profile: U.FinancialProfile;
  savedBaseCurrency: string;
  onChange: (p: U.FinancialProfile) => void;
  busy: boolean;
  run: (task: () => Promise<void>) => Promise<void>;
  onUpdate: (s: U.Snapshot) => void;
  onSaved?: () => void;
  flash: (msg: string) => void;
}) {
  const {
    profile,
    savedBaseCurrency,
    onChange: setProfile,
    busy,
    run,
    onUpdate,
    onSaved,
    flash,
  } = p;
  const valid = validProfile(profile);
  const nextProvided = (key: U.ProfileField, val: string) =>
    FIELDS.filter((f) => (f === key ? val !== "" : provided(profile, f)));
  const setAmount = (key: ProfileAmount, val: string) => {
    const exact = profile.exactAmounts ?? {
      monthlyIncome: String(profile.monthlyIncome),
      monthlyExpense: String(profile.monthlyExpense),
      emergencyFund: String(profile.emergencyFund),
      liabilities: String(profile.liabilities),
    };
    setProfile({
      ...profile,
      [key]: Number(val),
      providedFields: nextProvided(key, val),
      exactAmounts: { ...exact, [key]: val || "0" },
    });
  };
  const save = () => {
    if (busy || !valid) return;
    if (
      profile.baseCurrency !== savedBaseCurrency &&
      !window.confirm(
        `币种将从 ${savedBaseCurrency} 改为 ${profile.baseCurrency}，总资产等汇总也会改用该币种，已填金额不会自动换算。继续？`,
      )
    )
      return;
    void run(async () => {
      const snapshot = await saveProfile({
        ...profile,
        providedFields: FIELDS.filter((k) => provided(profile, k)),
      });
      setProfile(snapshot.profile);
      onUpdate(snapshot);
      onSaved?.();
      flash("收支已保存");
    });
  };
  const summaryBits = [
    `记账币种 ${profile.baseCurrency}`,
    provided(profile, "horizonYears")
      ? `期限 ${profile.horizonYears} 年`
      : null,
    provided(profile, "maxDrawdownPct")
      ? `最大回撤 ${profile.maxDrawdownPct}%`
      : null,
  ].filter(Boolean);
  return (
    <section
      className="panel form-panel profile-panel"
      aria-label="收支与风险设置"
    >
      <details className="profile-details">
        <summary className="profile-summary">
          <div className="profile-summary-heading">
            <h2>收入、支出与风险档案</h2>
            <span className="profile-summary-meta">
              {summaryBits.join(" · ")}
            </span>
          </div>
          <span className="profile-summary-action">编辑</span>
        </summary>
        <div className="profile-details-body">
          <div className="profile-currency-row">
            <label>
              <span>记账币种</span>
              <Sel
                label="记账币种"
                v={profile.baseCurrency}
                d={busy}
                on={(v) => setProfile({ ...profile, baseCurrency: v })}
                opts={["CNY", "USD", "HKD", "EUR", "JPY", "GBP"]}
              />
            </label>
          </div>
          {!valid && (
            <Callout tone="warning">
              请核对金额和投资偏好：金额不能为负，投资期限为 0—80 年，回撤为
              0—100%。
            </Callout>
          )}
          <form
            className="portfolio-form"
            onSubmit={(e) => (e.preventDefault(), save())}
          >
            <fieldset className="holding-fields" disabled={busy}>
              <div className="form-grid">
                {(
                  [
                    ["monthlyIncome", "月收入"],
                    ["monthlyExpense", "月支出"],
                    ["liabilities", "负债"],
                    ["emergencyFund", "备用金"],
                  ] as const
                ).map(([k, l]) => (
                  <NumberField
                    key={k}
                    label={l}
                    value={
                      provided(profile, k)
                        ? (profile.exactAmounts?.[k] ?? profile[k])
                        : ""
                    }
                    onChange={(v) => setAmount(k, v)}
                    prefix={profile.baseCurrency}
                  />
                ))}
                {(
                  [
                    ["horizonYears", "投资期限", "年", 5],
                    ["maxDrawdownPct", "可承受最大回撤", "%", 15],
                  ] as const
                ).map(([k, l, suf, def]) => (
                  <NumberField
                    key={k}
                    label={l}
                    suffix={suf}
                    value={provided(profile, k) ? profile[k] : ""}
                    onChange={(v) =>
                      setProfile({
                        ...profile,
                        [k]: v === "" ? def : Number(v),
                        providedFields: nextProvided(k, v),
                      })
                    }
                  />
                ))}
              </div>
              <div className="form-actions">
                <Button
                  type="primary"
                  htmlType="submit"
                  disabled={busy || !valid}
                  icon={<Save size={15} />}
                >
                  {busy ? "保存中…" : "保存收支"}
                </Button>
              </div>
            </fieldset>
          </form>
        </div>
      </details>
    </section>
  );
}
