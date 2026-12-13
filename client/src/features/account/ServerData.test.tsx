// @vitest-environment jsdom
import { expect, it, vi } from "vitest";
import * as accountApi from "../../api/account";
import { saveTextDownload } from "../../lib/download";
import * as F from "../../test/fixtures";
import { ServerData } from "./ServerData";
vi.mock("../../api/account", () => ({
  exportData: vi.fn(),
  importData: vi.fn(),
  prepareDataReplacement: vi.fn(),
  probeService: vi.fn(),
}));
vi.mock("../../lib/download", () => ({
  saveTextDownload: vi.fn().mockResolvedValue(undefined),
}));
const payload = JSON.stringify({ schemaVersion: 34, tables: [] });
const pick = () =>
  F.fireEvent.change(F.screen.getByLabelText("选择 JSON 文件"), {
    target: {
      files: [{ size: payload.length, text: () => Promise.resolve(payload) }],
    },
  });
it("exports backup, imports into empty account, and refuses overwrite if pre-backup fails", async () => {
  const data = { schemaVersion: 34, tables: [] } as never;
  vi.mocked(accountApi.exportData).mockResolvedValue(data);
  vi.mocked(accountApi.importData).mockResolvedValue({ ok: true } as never);
  vi.mocked(accountApi.prepareDataReplacement).mockResolvedValue({
    data,
    replace: vi.fn().mockResolvedValue({ ok: true }),
  });
  vi.spyOn(window, "confirm").mockReturnValue(true);
  const onRestore = vi.fn().mockResolvedValue(undefined);
  F.render(
    <ServerData
      flash={vi.fn()}
      onRestore={onRestore}
      autoState={{ phase: "synced", message: "已同步" }}
      onRetryAuto={vi.fn()}
    />,
  );
  F.click(/导出我的数据/);
  await F.waitFor(() => expect(saveTextDownload).toHaveBeenCalled());
  pick();
  F.fireEvent.click(
    await F.screen.findByRole("button", { name: /导入|确认导入/ }),
  );
  await F.waitFor(() => expect(accountApi.importData).toHaveBeenCalled());
  expect(onRestore).toHaveBeenCalled();
  vi.mocked(saveTextDownload).mockRejectedValueOnce(new Error("disk full"));
  F.click("覆盖当前账号", "radio");
  pick();
  F.fireEvent.click(await F.screen.findByRole("checkbox"));
  F.click("确认覆盖导入");
  expect(await F.screen.findByText(/disk full/)).toBeTruthy();
});
