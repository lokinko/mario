// @vitest-environment jsdom
import { expect, it, vi } from "vitest";
import * as settingsApi from "../../api/settings";
import { DisplayPreferences } from "../../components/DisplayPreferences";
import * as F from "../../test/fixtures";
import { ModelSettings } from "./ModelSettings";
vi.mock("../../api/settings", () => ({
  getServerModels: vi.fn().mockResolvedValue({
    models: ["site-model", "site-alt"],
    defaultModel: "site-model",
  }),
  fetchAccountModels: vi
    .fn()
    .mockResolvedValue({ models: ["claude-fixture", "gpt-5.4"] }),
  getAntigravityStatus: vi.fn().mockResolvedValue({
    available: true,
    defaultModel: "gemini-4-neon-high",
    models: [
      {
        model: "gemini-4-neon-high",
        displayName: "Gemini 4 Neon (High)",
        isDefault: true,
      },
      {
        model: "claude-opus-5-5-high",
        displayName: "Claude Opus 5.5 (High)",
        isDefault: false,
      },
    ],
    error: null,
  }),
  getAnalysisSettings: vi.fn().mockResolvedValue(null),
  saveAnalysisSettings: vi.fn(),
  saveModelConfig: vi
    .fn()
    .mockImplementation(async (input) => ({ ...input, hasApiKey: true })),
  deleteModelKey: vi.fn(),
  testModelConnection: vi.fn(),
}));
const existing = {
  provider: "openai-responses" as const,
  baseUrl: "https://api.openai.com/v1",
  model: "existing-model",
  hasApiKey: true,
};
it("fetches provider models, supports custom endpoints/models, and locks during connection test", async () => {
  const onUpdate = vi.fn();
  F.render(
    <ModelSettings model={existing} onUpdate={onUpdate} flash={vi.fn()} />,
  );
  expect(
    [...(F.screen.getByLabelText("模型接口") as HTMLSelectElement).options].map(
      (o) => o.value,
    ),
  ).toEqual([
    "openai-chat",
    "openai-responses",
    "anthropic",
    "codex-bridge",
    "antigravity",
  ]);
  F.fill("模型接口", "anthropic");
  F.fill("API Key", "test-key");
  F.click("获取可用模型");
  await F.screen.findByRole("option", { name: "claude-fixture" });
  F.fill("模型名称", "claude-fixture");
  F.click("保存配置");
  await F.waitFor(() => expect(onUpdate).toHaveBeenCalled());
  expect(settingsApi.saveModelConfig).toHaveBeenCalledWith({
    source: "account",
    provider: "anthropic",
    baseUrl: "https://api.anthropic.com/v1",
    model: "claude-fixture",
    apiKey: "test-key",
  });
  let failTest!: (e: Error) => void;
  vi.mocked(settingsApi.testModelConnection).mockReturnValueOnce(
    new Promise((_, r) => {
      failTest = r;
    }),
  );
  F.click("测试已保存连接");
  expect(F.btn("保存配置").disabled).toBe(true);
  failTest(new Error("连接失败"));
  expect((await F.screen.findByRole("alert")).textContent).toContain(
    "连接失败",
  );
});
it("switches to Antigravity native provider without API key or base URL, saves selection, and tests saved connection", async () => {
  vi.mocked(settingsApi.testModelConnection).mockResolvedValue({
    ok: true,
    model: "claude-opus-5-5-high",
    latencyMs: 320,
  });
  const onUpdate = vi.fn();
  const { rerender } = F.render(
    <ModelSettings model={existing} onUpdate={onUpdate} flash={vi.fn()} />,
  );
  F.fill("模型接口", "antigravity");
  expect(F.screen.queryByLabelText("API Base URL")).toBeNull();
  expect(F.screen.queryByLabelText("API Key")).toBeNull();
  await F.screen.findByRole("option", { name: "Gemini 4 Neon (High) · 默认" });
  expect((F.screen.getByLabelText("模型名称") as HTMLSelectElement).value).toBe(
    "gemini-4-neon-high",
  );
  F.fill("模型名称", "claude-opus-5-5-high");
  F.click("保存配置");
  await F.waitFor(() => expect(onUpdate).toHaveBeenCalled());
  expect(settingsApi.saveModelConfig).toHaveBeenCalledWith({
    source: "account",
    provider: "antigravity",
    baseUrl: "antigravity://local",
    model: "claude-opus-5-5-high",
    apiKey: undefined,
  });
  rerender(
    <ModelSettings
      model={{
        source: "account",
        provider: "antigravity",
        baseUrl: "antigravity://local",
        model: "claude-opus-5-5-high",
        hasApiKey: true,
      }}
      onUpdate={onUpdate}
      flash={vi.fn()}
    />,
  );
  expect(F.screen.queryByRole("button", { name: "移除密钥" })).toBeNull();
  F.click("测试已保存连接");
  expect(
    await F.screen.findByText(/claude-opus-5-5-high · 320 ms/),
  ).toBeTruthy();
});
it("manages server model selection without leaking personal keys or copying site models", async () => {
  F.render(
    <ModelSettings
      model={{
        ...existing,
        source: "server",
        model: "site-model",
        serverModel: "site-model",
      }}
      onUpdate={vi.fn()}
      flash={vi.fn()}
    />,
  );
  expect(F.screen.queryByLabelText("API Key")).toBeNull();
  await F.screen.findByRole("option", { name: "site-alt" });
  F.fill("站点模型", "site-alt");
  F.click("保存配置");
  await F.waitFor(() =>
    expect(settingsApi.saveModelConfig).toHaveBeenCalledWith(
      expect.objectContaining({
        source: "server",
        model: "site-alt",
        apiKey: undefined,
      }),
    ),
  );
  F.fill("调用方式", "account");
  expect((F.screen.getByLabelText("模型名称") as HTMLSelectElement).value).toBe(
    "",
  );
  F.cleanup();
  F.render(
    <ModelSettings
      model={{ ...existing, source: "server", model: "", hasApiKey: false }}
      onUpdate={vi.fn()}
      flash={vi.fn()}
    />,
  );
  expect(F.screen.getByText(/站点 OpenAI 暂未启用/)).toBeTruthy();
});
it("avoids duplicate tab headings and groups display preferences with account settings", () => {
  const setPnl = vi.fn();
  const setTheme = vi.fn();
  F.render(
    <ModelSettings
      model={existing}
      accountSettings={<div data-testid="account-block">账号区</div>}
      displaySettings={
        <DisplayPreferences
          pnl="cn"
          theme="system"
          setPnl={setPnl}
          setTheme={setTheme}
        />
      }
      onUpdate={vi.fn()}
      flash={vi.fn()}
    />,
  );
  expect(F.screen.getAllByRole("tab").map((tab) => tab.textContent)).toEqual([
    "模型连接",
    "账号与数据",
  ]);
  expect(F.screen.queryByRole("heading", { name: "模型连接" })).toBeNull();
  expect(F.screen.getByRole("region", { name: "模型连接" })).toBeTruthy();
  F.click("账号与数据", "tab");
  expect(F.screen.getByTestId("account-block")).toBeTruthy();
  expect(F.screen.queryByRole("heading", { name: "显示偏好" })).toBeNull();
  expect(F.screen.getByRole("region", { name: "显示偏好" })).toBeTruthy();
  F.fill("外观主题", "dark");
  F.fill("涨跌色", "intl");
  expect(setTheme).toHaveBeenCalledWith("dark");
  expect(setPnl).toHaveBeenCalledWith("intl");
});
