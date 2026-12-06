// @vitest-environment jsdom
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { AntigravityModelSelect } from "./AntigravityModelSelect";
import * as settingsApi from "../../api/settings";

vi.mock("../../api/settings", () => ({
  getAntigravityStatus: vi.fn(),
}));

afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});

it("renders available Antigravity models and auto-selects the default model when empty", async () => {
  vi.mocked(settingsApi.getAntigravityStatus).mockResolvedValue({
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
  });
  const onChange = vi.fn();

  render(
    <AntigravityModelSelect value="" disabled={false} onChange={onChange} />,
  );

  expect(screen.getByText("检查中")).toBeTruthy();
  await screen.findByText("Antigravity 已就绪");
  expect(
    screen.getByRole("option", { name: "Gemini 4 Neon (High) · 默认" }),
  ).toBeTruthy();
  expect(
    screen.getByRole("option", { name: "Claude Opus 5.5 (High)" }),
  ).toBeTruthy();
  expect(onChange).toHaveBeenCalledWith("gemini-4-neon-high");
});

it("keeps an unlisted saved model visible and supports manual refresh without stale overwrites", async () => {
  let resolveFirst!: (value: settingsApi.AntigravityStatus) => void;
  let resolveSecond!: (value: settingsApi.AntigravityStatus) => void;
  vi.mocked(settingsApi.getAntigravityStatus)
    .mockReturnValueOnce(
      new Promise((resolve) => {
        resolveFirst = resolve;
      }),
    )
    .mockReturnValueOnce(
      new Promise((resolve) => {
        resolveSecond = resolve;
      }),
    );

  const onChange = vi.fn();
  render(
    <AntigravityModelSelect
      value="saved-custom-model"
      disabled={false}
      onChange={onChange}
    />,
  );

  // Resolve initial request first so refresh button is enabled, then trigger refresh.
  resolveFirst({
    available: true,
    defaultModel: "gemini-4-neon-low",
    models: [
      {
        model: "gemini-4-neon-low",
        displayName: "Gemini 4 Neon (Low)",
        isDefault: true,
      },
    ],
    error: null,
  });
  await screen.findByRole("option", {
    name: "saved-custom-model（已保存，待确认可用）",
  });
  expect(onChange).not.toHaveBeenCalled();

  fireEvent.click(screen.getByRole("button", { name: "刷新模型列表" }));
  resolveSecond({
    available: true,
    defaultModel: "claude-sonnet-5-5-high",
    models: [
      {
        model: "claude-sonnet-5-5-high",
        displayName: "Claude Sonnet 5.5 (High)",
        isDefault: true,
      },
    ],
    error: null,
  });

  await screen.findByRole("option", {
    name: "Claude Sonnet 5.5 (High) · 默认",
  });
  expect(settingsApi.getAntigravityStatus).toHaveBeenCalledTimes(2);
  expect(onChange).not.toHaveBeenCalled();
});

it("shows unavailable badge and guidance when agy CLI is unavailable or request fails", async () => {
  vi.mocked(settingsApi.getAntigravityStatus).mockResolvedValueOnce({
    available: false,
    defaultModel: null,
    models: [],
    error: "未检测到本机 agy CLI",
  });

  const { unmount } = render(
    <AntigravityModelSelect value="" disabled={false} onChange={vi.fn()} />,
  );
  await screen.findByText("未检测到 Antigravity");
  expect(screen.getByText(/未检测到本机 agy CLI/)).toBeTruthy();
  expect(screen.getByText(/agy CLI/)).toBeTruthy();
  expect(
    (screen.getByLabelText("模型名称") as HTMLSelectElement).disabled,
  ).toBe(true);
  unmount();

  vi.mocked(settingsApi.getAntigravityStatus).mockRejectedValueOnce(
    new Error("网络请求超时"),
  );
  render(
    <AntigravityModelSelect value="" disabled={false} onChange={vi.fn()} />,
  );
  await waitFor(() =>
    expect(screen.getByText("未检测到 Antigravity")).toBeTruthy(),
  );
  expect(screen.getByText(/网络请求超时/)).toBeTruthy();
});
