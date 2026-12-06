//! Shared SSE wire decoder, URL/citation helpers, and streaming draft projection.
use crate::{models::inference::AnalysisEvent, ports::analysis::EventSender, AppError, AppResult};
pub type DeltaCallback = Box<dyn Fn(&str) + Send + Sync>;
pub(crate) fn status(sender: &Option<EventSender>, message: impl Into<String>) {
    if let Some(s) = sender {
        let _ = s.try_send(AnalysisEvent::Status {
            message: message.into(),
        });
    }
}
pub(crate) fn is_safe_http_url(url: &str) -> bool {
    url.len() <= 8192
        && reqwest::Url::parse(url).is_ok_and(|u| {
            matches!(u.scheme(), "http" | "https")
                && u.host_str().is_some()
                && u.username().is_empty()
                && u.password().is_none()
        })
}
pub(crate) fn citation_claim(text: &str, start: usize, end: usize) -> String {
    let prefix: String = text
        .chars()
        .skip(start.saturating_sub(2000))
        .take(start.min(2000))
        .collect();
    let para = prefix.rsplit('\n').next().unwrap_or_default().trim();
    if !para.is_empty() {
        return para.to_owned();
    }
    text.chars()
        .skip(start)
        .take(end.saturating_sub(start).min(2000))
        .collect::<String>()
        .trim()
        .to_owned()
}
// Bounded SSE decoder: decodes UTF-8 only on complete lines (`\n`, `\r`, `\r\n`), strips initial BOM.
st! { pub(crate) struct SseDecoder { line: Vec<u8>, data: String, has_data: bool, skip_lf: bool, first_line: bool, wire_bytes: usize, events: usize, max_event: usize, max_wire: usize, max_events: usize, err_msg: &'static str } }
impl Default for SseDecoder {
    fn default() -> Self {
        Self::with_limits(
            4 * 1024 * 1024,
            usize::MAX,
            usize::MAX,
            "流式响应过大或编码无效",
        )
    }
}
impl SseDecoder {
    pub fn with_limits(
        max_event: usize,
        max_wire: usize,
        max_events: usize,
        err_msg: &'static str,
    ) -> Self {
        Self {
            line: Vec::new(),
            data: String::new(),
            has_data: false,
            skip_lf: false,
            first_line: false,
            wire_bytes: 0,
            events: 0,
            max_event,
            max_wire,
            max_events,
            err_msg,
        }
    }
    pub fn feed(&mut self, bytes: &[u8]) -> AppResult<Vec<String>> {
        self.wire_bytes = self.wire_bytes.saturating_add(bytes.len());
        reject!(self.wire_bytes > self.max_wire, Model, self.err_msg);
        let mut out = Vec::new();
        for &b in bytes {
            if self.skip_lf {
                self.skip_lf = false;
                if b == b'\n' {
                    continue;
                }
            }
            if matches!(b, b'\n' | b'\r') {
                self.skip_lf = b == b'\r';
                let line = std::mem::take(&mut self.line);
                self.push_line(&line, &mut out)?;
            } else {
                reject!(self.line.len() >= self.max_event, Model, self.err_msg);
                self.line.push(b);
            }
        }
        Ok(out)
    }
    fn push_line(&mut self, bytes: &[u8], out: &mut Vec<String>) -> AppResult<()> {
        let mut line =
            std::str::from_utf8(bytes).map_err(|_| AppError::Model(self.err_msg.into()))?;
        if !self.first_line {
            self.first_line = true;
            line = line.strip_prefix('\u{feff}').unwrap_or(line);
        }
        if line.is_empty() {
            if self.has_data {
                self.events += 1;
                reject!(self.events > self.max_events, Model, self.err_msg);
                out.push(std::mem::take(&mut self.data));
                self.has_data = false;
            }
        } else if let Some(d) = line.strip_prefix("data:") {
            let d = d.strip_prefix(' ').unwrap_or(d);
            let extra = usize::from(self.has_data);
            reject!(
                d.len().saturating_add(extra) > self.max_event.saturating_sub(self.data.len()),
                Model,
                self.err_msg
            );
            if self.has_data {
                self.data.push('\n');
            }
            self.data.push_str(d);
            self.has_data = true;
        }
        Ok(())
    }
}
pub(crate) fn draft_report(raw: &str) -> String {
    let (mut result, mut key) = (String::new(), String::new());
    let mut chars = raw.char_indices().peekable();
    while let Some((start, ch)) = chars.next() {
        if ch != '"' {
            continue;
        }
        let (mut end, mut closed) = (raw.len(), false);
        while let Some((i, c)) = chars.next() {
            if c == '\\' {
                chars.next();
            } else if c == '"' {
                end = i;
                closed = true;
                break;
            }
        }
        let enc = &raw[start + 1..end];
        let val = (enc.len().saturating_sub(12)..=enc.len())
            .rev()
            .filter(|i| enc.is_char_boundary(*i))
            .find_map(|cut| serde_json::from_str::<String>(&format!("\"{}\"", &enc[..cut])).ok())
            .unwrap_or_default();
        if closed && raw[end + 1..].trim_start().starts_with(':') {
            key = val;
            if let Some(title) = match key.as_str() {
                "suggestions" => Some("建议"),
                "question" => Some("追问"),
                _ => None,
            } {
                if !result.is_empty() {
                    result.push_str("\n\n");
                }
                result.push_str(title);
            }
        } else if matches!(
            key.as_str(),
            "answer" | "action" | "why" | "unlessWhen" | "question"
        ) && !val.is_empty()
        {
            if !result.is_empty() {
                result.push('\n');
            }
            result.push_str(&val);
        }
    }
    result
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_fragmented_utf8_crlf_multiline_and_comments() {
        let mut d = SseDecoder::default();
        let mut evs = Vec::new();
        for b in "\u{feff}: ping\r\n\r\ndata: 中文\r\ndata: two\r\n\r\n".as_bytes() {
            evs.extend(d.feed(&[*b]).unwrap());
        }
        assert_eq!(evs, vec!["中文\ntwo"]);
    }
}
