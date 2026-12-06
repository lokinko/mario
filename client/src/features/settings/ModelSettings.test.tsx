// @vitest-environment jsdom
import { expect, it, vi } from "vitest";
import * as settingsApi from "../../api/settings";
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
  ).toEqual(["openai-chat", "openai-responses", "anthropic", "codex-bridge"]);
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
