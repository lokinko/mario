use crate::models::research::{ResearchAttachment, ResearchAttachmentInput};
use crate::{AppError, AppResult};
use base64::{engine::general_purpose::STANDARD, Engine};
use quick_xml::{events::Event, Reader};
use std::io::{Cursor, Read};
pub const MAX_FILES: usize = 5;
pub const MAX_BYTES: usize = 5 * 1024 * 1024;
pub(crate) const MAX_TEXT_CHARS: usize = 20_000;
pub fn decode(input: &ResearchAttachmentInput) -> AppResult<Vec<u8>> {
    reject!(
        input.name.trim().is_empty()
            || input.name.chars().count() > 240
            || input
                .name
                .chars()
                .any(|c| c.is_control() || matches!(c, '/' | '\\')),
        "附件文件名无效"
    );
    reject!(
        input.data_base64.len() > MAX_BYTES.div_ceil(3) * 4,
        "附件总大小不能超过 5 MB"
    );
    let bytes = STANDARD
        .decode(&input.data_base64)
        .map_err(|_| AppError::Validation("附件内容编码无效".into()))?;
    reject!(bytes.len() > MAX_BYTES, "附件总大小不能超过 5 MB");
    Ok(bytes)
}
pub fn validate(inputs: &[ResearchAttachmentInput]) -> AppResult<()> {
    reject!(inputs.len() > MAX_FILES, "每条资料最多附带 5 个文件");
    let mut total = 0;
    for input in inputs {
        total += decode(input)?.len();
        reject!(total > MAX_BYTES, "附件总大小不能超过 5 MB");
    }
    Ok(())
}
pub fn prepare(input: &ResearchAttachmentInput) -> AppResult<ResearchAttachment> {
    let bytes = decode(input)?;
    let extension = input
        .name
        .rsplit('.')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let extracted = match extension.as_str() {
        "txt" | "md" | "csv" | "tsv" | "json" | "log" => decode_text(&bytes),
        "pdf" => std::panic::catch_unwind(|| pdf_extract::extract_text_from_mem(&bytes))
            .ok()
            .and_then(Result::ok),
        "docx" => docx_text(&bytes).ok(),
        _ => None,
    };
    let (extracted_text, extraction_note) = match extracted {
        Some(text) if !text.trim().is_empty() => {
            let truncated = text.chars().count() > MAX_TEXT_CHARS;
            (
                text.chars().take(MAX_TEXT_CHARS).collect(),
                if truncated {
                    "已提取前 20000 字供问答使用；完整内容保留在原文件中"
                } else {
                    "已提取文字，可用于问答"
                }
                .into(),
            )
        }
        _ => (
            String::new(),
            "原文件已保存；未提取到可供问答使用的文字".into(),
        ),
    };
    Ok(ResearchAttachment {
        id: uuid::Uuid::new_v4().to_string(),
        name: input.name.clone(),
        byte_size: bytes.len(),
        extracted_text,
        extraction_note,
    })
}
fn decode_text(bytes: &[u8]) -> Option<String> {
    if let Some(rest) = bytes.strip_prefix(&[0xff, 0xfe]) {
        if rest.len() % 2 != 0 {
            return None;
        }
        return String::from_utf16(
            &rest
                .chunks_exact(2)
                .map(|b| u16::from_le_bytes([b[0], b[1]]))
                .collect::<Vec<_>>(),
        )
        .ok();
    }
    if let Some(rest) = bytes.strip_prefix(&[0xfe, 0xff]) {
        if rest.len() % 2 != 0 {
            return None;
        }
        return String::from_utf16(
            &rest
                .chunks_exact(2)
                .map(|b| u16::from_be_bytes([b[0], b[1]]))
                .collect::<Vec<_>>(),
        )
        .ok();
    }
    String::from_utf8(
        bytes
            .strip_prefix(&[0xef, 0xbb, 0xbf])
            .unwrap_or(bytes)
            .to_vec(),
    )
    .ok()
}
fn docx_text(bytes: &[u8]) -> Result<String, Box<dyn std::error::Error>> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes))?;
    let file = archive.by_name("word/document.xml")?;
    let mut xml = String::new();
    file.take((MAX_BYTES + 1) as u64).read_to_string(&mut xml)?;
    if xml.len() > MAX_BYTES {
        return Err("Word 正文过大".into());
    }
    let mut reader = Reader::from_str(&xml);
    let mut in_text = false;
    let mut text = String::new();
    loop {
        match reader.read_event()? {
            Event::Start(tag) if tag.local_name().as_ref() == b"t" => in_text = true,
            Event::Text(value) if in_text => text.push_str(&value.decode()?),
            Event::GeneralRef(value) if in_text => {
                let name = value.decode()?;
                if let Some(number) = name.strip_prefix("#x") {
                    if let Some(c) = u32::from_str_radix(number, 16)
                        .ok()
                        .and_then(char::from_u32)
                    {
                        text.push(c);
                    }
                } else if let Some(number) = name.strip_prefix('#') {
                    if let Some(c) = number.parse::<u32>().ok().and_then(char::from_u32) {
                        text.push(c);
                    }
                } else {
                    text.push_str(match name.as_ref() {
                        "amp" => "&",
                        "lt" => "<",
                        "gt" => ">",
                        "quot" => "\"",
                        "apos" => "'",
                        _ => "",
                    });
                }
            }
            Event::End(tag) if tag.local_name().as_ref() == b"t" => in_text = false,
            Event::End(tag) if tag.local_name().as_ref() == b"p" => text.push('\n'),
            Event::End(tag) if tag.local_name().as_ref() == b"tc" => text.push('\t'),
            Event::Empty(tag) if tag.local_name().as_ref() == b"tab" => text.push('\t'),
            Event::Empty(tag) if matches!(tag.local_name().as_ref(), b"br" | b"cr") => {
                text.push('\n')
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(text)
}
