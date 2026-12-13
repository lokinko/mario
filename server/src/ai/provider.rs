use crate::error::{AppError, AppResult};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
st! {
    #[derive(Debug, Clone, Default, Serialize, Deserialize)] pub struct ModelUsage { pub input_tokens: Option<u64>, pub output_tokens: Option<u64> }
    #[derive(Debug, Clone)] pub struct ModelCompletion { pub content: String }
    #[derive(Debug, Clone, Serialize, Deserialize)] pub struct ChatMessage { pub role: String, pub content: String }
}
impl ChatMessage {
    pub fn system(content: impl Into<String>) -> Self {
        Self {
            role: "system".into(),
            content: content.into(),
        }
    }
    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: "user".into(),
            content: content.into(),
        }
    }
}
pub(crate) type DeltaCallback = Box<dyn Fn(&str) + Send + Sync>;
#[async_trait]
pub trait ModelProvider: Send + Sync {
    async fn search(&self, _messages: Vec<ChatMessage>) -> AppResult<SearchCompletion> {
        Err(AppError::Model("当前模型未实现原生网页搜索".into()))
    }
    async fn complete(&self, messages: Vec<ChatMessage>) -> AppResult<ModelCompletion>;
    fn model_name(&self) -> &str;
}
st! {
    #[derive(Debug, Clone, Serialize, Deserialize)] pub struct SearchSource { pub url: String, pub title: String, pub claim: String, pub original: bool }
    #[derive(Debug, Clone, Default, Serialize, Deserialize)] pub struct SearchCompletion { pub api_calls: usize, pub content: String, pub usage: ModelUsage, pub sources: Vec<SearchSource>, pub search_calls: usize, pub warnings: Vec<String> }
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
