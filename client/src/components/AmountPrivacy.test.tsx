// @vitest-environment jsdom
import { useState } from "react";
import { afterEach, expect, it } from "vitest";
import { useDisplayPreferences } from "../app/useDisplayPreferences";
import * as F from "../test/fixtures";
import { AmountPrivacy, Money, PrivateNumberInput } from "./ui";
afterEach(() => {
  localStorage.clear();
  document.documentElement.removeAttribute("data-mask-amounts");
  delete document.documentElement.dataset.pnl;
});
function Portfolio() {
  const display = useDisplayPreferences();
  const [amount, setAmount] = useState("1234.5678");
  return (
    <AmountPrivacy.Provider value={display.maskAmounts}>
      <button onClick={() => display.setMaskAmounts(!display.maskAmounts)}>
        切换金额显示
      </button>
      <table>
        <tbody>
          <tr>
            <th>市值</th>
            <Money as="td">{amount}</Money>
            <td>数量 12 · 占比 3%</td>
          </tr>
        </tbody>
      </table>
      <label>
        当前金额
        <PrivateNumberInput
          data-money-input
          value={amount}
          onChange={(e) => setAmount(e.target.value)}
          min={0}
          max={10000}
          step="any"
          required
        />
      </label>
      <label>
        数量
        <PrivateNumberInput value="12" readOnly />
      </label>
    </AmountPrivacy.Provider>
  );
}
it("hides the accessible amount while preserving quantities, labels and live updates", () => {
  F.render(<Portfolio />);
  expect(F.screen.getByRole("row", { name: /1234\.5678/ })).toBeTruthy();
  F.click("切换金额显示");
  expect(F.screen.queryByRole("row", { name: /1234\.5678/ })).toBeNull();
  expect(
    F.screen.getByRole("row", { name: "市值 金额已隐藏 数量 12 · 占比 3%" }),
  ).toBeTruthy();
  const input = F.screen.getByLabelText<HTMLInputElement>("当前金额");
  expect(input.type).toBe("password");
  expect(F.screen.getByLabelText<HTMLInputElement>("数量").type).toBe("number");
  F.fill(input, "9876.54321");
  expect(F.screen.queryByRole("row", { name: /9876\.54321/ })).toBeNull();
  expect(input.value).toBe("9876.54321");
  F.click("切换金额显示");
  expect(input.type).toBe("number");
  expect(input.value).toBe("9876.54321");
  expect(F.screen.getByRole("row", { name: /9876\.54321/ })).toBeTruthy();
  expect(F.screen.queryByText("金额已隐藏")).toBeNull();
});
it("protects newly mounted amounts when the saved preference is hidden", () => {
  localStorage.setItem("mario.display", JSON.stringify({ maskAmounts: true }));
  const view = F.render(<Portfolio />);
  expect(F.screen.queryByRole("row", { name: /1234\.5678/ })).toBeNull();
  expect(F.screen.getByLabelText<HTMLInputElement>("当前金额").type).toBe(
    "password",
  );
  F.act(() => view.unmount());
  F.render(<Portfolio />);
  expect(F.screen.getByRole("cell", { name: "金额已隐藏" })).toBeTruthy();
});
it("keeps native numeric validation in masked inputs and restores it on reveal", () => {
  F.render(<Portfolio />);
  F.click("切换金额显示");
  const input = F.screen.getByLabelText<HTMLInputElement>("当前金额");
  for (const value of ["-1", "10001", "abc", " ", ""]) {
    F.fill(input, value);
    expect(input.checkValidity(), value).toBe(false);
  }
  F.fill(input, "0.000123456789");
  expect(input.checkValidity()).toBe(true);
  expect(input.value).toBe("0.000123456789");
  F.click("切换金额显示");
  expect(input.checkValidity()).toBe(true);
  expect(input.value).toBe("0.000123456789");
});
