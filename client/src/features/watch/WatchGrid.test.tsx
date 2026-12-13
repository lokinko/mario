// @vitest-environment jsdom
import { beforeEach, expect, it, vi } from "vitest";
import * as api from "../../api/watch";
import { Drawer } from "../../components/ui";
import * as F from "../../test/fixtures";
import { WatchGridEditor } from "./WatchGrid";
vi.mock("../../api/watch", async (orig) => ({
  ...(await orig<typeof api>()),
  previewWatchGrid: vi.fn(),
}));
beforeEach(() => {
  vi.mocked(api.previewWatchGrid).mockResolvedValue({
    topPrice: "11.00",
    levels: [
      {
        price: "11.00",
        side: "sell",
        targetAmount: "5000.00",
        shares: 400,
        amount: "4400.00",
        cumulativeAmount: null,
        budgetPct: null,
      },
      {
        price: "8.33",
        side: "buy",
        targetAmount: "120000.00",
        shares: 14400,
        amount: "119952.00",
        cumulativeAmount: "119952.00",
        budgetPct: "119.9520",
      },
    ],
    scenarios: [
      {
        deepestPrice: "8.33",
        investedAmount: "119952.00",
        budgetPct: "119.9520",
        boughtShares: 14400,
        averageCost: "8.3300",
        baseProfit: "24048.00",
        baseReturnPct: "20.0480",
        soldShares: 400,
        remainingShares: 14000,
        saleProceeds: "4400.00",
        topProfit: "38448.00",
        topReturnPct: "32.0528",
      },
    ],
  });
});
const mount = (
  dividend: number | null,
  onSave: (p: api.WatchGridPlan | null) => Promise<boolean>,
) =>
  F.render(
    <Drawer title="网格" onClose={() => {}}>
      <WatchGridEditor
        plan={undefined}
        dividend={dividend}
        close={10}
        busy={false}
        onEdited={() => {}}
        onCancel={() => {}}
        onSave={onSave}
      />
    </Drawer>,
  );
it("generates/converts grid levels, previews returns, converts size units, and blocks invalid levels", async () => {
  const onSave = vi.fn().mockResolvedValue(false);
  const { unmount } = mount(0.5, onSave);
  for (const [k, v] of [
    ["标的配置金额（元）", "100000"],
    ["每档相差 %", "10"],
    ["向下档数", "1"],
    ["向上档数", "1"],
    ["每档买入 占配置 %", "120"],
    ["每档卖出 占配置 %", "5"],
  ])
    F.fill(k, v);
  F.click("生成网格");
  F.fill("第 2 档股息率", "6");
  expect(
    (F.screen.getByLabelText("第 2 档价格") as HTMLInputElement).value,
  ).toBe("8.33");
  expect((await F.screen.findAllByText("14,400 股")).length).toBeGreaterThan(0);
  F.click("保存");
  expect(onSave).toHaveBeenCalledWith(
    expect.objectContaining({ basePrice: "10.00", sizeUnit: "budgetPct" }),
  );
  unmount();
  const onSave2 = vi.fn().mockResolvedValue(false);
  mount(null, onSave2);
  F.fill("标的配置金额（元）", "20000");
  F.click(/添加/);
  F.fill("第 1 档价格", "10");
  F.fill("第 1 档规模", "25");
  F.fill("规模单位", "amount");
  expect(
    (F.screen.getByLabelText("第 1 档规模") as HTMLInputElement).value,
  ).toBe("5000");
  F.click("保存");
  expect(F.screen.getByRole("alert").textContent).toContain("不等于基准价");
  expect(onSave2).not.toHaveBeenCalled();
});
