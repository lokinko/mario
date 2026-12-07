import { WalletCards, ChartNoAxesCombined, Newspaper } from "lucide-react";

export type View = "watch" | "dailyReview" | "facts" | "settings";

export const views: View[] = ["watch", "dailyReview", "facts", "settings"];

export function initialView(): View {
  const candidate = window.location.hash.replace("#", "") as View;
  if (views.includes(candidate)) return candidate;
  return "watch";
}

export const navGroups: {
  caption: string;
  items: { id: View; label: string; icon: typeof WalletCards }[];
}[] = [
  {
    caption: "资产",
    items: [{ id: "facts", label: "我的情况", icon: WalletCards }],
  },
  {
    caption: "决策",
    items: [
      { id: "dailyReview", label: "每日复盘", icon: Newspaper },
      { id: "watch", label: "买点观察", icon: ChartNoAxesCombined },
    ],
  },
];

export const mobileTabs: (typeof navGroups)[number]["items"] = [
  { id: "dailyReview", label: "复盘", icon: Newspaper },
  { id: "watch", label: "观察", icon: ChartNoAxesCombined },
  { id: "facts", label: "资产", icon: WalletCards },
];

export const viewLabels: Record<View, string> = {
  dailyReview: "每日复盘",
  watch: "买点观察",
  facts: "我的情况",
  settings: "设置",
};
