//! The fund archive is distinct from stock dividends; a missing table is not "no splits".
use super::{bad, ensure_ok, parse_ratio_split, AppResult, BTreeMap, NaiveDate, SplitEvent};
use chrono::Datelike;
use quick_xml::{events::Event, Reader};
pub(super) fn parse(html: &str, code: &str, today: NaiveDate) -> AppResult<Vec<SplitEvent>> {
    let title = html
        .split_once("<title>")
        .and_then(|(_, s)| s.split_once("</title>"))
        .map(|(t, _)| t)
        .ok_or_else(bad)?;
    ensure_ok!(title.contains(&format!("({code})基金分红送配")));
    let (_, section) = html.split_once("拆分详情</label>").ok_or_else(bad)?;
    let table = &section[section.find("<table").ok_or_else(bad)?..];
    let end = table.find("</table>").ok_or_else(bad)? + "</table>".len();
    let (mut reader, mut rows, mut row, mut cell) = (
        Reader::from_str(&table[..end]),
        Vec::new(),
        Vec::new(),
        None::<String>,
    );
    loop {
        match reader.read_event().map_err(|_| bad())? {
            Event::Start(e) => match e.name().as_ref() {
                b"table" | b"thead" | b"tbody" | b"tr" => {}
                b"td" | b"th" if cell.is_none() => cell = Some(String::new()),
                _ => return Err(bad()),
            },
            Event::Text(e) => {
                let t = e.decode().map_err(|_| bad())?;
                if let Some(c) = &mut cell {
                    c.push_str(&t);
                } else {
                    ensure_ok!(t.trim().is_empty());
                }
            }
            Event::End(e) => match e.name().as_ref() {
                b"td" | b"th" => row.push(cell.take().ok_or_else(bad)?.trim().to_owned()),
                b"tr" => rows.push(std::mem::take(&mut row)),
                b"table" | b"thead" | b"tbody" => {}
                _ => return Err(bad()),
            },
            Event::Eof => break,
            _ => return Err(bad()),
        }
    }
    ensure_ok!(
        rows.first()
            .map(|r| r.iter().map(String::as_str).collect::<Vec<_>>())
            == Some(vec!["年份", "拆分折算日", "拆分类型", "拆分折算比例"])
            && rows.len() >= 2
    );
    if rows.len() == 2
        && rows[1].len() == 1
        && matches!(rows[1][0].as_str(), "暂无拆分信息!" | "暂无拆分信息！")
    {
        return Ok(Vec::new());
    }
    let mut splits = BTreeMap::new();
    for r in rows.into_iter().skip(1) {
        ensure_ok!(r.len() == 4 && !r[2].is_empty());
        let day: NaiveDate = r[1].parse().map_err(|_| bad())?;
        ensure_ok!(r[0] == format!("{}年", day.year()) && r[1] == day.to_string());
        ensure_ok!(splits.insert(day, parse_ratio_split(day, &r[3])?).is_none());
    }
    Ok(splits
        .into_iter()
        .filter(|(d, _)| *d <= today)
        .map(|(_, s)| s)
        .collect())
}
