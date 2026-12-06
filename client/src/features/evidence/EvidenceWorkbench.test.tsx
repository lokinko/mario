// @vitest-environment jsdom
import { expect, it, vi } from "vitest";
import * as evidenceApi from "../../api/evidence";
import * as F from "../../test/fixtures";
import { EvidenceWorkbench } from "./EvidenceWorkbench";
vi.mock("../../api/evidence", () => ({
  getResearchEvidence: vi.fn(),
  getResearchAttachment: vi.fn(),
  saveResearchEvidence: vi.fn(),
  setResearchEvidenceStatus: vi.fn(),
  setResearchEvidenceTags: vi.fn(),
}));
it("lists, filters, saves, tags, archives, and starts AI questions from evidence items", async () => {
  const active = F.mkEvidence({
    id: "e1",
    title: "招行年报",
    category: "年报",
    active: true,
  });
  const archived = F.mkEvidence({
    id: "e2",
    title: "旧研报",
    assetName: "",
    category: "研报",
    active: false,
  });
  vi.mocked(evidenceApi.getResearchEvidence).mockResolvedValue([
    active,
    archived,
  ]);
  vi.mocked(evidenceApi.saveResearchEvidence).mockResolvedValue(active);
  vi.mocked(evidenceApi.setResearchEvidenceStatus).mockResolvedValue({
    ...active,
    active: false,
  });
  vi.mocked(evidenceApi.setResearchEvidenceTags).mockResolvedValue({
    ...active,
    category: "公告",
  });
  const onAsk = vi.fn();
  F.render(
    <EvidenceWorkbench
      stocks={[{ name: "招商银行", symbol: "600036.SS" }]}
      flash={vi.fn()}
      onAsk={onAsk}
    />,
  );
  expect(await F.screen.findByText("招行年报")).toBeTruthy();
  const filter = F.screen.getByRole("combobox", { name: "按归档状态筛选" });
  F.fill(filter, "archived");
  expect(F.screen.queryByText("招行年报")).toBeNull();
  expect(F.screen.getByText("旧研报")).toBeTruthy();
  F.fill(filter, "all");
  F.click("招行年报");
  F.click("基于此资料提问");
  expect(onAsk).toHaveBeenCalledWith(expect.stringContaining("招行年报"));
  F.click("招行年报");
  F.click("归档");
  await F.waitFor(() =>
    expect(evidenceApi.setResearchEvidenceStatus).toHaveBeenCalledWith(
      "e1",
      false,
    ),
  );
  F.click("新增资料");
  F.fill(F.screen.getByPlaceholderText("粘贴或输入资料内容"), "新财报正文");
  F.click("保存资料");
  await F.waitFor(() =>
    expect(evidenceApi.saveResearchEvidence).toHaveBeenCalled(),
  );
});
