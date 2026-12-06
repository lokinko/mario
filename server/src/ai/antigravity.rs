//! Native Antigravity model provider backed by the local `agy` CLI.
//! Executes inside an isolated empty temporary directory and never accesses
//! account databases, credentials, or repository files.

use async_trait::async_trait;
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, BufReader},
    process::Command,
    sync::Semaphore,
};

use super::provider::{ChatMessage, ModelCompletion, ModelProvider, ModelUsage, SearchCompletion};
use crate::{
    error::{AppError, AppResult},
    models::{
        connection::{AntigravityModel, AntigravityStatus},
        inference::MODEL_CALL_TIMEOUT,
    },
};

const MODELS_TIMEOUT: Duration = Duration::from_secs(15);
const CACHE_TTL_OK: Duration = Duration::from_secs(60);
const CACHE_TTL_ERR: Duration = Duration::from_secs(10);
const MAX_CONCURRENT_CALLS: usize = 3;
const MAX_STDERR_BYTES: usize = 32 * 1024;

// Keep single argv prompt safely below OS ARG_MAX / MAX_ARG_STRLEN / CreateProcess limits.
#[cfg(windows)]
const MAX_PROMPT_BYTES: usize = 24 * 1024;
#[cfg(target_os = "linux")]
const MAX_PROMPT_BYTES: usize = 112 * 1024;
#[cfg(all(unix, not(target_os = "linux")))]
const MAX_PROMPT_BYTES: usize = 180 * 1024;

#[cfg(windows)]
const BINARY_NAME: &str = "agy.exe";
#[cfg(not(windows))]
const BINARY_NAME: &str = "agy";

struct CachedStatus {
    status: AntigravityStatus,
    expires_at: Instant,
}

fn status_cache() -> &'static Mutex<HashMap<(String, String), CachedStatus>> {
    static CACHE: OnceLock<Mutex<HashMap<(String, String), CachedStatus>>> = OnceLock::new();
    CACHE.get_or_init(Mutex::default)
}

fn concurrency_limiter() -> &'static Arc<Semaphore> {
    static LIMITER: OnceLock<Arc<Semaphore>> = OnceLock::new();
    LIMITER.get_or_init(|| Arc::new(Semaphore::new(MAX_CONCURRENT_CALLS)))
}

/// Resolves the local `agy` CLI path from `MARIO_ANTIGRAVITY_BIN`, `PATH`, or standard user bin dirs.
pub(crate) fn resolve_binary() -> Option<PathBuf> {
    if let Ok(explicit) = std::env::var("MARIO_ANTIGRAVITY_BIN") {
        let trimmed = explicit.trim();
        if !trimmed.is_empty() {
            let path = PathBuf::from(trimmed);
            if path.components().count() > 1 || path.is_absolute() {
                return Some(path);
            }
            if let Some(found) = find_in_path(trimmed) {
                return Some(found);
            }
            return Some(path);
        }
    }

    if let Some(found) = find_in_path(BINARY_NAME) {
        return Some(found);
    }

    if let Some(home) = dirs::home_dir() {
        let candidate = home.join(".local").join("bin").join(BINARY_NAME);
        if candidate.is_file() {
            return Some(candidate);
        }
    }

    #[cfg(unix)]
    {
        for fallback in ["/opt/homebrew/bin/agy", "/usr/local/bin/agy"] {
            let path = PathBuf::from(fallback);
            if path.is_file() {
                return Some(path);
            }
        }
    }

    None
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
        #[cfg(windows)]
        if !name.to_ascii_lowercase().ends_with(".exe") {
            let exe = dir.join(format!("{name}.exe"));
            if exe.is_file() {
                return Some(exe);
            }
        }
    }
    None
}

fn default_model_hint_from_env() -> Option<String> {
    std::env::var("MARIO_ANTIGRAVITY_DEFAULT_MODEL")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| {
            !value.is_empty() && !value.chars().any(|c| c.is_whitespace() || c.is_control())
        })
}

/// Probes local Antigravity availability and returns its cached model catalog.
pub(crate) async fn status() -> AntigravityStatus {
    status_for_binary(resolve_binary(), default_model_hint_from_env()).await
}

#[cfg(test)]
pub(crate) async fn list_models() -> AppResult<Vec<AntigravityModel>> {
    let probed = status().await;
    if probed.available {
        Ok(probed.models)
    } else {
        Err(AppError::Model(probed.error.unwrap_or_else(|| {
            "未检测到可用的本机 Antigravity CLI".into()
        })))
    }
}

async fn status_for_binary(
    binary: Option<PathBuf>,
    default_model_hint: Option<String>,
) -> AntigravityStatus {
    let Some(binary) = binary else {
        return AntigravityStatus {
            available: false,
            default_model: None,
            models: Vec::new(),
            error: Some(
                "未检测到本机 Antigravity CLI（agy），请安装并登录 Antigravity 或通过 Antigravity 插件启动 Mario"
                    .into(),
            ),
        };
    };

    let cache_key = (
        binary.to_string_lossy().into_owned(),
        default_model_hint.clone().unwrap_or_default(),
    );
    if let Some(cached) = status_cache()
        .lock()
        .unwrap()
        .get(&cache_key)
        .filter(|entry| entry.expires_at > Instant::now())
        .map(|entry| entry.status.clone())
    {
        return cached;
    }

    let fresh = probe_models(&binary, default_model_hint.as_deref()).await;
    let ttl = if fresh.available {
        CACHE_TTL_OK
    } else {
        CACHE_TTL_ERR
    };
    status_cache().lock().unwrap().insert(
        cache_key,
        CachedStatus {
            status: fresh.clone(),
            expires_at: Instant::now() + ttl,
        },
    );
    fresh
}

async fn probe_models(binary: &Path, default_model_hint: Option<&str>) -> AntigravityStatus {
    let sandbox = match tempfile::tempdir() {
        Ok(dir) => dir,
        Err(error) => {
            tracing::warn!(%error, "failed to create temp sandbox for agy models");
            return AntigravityStatus {
                available: false,
                default_model: None,
                models: Vec::new(),
                error: Some("无法创建本地临时运行目录".into()),
            };
        }
    };

    let mut command = Command::new(binary);
    command
        .arg("models")
        .current_dir(sandbox.path())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            tracing::warn!(%error, "failed to spawn agy models");
            let message = if error.kind() == std::io::ErrorKind::NotFound {
                "未找到本机 Antigravity CLI（agy）可执行文件，请确认已安装或检查 MARIO_ANTIGRAVITY_BIN"
            } else {
                "无法启动本机 Antigravity CLI（agy），请检查文件权限与运行环境"
            };
            return AntigravityStatus {
                available: false,
                default_model: None,
                models: Vec::new(),
                error: Some(message.into()),
            };
        }
    };

    let output = match tokio::time::timeout(MODELS_TIMEOUT, child.wait_with_output()).await {
        Ok(Ok(output)) => output,
        Ok(Err(error)) => {
            tracing::warn!(%error, "failed waiting for agy models");
            return AntigravityStatus {
                available: false,
                default_model: None,
                models: Vec::new(),
                error: Some("读取本机 Antigravity 模型列表失败".into()),
            };
        }
        Err(_) => {
            return AntigravityStatus {
                available: false,
                default_model: None,
                models: Vec::new(),
                error: Some(
                    "拉取本机 Antigravity 模型列表超时（15 秒），请确认本机 Antigravity 服务正常"
                        .into(),
                ),
            };
        }
    };

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    if !output.status.success() {
        tracing::warn!(
            code = ?output.status.code(),
            stderr = %truncate_log(&stderr),
            "agy models returned non-zero status"
        );
        return AntigravityStatus {
            available: false,
            default_model: None,
            models: Vec::new(),
            error: Some(classify_cli_error(
                &stderr,
                &stdout,
                "获取 Antigravity 模型列表失败",
            )),
        };
    }

    let models = parse_models_output(&stdout, default_model_hint);
    if models.is_empty() {
        tracing::warn!(
            stdout = %truncate_log(&stdout),
            stderr = %truncate_log(&stderr),
            "agy models returned no parseable models"
        );
        return AntigravityStatus {
            available: false,
            default_model: None,
            models: Vec::new(),
            error: Some(
                "未从本机 Antigravity CLI 解析到可用模型，请先在 Antigravity 中完成登录".into(),
            ),
        };
    }

    let default_model = models
        .iter()
        .find(|item| item.is_default)
        .or_else(|| models.first())
        .map(|item| item.model.clone());

    AntigravityStatus {
        available: true,
        default_model,
        models,
        error: None,
    }
}

/// Strips ANSI CSI, OSC, and 2-byte escape sequences from CLI output.
pub(crate) fn strip_ansi(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == 0x1b {
            i += 1;
            if i >= bytes.len() {
                break;
            }
            match bytes[i] {
                // CSI: ESC [ ... final byte 0x40..=0x7e
                b'[' => {
                    i += 1;
                    while i < bytes.len() && !(0x40..=0x7e).contains(&bytes[i]) {
                        i += 1;
                    }
                    if i < bytes.len() {
                        i += 1;
                    }
                }
                // OSC: ESC ] ... BEL or ST (ESC \)
                b']' => {
                    i += 1;
                    while i < bytes.len() {
                        if bytes[i] == 0x07 {
                            i += 1;
                            break;
                        }
                        if bytes[i] == 0x1b && i + 1 < bytes.len() && bytes[i + 1] == b'\\' {
                            i += 2;
                            break;
                        }
                        i += 1;
                    }
                }
                // Two-byte escape sequence
                _ => {
                    i += 1;
                }
            }
            continue;
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Parses `agy models` stdout after stripping ANSI escape codes and `\r` spinner frames.
pub(crate) fn parse_models_output(
    raw: &str,
    default_model_hint: Option<&str>,
) -> Vec<AntigravityModel> {
    let cleaned = strip_ansi(raw);
    let mut seen = HashSet::new();
    let mut models = Vec::new();

    for raw_line in cleaned.split('\n') {
        // Terminal spinners redraw on the same line via '\r'; keep the final visible frame.
        let Some(line) = raw_line
            .split('\r')
            .map(str::trim)
            .rfind(|segment| !segment.is_empty())
        else {
            continue;
        };

        let Some((model_id, rest)) = split_first_whitespace(line) else {
            continue;
        };
        let display_name = rest.trim();
        if display_name.is_empty() || !is_valid_model_id(model_id) {
            continue;
        }
        if !seen.insert(model_id.to_string()) {
            continue;
        }
        models.push(AntigravityModel {
            model: model_id.to_string(),
            display_name: display_name.to_string(),
            is_default: false,
        });
    }

    if let Some(hint) = default_model_hint
        .map(str::trim)
        .filter(|hint| !hint.is_empty())
    {
        if let Some(entry) = models.iter_mut().find(|item| item.model == hint) {
            entry.is_default = true;
            return models;
        }
    }
    if let Some(first) = models.first_mut() {
        first.is_default = true;
    }
    models
}

fn split_first_whitespace(line: &str) -> Option<(&str, &str)> {
    let index = line.find(char::is_whitespace)?;
    Some((&line[..index], &line[index..]))
}

fn is_valid_model_id(token: &str) -> bool {
    if token.len() < 2 || token.len() > 128 {
        return false;
    }
    let Some(first) = token.bytes().next() else {
        return false;
    };
    if !first.is_ascii_alphanumeric() {
        return false;
    }
    if !token
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':' | b'/'))
    {
        return false;
    }
    let lower = token.to_ascii_lowercase();
    !matches!(
        lower.as_str(),
        "model" | "models" | "id" | "name" | "warning:" | "error:" | "usage:" | "fetching"
    ) && !lower.ends_with(':')
}

pub(crate) struct AntigravityProvider {
    model: String,
    events: Option<crate::ports::analysis::EventSender>,
    #[cfg(test)]
    binary_override: Option<PathBuf>,
    #[cfg(test)]
    timeout_override: Option<Duration>,
}

impl AntigravityProvider {
    pub(crate) fn new(model: String) -> AppResult<Self> {
        let model = model.trim().to_string();
        if model.is_empty() {
            return Err(AppError::Validation("请先选择 Antigravity 模型".into()));
        }
        if model.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err(AppError::Validation(
                "Antigravity 模型名称不能包含空格或控制字符".into(),
            ));
        }
        Ok(Self {
            model,
            events: None,
            #[cfg(test)]
            binary_override: None,
            #[cfg(test)]
            timeout_override: None,
        })
    }

    pub(crate) fn with_events(
        mut self,
        events: Option<crate::ports::analysis::EventSender>,
    ) -> Self {
        self.events = events;
        self
    }

    #[cfg(test)]
    fn with_binary(mut self, binary: PathBuf) -> Self {
        self.binary_override = Some(binary);
        self
    }

    #[cfg(test)]
    fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout_override = Some(timeout);
        self
    }

    fn effective_binary(&self) -> AppResult<PathBuf> {
        #[cfg(test)]
        if let Some(binary) = &self.binary_override {
            return Ok(binary.clone());
        }
        resolve_binary().ok_or_else(|| {
            AppError::Model(
                "未检测到本机 Antigravity CLI（agy），请安装并登录 Antigravity 后重试".into(),
            )
        })
    }

    fn effective_timeout(&self) -> Duration {
        #[cfg(test)]
        if let Some(timeout) = self.timeout_override {
            return timeout;
        }
        MODEL_CALL_TIMEOUT
    }

    async fn run_prompt(
        &self,
        messages: Vec<ChatMessage>,
        on_delta: Option<super::streaming::DeltaCallback>,
    ) -> AppResult<ModelCompletion> {
        let binary = self.effective_binary()?;
        let prompt = format_prompt(&messages);
        if prompt.len() > MAX_PROMPT_BYTES {
            return Err(AppError::Model(format!(
                "发送给本机 Antigravity CLI 的上下文长度（{} 字节）超过当前平台命令行参数安全上限（{} 字节），请减少勾选资料或精简研究资料后重试",
                prompt.len(),
                MAX_PROMPT_BYTES
            )));
        }

        let limiter = concurrency_limiter().clone();
        let _permit = match limiter.clone().try_acquire_owned() {
            Ok(permit) => permit,
            Err(_) => {
                super::streaming::status(&self.events, "正在等待本机 Antigravity 模型通道空闲…");
                limiter
                    .acquire_owned()
                    .await
                    .map_err(|_| AppError::Model("Antigravity 并发通道已关闭".into()))?
            }
        };

        let sandbox = tempfile::tempdir().map_err(|error| {
            tracing::warn!(%error, "failed to create temp sandbox for agy prompt");
            AppError::Model("无法创建 Antigravity 临时沙盒目录".into())
        })?;

        let timeout = self.effective_timeout();
        let timeout_arg = format!("{}s", timeout.as_secs().max(1));

        let mut command = Command::new(&binary);
        command
            .arg("--model")
            .arg(&self.model)
            .arg("--disable-slash-commands")
            .arg("--sandbox")
            .arg("--mode")
            .arg("plan")
            .arg("--output-format")
            .arg("stream-json")
            .arg("--print-timeout")
            .arg(&timeout_arg)
            .arg("-p")
            .arg(&prompt)
            .current_dir(sandbox.path())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);

        let mut child = command.spawn().map_err(|error| {
            tracing::warn!(%error, "failed to spawn agy CLI");
            if error.kind() == std::io::ErrorKind::NotFound {
                AppError::Model("未找到本机 Antigravity CLI（agy），请确认已安装并登录".into())
            } else {
                AppError::Model("无法启动本机 Antigravity CLI（agy）进程".into())
            }
        })?;

        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| AppError::Model("无法读取 Antigravity CLI 标准输出".into()))?;
        let stderr = child.stderr.take();
        let stderr_task = tokio::spawn(async move {
            let mut captured = Vec::new();
            if let Some(mut reader) = stderr {
                let mut chunk = [0u8; 4096];
                loop {
                    match reader.read(&mut chunk).await {
                        Ok(0) => break,
                        Ok(n) => {
                            let remaining = MAX_STDERR_BYTES.saturating_sub(captured.len());
                            if remaining > 0 {
                                captured.extend_from_slice(&chunk[..n.min(remaining)]);
                            }
                        }
                        Err(_) => break,
                    }
                }
            }
            String::from_utf8_lossy(&captured).into_owned()
        });

        let execution = async {
            let mut lines = BufReader::new(stdout).lines();
            let mut streamed = String::new();
            let mut usage = ModelUsage::default();
            let mut result_ok = false;
            let mut result_response: Option<String> = None;
            let mut result_error: Option<String> = None;

            while let Some(line) = lines.next_line().await.map_err(|error| {
                tracing::warn!(%error, "failed reading agy stream-json output");
                AppError::Model("读取 Antigravity 流式输出中断".into())
            })? {
                let trimmed = line.trim();
                if trimmed.is_empty() || !trimmed.starts_with('{') {
                    continue;
                }
                let Ok(value) = serde_json::from_str::<Value>(trimmed) else {
                    continue;
                };
                let Some(event) = value.get("event").and_then(Value::as_str) else {
                    continue;
                };
                match event {
                    "step_update" => {
                        let Some(step) = value.get("step_update") else {
                            continue;
                        };
                        if step.get("step_type").and_then(Value::as_str) != Some("agent_response") {
                            continue;
                        }
                        if let Some(delta) = step.get("text_delta").and_then(Value::as_str) {
                            if !delta.is_empty() {
                                streamed.push_str(delta);
                                if let Some(callback) = &on_delta {
                                    callback(delta);
                                }
                            }
                        }
                        extract_usage(step.get("usage"), &mut usage);
                    }
                    "result" => {
                        let payload = value.get("result").unwrap_or(&value);
                        extract_usage(payload.get("usage"), &mut usage);
                        let status = payload
                            .get("status")
                            .and_then(Value::as_str)
                            .unwrap_or_default();
                        if status.eq_ignore_ascii_case("SUCCESS") {
                            result_ok = true;
                            if let Some(response) = payload.get("response").and_then(Value::as_str)
                            {
                                if !response.is_empty() {
                                    result_response = Some(response.to_string());
                                }
                            }
                        } else {
                            let err_text = payload
                                .get("error")
                                .and_then(|err| {
                                    err.as_str()
                                        .or_else(|| err.get("message").and_then(Value::as_str))
                                })
                                .unwrap_or(status);
                            result_error = Some(err_text.to_string());
                        }
                    }
                    _ => {}
                }
            }

            let exit_status = child.wait().await.map_err(|error| {
                tracing::warn!(%error, "failed waiting for agy CLI exit");
                AppError::Model("等待 Antigravity CLI 进程退出失败".into())
            })?;
            let stderr_text = stderr_task.await.unwrap_or_default();

            if let Some(error_text) = result_error {
                tracing::warn!(
                    model = %self.model,
                    error = %truncate_log(&error_text),
                    stderr = %truncate_log(&stderr_text),
                    "agy stream-json returned error result"
                );
                return Err(AppError::Model(classify_cli_error(
                    &error_text,
                    &stderr_text,
                    "Antigravity 模型调用失败",
                )));
            }

            if !exit_status.success() {
                tracing::warn!(
                    model = %self.model,
                    code = ?exit_status.code(),
                    stderr = %truncate_log(&stderr_text),
                    "agy CLI exited with non-zero status"
                );
                return Err(AppError::Model(classify_cli_error(
                    &stderr_text,
                    "",
                    "Antigravity 模型调用失败",
                )));
            }

            let content = if !streamed.trim().is_empty() {
                streamed
            } else if let Some(response) = result_response.filter(|text| !text.trim().is_empty()) {
                if let Some(callback) = &on_delta {
                    callback(&response);
                }
                response
            } else if result_ok {
                return Err(AppError::Model(
                    "Antigravity 模型返回了空响应，请稍后重试".into(),
                ));
            } else {
                return Err(AppError::Model(
                    "Antigravity CLI 未返回完整结果事件，请检查本机 Antigravity 状态后重试".into(),
                ));
            };

            Ok(ModelCompletion {
                content,
                usage,
                request_count: 1,
            })
        };

        tokio::time::timeout(timeout, execution)
            .await
            .map_err(|_| {
                AppError::Model(format!(
                    "Antigravity 模型单次调用超过 {} 秒，已终止子进程；请缩小问题或稍后重试",
                    timeout.as_secs().max(1)
                ))
            })?
    }
}

#[async_trait]
impl ModelProvider for AntigravityProvider {
    async fn search(&self, _messages: Vec<ChatMessage>) -> AppResult<SearchCompletion> {
        Err(AppError::Model(
            "Antigravity 原生 CLI 通道当前仅执行本地无搜索推理，不支持原生网页搜索".into(),
        ))
    }

    async fn complete(&self, messages: Vec<ChatMessage>) -> AppResult<ModelCompletion> {
        self.run_prompt(messages, None).await
    }

    async fn complete_stream(
        &self,
        messages: Vec<ChatMessage>,
        on_delta: super::streaming::DeltaCallback,
    ) -> AppResult<ModelCompletion> {
        self.run_prompt(messages, Some(on_delta)).await
    }

    fn provider_name(&self) -> &str {
        "antigravity"
    }

    fn model_name(&self) -> &str {
        &self.model
    }

    fn accepts_concurrent_calls(&self) -> bool {
        true
    }
}

fn format_prompt(messages: &[ChatMessage]) -> String {
    let mut sections = Vec::with_capacity(messages.len());
    for message in messages {
        let label = match message.role.as_str() {
            "system" => "[系统指令]",
            "assistant" => "[助手]",
            _ => "[用户输入]",
        };
        let sanitized = message.content.replace('\0', " ");
        sections.push(format!("{label}\n{sanitized}"));
    }
    sections.join("\n\n")
}

fn extract_usage(usage_value: Option<&Value>, target: &mut ModelUsage) {
    let Some(usage) = usage_value else {
        return;
    };
    if let Some(input) = usage.get("input_tokens").and_then(Value::as_u64) {
        target.input_tokens = Some(input);
    }
    if let Some(output) = usage.get("output_tokens").and_then(Value::as_u64) {
        target.output_tokens = Some(output);
    }
}

fn classify_cli_error(primary: &str, secondary: &str, fallback: &str) -> String {
    let combined = format!("{primary}\n{secondary}").to_ascii_lowercase();
    if combined.contains("unauthorized")
        || combined.contains("unauthenticated")
        || combined.contains("not logged in")
        || combined.contains("login")
        || combined.contains("auth")
    {
        return "本机 Antigravity 尚未登录或授权已过期，请先在 Antigravity 中登录后重试".into();
    }
    if combined.contains("quota")
        || combined.contains("rate limit")
        || combined.contains("resource_exhausted")
        || combined.contains("429")
    {
        return "Antigravity 模型当前额度或频率受限，请稍后重试或切换其他可用模型".into();
    }
    if combined.contains("timeout") || combined.contains("deadline exceeded") {
        return "Antigravity 模型调用超时，请缩小问题或稍后重试".into();
    }
    if combined.contains("unknown model")
        || combined.contains("model not found")
        || combined.contains("invalid model")
    {
        return "所选 Antigravity 模型当前不可用，请在设置中刷新模型列表后重新选择".into();
    }
    format!("{fallback}，请检查本机 Antigravity 运行状态后重试")
}

fn truncate_log(raw: &str) -> String {
    let stripped = strip_ansi(raw);
    stripped.chars().take(400).collect()
}

#[cfg(test)]
pub(crate) fn clear_cache() {
    status_cache().lock().unwrap().clear();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex as StdMutex;

    #[cfg(unix)]
    fn write_mock_script(dir: &Path, name: &str, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.join(name);
        std::fs::write(
            &path,
            format!("#!/usr/bin/env bash\nset -euo pipefail\n{body}\n"),
        )
        .unwrap();
        let mut perms = std::fs::metadata(&path).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&path, perms).unwrap();
        path
    }

    #[test]
    fn strips_ansi_and_spinner_frames_and_marks_default_model() {
        let raw = "\x1b[?25l\r⠋ Fetching available models...\r⠙ Fetching available models...\r\x1b[2Kgemini-4-neon-high             Gemini 4 Neon (High)\n\x1b[32mclaude-opus-5-5-high\x1b[0m           Claude Opus 5.5 (High)\nclaude-opus-5-5-high           Duplicate Ignored\nwarning: transient notice\n";
        let models = parse_models_output(raw, Some("claude-opus-5-5-high"));
        assert_eq!(
            models,
            vec![
                AntigravityModel {
                    model: "gemini-4-neon-high".into(),
                    display_name: "Gemini 4 Neon (High)".into(),
                    is_default: false,
                },
                AntigravityModel {
                    model: "claude-opus-5-5-high".into(),
                    display_name: "Claude Opus 5.5 (High)".into(),
                    is_default: true,
                },
            ]
        );

        let fallback_default = parse_models_output(raw, Some("non-existent-model"));
        assert!(fallback_default[0].is_default);
        assert!(!fallback_default[1].is_default);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn probe_parses_models_and_caches_per_binary_path() {
        clear_cache();
        let dir = tempfile::tempdir().unwrap();
        let counter = dir.path().join("calls.txt");
        let script = write_mock_script(
            dir.path(),
            "mock-agy",
            &format!(
                r#"echo x >> "{}"
printf '\r⠋ Fetching available models...\r\033[2Kgemini-4-neon-high   Gemini 4 Neon (High)\nclaude-sonnet-5-5-medium   Claude Sonnet 5.5 (Medium)\n'"#,
                counter.display()
            ),
        );

        let first = status_for_binary(Some(script.clone()), None).await;
        assert!(first.available);
        assert_eq!(first.default_model.as_deref(), Some("gemini-4-neon-high"));
        assert_eq!(first.models.len(), 2);
        assert!(first.error.is_none());

        // Second call hits the 60s TTL cache without invoking the CLI again.
        let second = status_for_binary(Some(script.clone()), None).await;
        assert_eq!(second, first);
        let calls = std::fs::read_to_string(&counter).unwrap();
        assert_eq!(calls.lines().count(), 1);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn streams_text_deltas_extracts_usage_and_runs_in_isolated_temp_dir() {
        let dir = tempfile::tempdir().unwrap();
        let cwd_capture = dir.path().join("cwd.txt");
        let args_capture = dir.path().join("args.txt");
        let script = write_mock_script(
            dir.path(),
            "mock-agy-stream",
            &format!(
                r#"pwd > "{}"
printf '%s\n' "$@" > "{}"
echo 'warning: --mode plan has no effect while slash command expansion is disabled.' >&2
echo '{{"event":"init","conversation_id":"conv-1"}}'
echo '{{"event":"step_update","step_update":{{"step_index":0,"state":"DONE","step_type":"user_input"}}}}'
echo '{{"event":"step_update","step_update":{{"step_index":1,"state":"ACTIVE","step_type":"agent_response","text_delta":"第一段"}}}}'
echo '{{"event":"step_update","step_update":{{"step_index":1,"state":"DONE","step_type":"agent_response","text_delta":"第二段","usage":{{"input_tokens":120,"output_tokens":34}}}}}}'
echo '{{"event":"result","result":{{"status":"SUCCESS","response":"第一段第二段","usage":{{"input_tokens":120,"output_tokens":35}}}}}}'"#,
                cwd_capture.display(),
                args_capture.display()
            ),
        );

        let provider = AntigravityProvider::new("gemini-4-neon-high".into())
            .unwrap()
            .with_binary(script);
        let deltas = Arc::new(StdMutex::new(Vec::<String>::new()));
        let captured = deltas.clone();
        let completion = provider
            .complete_stream(
                vec![
                    ChatMessage::system("仅输出测试回复"),
                    ChatMessage::user("请回答"),
                ],
                Box::new(move |chunk: &str| captured.lock().unwrap().push(chunk.to_string())),
            )
            .await
            .unwrap();

        assert_eq!(completion.content, "第一段第二段");
        assert_eq!(completion.usage.input_tokens, Some(120));
        assert_eq!(completion.usage.output_tokens, Some(35));
        assert_eq!(completion.request_count, 1);
        assert_eq!(*deltas.lock().unwrap(), vec!["第一段", "第二段"]);

        // Subprocess ran in a clean temp dir rather than the repo working tree.
        let ran_cwd = std::fs::read_to_string(&cwd_capture).unwrap();
        assert_ne!(
            PathBuf::from(ran_cwd.trim()),
            std::env::current_dir().unwrap()
        );
        let args = std::fs::read_to_string(&args_capture).unwrap();
        assert!(args.contains("--disable-slash-commands"));
        assert!(args.contains("--sandbox"));
        assert!(args.contains("stream-json"));
        assert!(args.contains("gemini-4-neon-high"));

        // Search must honestly report unsupported rather than fabricating web verification.
        assert!(provider
            .search(vec![ChatMessage::user("test")])
            .await
            .is_err());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn maps_error_result_empty_response_and_oversized_prompt_safely() {
        let dir = tempfile::tempdir().unwrap();
        let error_script = write_mock_script(
            dir.path(),
            "mock-agy-err",
            r#"echo '{"event":"result","result":{"status":"ERROR","error":"internal stack /Users/secret/file.go:42: quota exceeded"}}'"#,
        );
        let err = AntigravityProvider::new("gemini-4-neon-high".into())
            .unwrap()
            .with_binary(error_script)
            .complete(vec![ChatMessage::user("hello")])
            .await
            .unwrap_err()
            .to_string();
        assert!(err.contains("额度"));
        assert!(!err.contains("/Users/secret/file.go"));

        let empty_script = write_mock_script(
            dir.path(),
            "mock-agy-empty",
            r#"echo '{"event":"result","result":{"status":"SUCCESS","response":"   "}}'"#,
        );
        let empty_err = AntigravityProvider::new("gemini-4-neon-high".into())
            .unwrap()
            .with_binary(empty_script)
            .complete(vec![ChatMessage::user("hello")])
            .await
            .unwrap_err()
            .to_string();
        assert!(empty_err.contains("空响应"));

        // Oversized prompt hits platform ARG_MAX guard before spawning any subprocess.
        let huge = "x".repeat(MAX_PROMPT_BYTES + 1024);
        let arg_err = AntigravityProvider::new("gemini-4-neon-high".into())
            .unwrap()
            .with_binary(dir.path().join("never-spawned"))
            .complete(vec![ChatMessage::user(huge)])
            .await
            .unwrap_err()
            .to_string();
        assert!(arg_err.contains("命令行参数安全上限"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn timeout_and_drop_immediately_terminate_child_process() {
        let dir = tempfile::tempdir().unwrap();
        let pid_file = dir.path().join("child.pid");
        let slow_script = write_mock_script(
            dir.path(),
            "mock-agy-slow",
            &format!(r#"echo $$ > "{}" && exec sleep 30"#, pid_file.display()),
        );

        let provider = AntigravityProvider::new("gemini-4-neon-high".into())
            .unwrap()
            .with_binary(slow_script.clone())
            .with_timeout(Duration::from_millis(250));
        let err = provider
            .complete(vec![ChatMessage::user("wait")])
            .await
            .unwrap_err()
            .to_string();
        assert!(err.contains("已终止子进程"));

        tokio::time::sleep(Duration::from_millis(120)).await;
        if let Ok(pid_str) = std::fs::read_to_string(&pid_file) {
            if let Ok(pid) = pid_str.trim().parse::<libc::pid_t>() {
                // kill(pid, 0) must fail with ESRCH once killed by kill_on_drop.
                let alive = unsafe { libc::kill(pid, 0) == 0 };
                assert!(!alive, "child process {pid} survived timeout");
            }
        }

        // Dropping an in-flight future (simulating cancelled SSE stream) also kills the child.
        let _ = std::fs::remove_file(&pid_file);
        let provider = AntigravityProvider::new("gemini-4-neon-high".into())
            .unwrap()
            .with_binary(slow_script)
            .with_timeout(Duration::from_secs(10));
        let handle = tokio::spawn(async move {
            let _ = provider
                .complete(vec![ChatMessage::user("cancel me")])
                .await;
        });
        for _ in 0..40 {
            if pid_file.exists() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        assert!(pid_file.exists(), "child script never started");
        let pid: libc::pid_t = std::fs::read_to_string(&pid_file)
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        handle.abort();
        let _ = handle.await;
        tokio::time::sleep(Duration::from_millis(120)).await;
        let alive = unsafe { libc::kill(pid, 0) == 0 };
        assert!(!alive, "child process {pid} survived stream cancellation");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn resolves_binary_from_mario_antigravity_bin_env() {
        static ENV_GUARD: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
        let _guard = ENV_GUARD
            .get_or_init(|| tokio::sync::Mutex::new(()))
            .lock()
            .await;
        let previous = std::env::var_os("MARIO_ANTIGRAVITY_BIN");
        let dir = tempfile::tempdir().unwrap();
        let script = write_mock_script(
            dir.path(),
            "env-agy",
            r#"printf 'gemini-4-neon-low   Gemini 4 Neon (Low)\n'"#,
        );
        std::env::set_var("MARIO_ANTIGRAVITY_BIN", &script);
        clear_cache();
        let resolved = resolve_binary();
        let models = list_models().await.unwrap();
        match previous {
            Some(val) => std::env::set_var("MARIO_ANTIGRAVITY_BIN", val),
            None => std::env::remove_var("MARIO_ANTIGRAVITY_BIN"),
        }
        clear_cache();
        assert_eq!(resolved.as_deref(), Some(script.as_path()));
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].model, "gemini-4-neon-low");
    }
}
