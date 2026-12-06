//! Public statutory corporate announcements owned by the market domain.
ce! { pub enum AnnouncementImportance { High, Medium, Normal } }
dto! {
    #[derive(PartialEq, Eq)] pub struct OfficialAnnouncement { pub id: String, pub symbol: String, pub stock_name: String, pub title: String, pub category: String, pub published_on: String, pub published_at: String, pub source_name: String, pub source_url: String, pub importance: AnnouncementImportance }
    #[derive(Default, PartialEq, Eq)] pub struct AnnouncementSnapshot { #[serde(default)] pub announcements: Vec<OfficialAnnouncement>, #[serde(default)] pub attempted_at: Option<String>, #[serde(default)] pub fetched_at: Option<String>, #[serde(default)] pub refresh_failed: bool }
}
/// Deterministic category and importance classifier for statutory A-share announcements.
pub(crate) fn classify_announcement(title: &str) -> (&'static str, AnnouncementImportance) {
    let t = title.trim();
    const RULES: &[(&str, AnnouncementImportance, &str)] = &[
        ("分红派息", AnnouncementImportance::High, "利润分配|权益分派|分红派息|中期分红|特别分红"),
        ("定期报告与业绩", AnnouncementImportance::High, "年度报告|半年度报告|第一季度报告|第三季度报告|业绩预告|业绩快报|业绩说明会"),
        ("股份变动与回购", AnnouncementImportance::High, "回购股份|增持|减持"),
        ("重大事项", AnnouncementImportance::High, "重大资产重组|要约收购|停牌|复牌|风险提示|立案|处罚|退市"),
        ("公司治理与经营", AnnouncementImportance::Medium, "董事会|股东大会|监事会|对外投资|担保|关联交易|可转债|股权激励|高管|董事长|总经理|中标|合同|经营数据|产销快报|投资者关系"),
    ];
    RULES
        .iter()
        .find(|(_, _, kws)| kws.split('|').any(|k| t.contains(k)))
        .map(|&(cat, imp, _)| (cat, imp))
        .unwrap_or(("法定公告", AnnouncementImportance::Normal))
}
