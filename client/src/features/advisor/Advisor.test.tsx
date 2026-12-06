// @vitest-environment jsdom
import { beforeEach, expect, it, vi } from "vitest";
import * as analysisApi from "../../api/analysis";
import * as memoryApi from "../../api/memory";
import * as settingsApi from "../../api/settings";
import * as F from "../../test/fixtures";
import type * as A from "../../types/ai";
import { Advisor } from "./Advisor";
vi.mock("../../api/analysis", () => ({
  getAnalysis: vi.fn(),
  getAnalysisHistory: vi.fn().mockResolvedValue([]),
  previewAnalysis: vi.fn(),
  runAnalysis: vi.fn(),
}));
vi.mock("../../api/settings", () => ({
  getAnalysisSettings: vi.fn(),
  saveAnalysisSettings: vi.fn(),
}));
vi.mock("../../api/memory", () => ({
  getMemory: vi.fn(),
  dreamMemory: vi.fn(),
  setMemoryStatus: vi.fn(),
  deleteMemory: vi.fn(),
}));
const pv = {
  contextRevision: "rev-1",
  model: "gpt-5.4",
  generatedAt: "2026-11-16T00:00:00Z",
  groups: [],
  payload: {},
  localOnly: [],
} as unknown as A.AnalysisPreview;
const res = {
  id: "a-1",
  answer: "先明确你的资金使用时间。",
  createdAt: "2026-11-16T00:00:00Z",
  workflowTrace: { evidenceCatalog: [] },
} as unknown as A.AnalysisResult;
beforeEach(() => {
  vi.mocked(analysisApi.getAnalysisHistory).mockResolvedValue([]);
  vi.mocked(settingsApi.getAnalysisSettings).mockResolvedValue(
    F.analysisSettings,
  );
  vi.mocked(settingsApi.saveAnalysisSettings).mockImplementation(
    async (s) => s,
  );
  vi.mocked(analysisApi.previewAnalysis).mockResolvedValue(pv);
  vi.mocked(memoryApi.getMemory).mockResolvedValue({
    items: [],
    dream: {},
    pendingAnalyses: 0,
    dreamDue: false,
  } as never);
});
it("streams draft, replaces with validated report, and opens history/context preview", async () => {
  vi.mocked(analysisApi.runAnalysis).mockImplementation(async (_r, onEvent) => {
    onEvent?.({ type: "status", message: "正在汇总…" });
    onEvent?.({ type: "draft", proposal: "DIRECT", answer: "草稿内容" });
    return res;
  });
  vi.mocked(analysisApi.getAnalysisHistory).mockResolvedValue([
    {
      id: "h-1",
      question: "旧问题",
      createdAt: "2026-11-16T00:00:00Z",
    } as never,
  ]);
  vi.mocked(analysisApi.getAnalysis).mockResolvedValue({
    ...res,
    id: "h-1",
    question: "旧问题",
  } as unknown as A.StoredAnalysis);
  F.render(<Advisor model={F.mkModel()} onOpenSettings={vi.fn()} />);
  F.fill("输入问题", "组合集中度如何？");
  F.click("发送");
  expect(await F.screen.findByText("先明确你的资金使用时间。")).toBeTruthy();
  F.click("历史对话");
  F.fireEvent.click(await F.screen.findByText("旧问题"));
  await F.waitFor(() =>
    expect(analysisApi.getAnalysis).toHaveBeenCalledWith("h-1"),
  );
  F.click(/上下文资料/);
  expect(
    await F.screen.findByRole("dialog", { name: "上下文资料与发送预览" }),
  ).toBeTruthy();
});
it("stops an active stream cleanly and disables web search for openai-chat", async () => {
  let rejectStream!: (e: Error) => void;
  vi.mocked(analysisApi.runAnalysis).mockImplementation(
    (_r, onEvent, signal) =>
      new Promise((_resolve, reject) => {
        rejectStream = reject;
        onEvent?.({ type: "draft", proposal: "DIRECT", answer: "部分草稿" });
        signal?.addEventListener("abort", () =>
          reject(new DOMException("Aborted", "AbortError")),
        );
      }),
  );
  const { rerender } = F.render(
    <Advisor model={F.mkModel()} onOpenSettings={vi.fn()} />,
  );
  F.fill("输入问题", "分析");
  F.click("发送");
  expect(await F.screen.findByText("部分草稿")).toBeTruthy();
  F.click("停止生成");
  expect(F.screen.getAllByText(/已停止/).length).toBeGreaterThan(0);
  rejectStream(new Error("late"));
  rerender(
    <Advisor
      model={F.mkModel({ provider: "openai-chat" })}
      onOpenSettings={vi.fn()}
    />,
  );
  expect(F.btn("联网搜索", "switch").disabled).toBe(true);
});
it("accepts pendingQuestion only when active and triggers memory dreaming when due", async () => {
  const onAccepted = vi.fn();
  vi.mocked(analysisApi.runAnalysis).mockResolvedValue(res);
  vi.mocked(memoryApi.getMemory).mockResolvedValue({
    items: [],
    dream: {},
    pendingAnalyses: 3,
    dreamDue: true,
  } as never);
  vi.mocked(memoryApi.dreamMemory).mockResolvedValue({} as never);
  const props = {
    model: F.mkModel(),
    onOpenSettings: vi.fn(),
    pendingQuestion: { id: 1, question: "研究分红" },
    onQuestionAccepted: onAccepted,
  };
  const { rerender } = F.render(<Advisor {...props} active={false} />);
  expect(onAccepted).not.toHaveBeenCalled();
  rerender(<Advisor {...props} active={true} />);
  await F.waitFor(() => expect(onAccepted).toHaveBeenCalledWith(1));
  expect(
    (F.screen.getByLabelText("输入问题") as HTMLTextAreaElement).value,
  ).toBe("研究分红");
  F.click("发送");
  await F.waitFor(() => expect(memoryApi.dreamMemory).toHaveBeenCalledOnce());
});
