// @vitest-environment jsdom
import { expect, it, vi } from "vitest";
import * as api from "../../api/methodology";
import * as F from "../../test/fixtures";
import { InvestmentMethodology } from "./InvestmentMethodology";
vi.mock("../../api/methodology", () => ({
  getInvestmentMethodology: vi.fn(),
  saveInvestmentMethodology: vi.fn(),
}));
const stored = {
  prompt: "先核对现金流，再比较方案",
  defaultPrompt: "初始方法论",
  maxLength: 4000,
};
const mount = (flash = vi.fn(), onSaved = vi.fn()) =>
  F.render(
    <InvestmentMethodology
      onEdited={vi.fn()}
      flash={flash}
      onSaved={onSaved}
    />,
  );
it("edits the full saved prompt, preserves a failed draft and saves a retry", async () => {
  vi.mocked(api.getInvestmentMethodology).mockResolvedValue(stored);
  vi.mocked(api.saveInvestmentMethodology)
    .mockRejectedValueOnce(new Error("保存冲突，请重新核对"))
    .mockImplementationOnce(async (prompt) => ({ ...stored, prompt }));
  const [flash, onSaved] = [vi.fn(), vi.fn()];
  mount(flash, onSaved);
  const ed = (await F.screen.findByLabelText(
    "投资方法论正文",
  )) as HTMLTextAreaElement;
  expect(ed.value).toBe(stored.prompt);
  F.fill(ed, "优先解释费用，并比较保持不动");
  F.click("保存投资方法论");
  expect((await F.screen.findByRole("alert")).textContent).toContain(
    "保存冲突",
  );
  expect(ed.value).toBe("优先解释费用，并比较保持不动");
  expect(onSaved).not.toHaveBeenCalled();
  F.click("保存投资方法论");
  await F.waitFor(() => expect(onSaved).toHaveBeenCalledTimes(1));
  expect(api.saveInvestmentMethodology).toHaveBeenLastCalledWith(ed.value);
  expect(flash).toHaveBeenCalledTimes(1);
  expect(F.btn("保存投资方法论").disabled).toBe(true);
});
it("loads a template only into the draft and rejects blank or oversized text", async () => {
  vi.mocked(api.getInvestmentMethodology).mockResolvedValue(stored);
  mount();
  const ed = (await F.screen.findByLabelText(
    "投资方法论正文",
  )) as HTMLTextAreaElement;
  vi.spyOn(window, "confirm").mockReturnValue(true);
  F.click("使用初始范本");
  expect(ed.value).toBe(stored.defaultPrompt);
  expect(api.saveInvestmentMethodology).not.toHaveBeenCalled();
  for (const value of ["  \n", "中".repeat(4001)]) {
    F.fill(ed, value);
    expect(F.btn("保存投资方法论").disabled).toBe(true);
    expect(F.screen.getByRole("alert")).toBeTruthy();
  }
});
it("retries a failed load without submitting a replacement prompt", async () => {
  vi.mocked(api.getInvestmentMethodology)
    .mockRejectedValueOnce(new Error("读取失败"))
    .mockResolvedValueOnce(stored);
  mount();
  await F.screen.findByRole("alert");
  expect(F.screen.queryByLabelText("投资方法论正文")).toBeNull();
  F.click("重新加载");
  await F.screen.findByLabelText("投资方法论正文");
  expect(api.saveInvestmentMethodology).not.toHaveBeenCalled();
});
