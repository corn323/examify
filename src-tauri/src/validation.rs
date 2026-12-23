use crate::error::{AppError, AppResult};
use crate::model::{
    ExamInput, ExamSettings, ExamTemplateInput, QuestionAnswer, QuestionInput, QuestionListFilter,
    RichContent,
};
use base64::Engine;
use serde::de::DeserializeOwned;
use serde_json::Value;

fn from_value<T: DeserializeOwned>(value: &Value, label: &str) -> AppResult<T> {
    serde_json::from_value(value.clone()).map_err(|error| {
        AppError::invalid_input(format!(
            "{label}: {}",
            error.to_string().split('\n').next().unwrap_or_default()
        ))
    })
}

fn object<'a>(value: &'a Value, label: &str) -> AppResult<&'a serde_json::Map<String, Value>> {
    value
        .as_object()
        .ok_or_else(|| AppError::invalid_input(format!("{label}: 必須是物件")))
}

fn field<'a>(map: &'a serde_json::Map<String, Value>, key: &str) -> &'a Value {
    map.get(key).unwrap_or(&Value::Null)
}

fn bounded_string(value: &Value, label: &str, min: usize, max: usize) -> AppResult<String> {
    let text = value
        .as_str()
        .ok_or_else(|| AppError::invalid_input(format!("{label}: 必須是字串")))?;
    let length = text.chars().count();
    if length < min || length > max {
        return Err(AppError::invalid_input(format!(
            "{label}: 長度必須介於 {min} 到 {max}"
        )));
    }
    Ok(text.to_string())
}

fn optional_bounded_string(value: &Value, label: &str, max: usize) -> AppResult<Option<String>> {
    if value.is_null() {
        return Ok(None);
    }
    bounded_string(value, label, 0, max).map(Some)
}

fn positive_id(value: &Value, label: &str) -> AppResult<i64> {
    let id = value
        .as_i64()
        .ok_or_else(|| AppError::invalid_input(format!("{label}: 必須是整數")))?;
    if id <= 0 {
        return Err(AppError::invalid_input(format!("{label}: 必須是正整數")));
    }
    Ok(id)
}

pub fn decode_bytes(value: &Value) -> AppResult<Vec<u8>> {
    let map = value
        .as_object()
        .ok_or_else(|| AppError::invalid_input("bytes: 必須是位元組資料"))?;
    let encoded = map
        .get("$bytes")
        .and_then(Value::as_str)
        .ok_or_else(|| AppError::invalid_input("bytes: 缺少 $bytes 欄位"))?;
    base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .map_err(|_| AppError::invalid_input("bytes: base64 解碼失敗"))
}

pub fn encode_bytes(data: &[u8]) -> Value {
    serde_json::json!({ "$bytes": base64::engine::general_purpose::STANDARD.encode(data) })
}

fn validate_content(content: &RichContent, label: &str) -> AppResult<()> {
    if content.version != 1 {
        return Err(AppError::invalid_input(format!(
            "{label}: 不支援的內容版本"
        )));
    }
    if content.blocks.len() > 2000 {
        return Err(AppError::invalid_input(format!(
            "{label}: 區塊數量超過上限"
        )));
    }
    for block in &content.blocks {
        match block {
            crate::model::ContentBlock::Text { text } => {
                if text.chars().count() > 200_000 {
                    return Err(AppError::invalid_input(format!(
                        "{label}: 文字長度超過上限"
                    )));
                }
            }
            crate::model::ContentBlock::InlineMath { latex }
            | crate::model::ContentBlock::DisplayMath { latex } => {
                if latex.chars().count() > 20_000 {
                    return Err(AppError::invalid_input(format!(
                        "{label}: 公式長度超過上限"
                    )));
                }
            }
            crate::model::ContentBlock::Image { asset_id, alt } => {
                if asset_id.is_empty() || asset_id.chars().count() > 200 {
                    return Err(AppError::invalid_input(format!(
                        "{label}: 圖片 assetId 不正確"
                    )));
                }
                if alt.chars().count() > 2000 {
                    return Err(AppError::invalid_input(format!(
                        "{label}: 圖片描述長度超過上限"
                    )));
                }
            }
        }
    }
    Ok(())
}

pub fn validate_question_input(value: &Value) -> AppResult<QuestionInput> {
    let input: QuestionInput = from_value(value, "question")?;
    validate_content(&input.stem, "stem")?;
    if let Some(explanation) = &input.explanation {
        validate_content(explanation, "explanation")?;
    }
    if input.options.len() > 26 {
        return Err(AppError::invalid_input("options: 最多 26 個選項"));
    }
    for option in &input.options {
        if option.id.is_empty() || option.id.chars().count() > 100 {
            return Err(AppError::invalid_input("options: 選項 id 不正確"));
        }
        validate_content(&option.content, "options.content")?;
    }
    if input.tags.len() > 50 {
        return Err(AppError::invalid_input("tags: 最多 50 個標籤"));
    }
    for tag in &input.tags {
        if tag.trim().is_empty() || tag.chars().count() > 100 {
            return Err(AppError::invalid_input("tags: 標籤名稱長度不正確"));
        }
    }
    match &input.answer {
        QuestionAnswer::Choice { option_ids } => {
            if option_ids.len() > 26 || option_ids.iter().any(|id| id.chars().count() > 100) {
                return Err(AppError::invalid_input("answer: 選項答案不正確"));
            }
        }
        QuestionAnswer::Boolean { value } => {
            if value != "O" && value != "X" {
                return Err(AppError::invalid_input("answer: 是非題答案必須是 O 或 X"));
            }
        }
        QuestionAnswer::Text { value } => {
            if value.chars().count() > 20_000 {
                return Err(AppError::invalid_input("answer: 文字答案長度超過上限"));
            }
        }
    }
    if let Some(subject_id) = input.subject_id {
        if subject_id <= 0 {
            return Err(AppError::invalid_input("subjectId: 必須是正整數"));
        }
    }
    Ok(input)
}

pub fn validate_question_list_filter(value: &Value) -> AppResult<QuestionListFilter> {
    let filter: QuestionListFilter = from_value(value, "filter")?;
    if let Some(search) = &filter.search {
        if search.chars().count() > 500 {
            return Err(AppError::invalid_input("search: 長度超過上限"));
        }
    }
    if let Some(tag) = &filter.tag {
        if tag.chars().count() > 100 {
            return Err(AppError::invalid_input("tag: 長度超過上限"));
        }
    }
    if let Some(limit) = filter.limit {
        if !(1..=1000).contains(&limit) {
            return Err(AppError::invalid_input("limit: 必須介於 1 到 1000"));
        }
    }
    if let Some(subject_id) = filter.subject_id {
        if subject_id <= 0 {
            return Err(AppError::invalid_input("subjectId: 必須是正整數"));
        }
    }
    Ok(filter)
}

fn validate_exam_settings(settings: &ExamSettings) -> AppResult<()> {
    if settings.version != 1 {
        return Err(AppError::invalid_input(
            "settings.version: 不支援的設定版本",
        ));
    }
    let page = &settings.page;
    for (label, margin) in [
        ("marginTop", page.margin_top),
        ("marginRight", page.margin_right),
        ("marginBottom", page.margin_bottom),
        ("marginLeft", page.margin_left),
    ] {
        if !(0.0..=100.0).contains(&margin) {
            return Err(AppError::invalid_input(format!(
                "settings.page.{label}: 必須介於 0 到 100"
            )));
        }
    }
    let typography = &settings.typography;
    for (label, value, min, max) in [
        ("titleSize", typography.title_size, 6.0, 72.0),
        ("bodySize", typography.body_size, 6.0, 72.0),
        ("optionSize", typography.option_size, 6.0, 72.0),
        ("lineSpacing", typography.line_spacing, 0.8, 3.0),
        ("paragraphSpacing", typography.paragraph_spacing, 0.0, 72.0),
        ("questionSpacing", typography.question_spacing, 0.0, 72.0),
    ] {
        if !(min..=max).contains(&value) {
            return Err(AppError::invalid_input(format!(
                "settings.typography.{label}: 超出允許範圍"
            )));
        }
    }
    if typography.font_family.chars().count() > 200 {
        return Err(AppError::invalid_input(
            "settings.typography.fontFamily: 長度超過上限",
        ));
    }
    let layout = &settings.layout;
    if !(1..=4).contains(&layout.options_per_row) {
        return Err(AppError::invalid_input(
            "settings.layout.optionsPerRow: 必須介於 1 到 4",
        ));
    }
    if layout.section_heading.chars().count() > 200 {
        return Err(AppError::invalid_input(
            "settings.layout.sectionHeading: 長度超過上限",
        ));
    }
    let header_footer = &settings.header_footer;
    if header_footer.header_text.chars().count() > 500
        || header_footer.footer_text.chars().count() > 500
    {
        return Err(AppError::invalid_input(
            "settings.headerFooter: 文字長度超過上限",
        ));
    }
    let info = &settings.info;
    for (label, value, max) in [
        ("schoolName", info.school_name.as_str(), 200),
        ("subject", info.subject.as_str(), 200),
        ("grade", info.grade.as_str(), 100),
        ("className", info.class_name.as_str(), 100),
        ("examTitle", info.exam_title.as_str(), 200),
        ("examDate", info.exam_date.as_str(), 100),
        ("instructions", info.instructions.as_str(), 5000),
    ] {
        if value.chars().count() > max {
            return Err(AppError::invalid_input(format!(
                "settings.info.{label}: 長度超過上限"
            )));
        }
    }
    Ok(())
}

pub fn validate_exam_input(value: &Value) -> AppResult<ExamInput> {
    let input: ExamInput = from_value(value, "exam")?;
    let title_len = input.title.chars().count();
    if title_len == 0 || title_len > 300 {
        return Err(AppError::invalid_input("title: 長度必須介於 1 到 300"));
    }
    if let Some(template_id) = input.template_id {
        if template_id <= 0 {
            return Err(AppError::invalid_input("templateId: 必須是正整數"));
        }
    }
    validate_exam_settings(&input.settings)?;
    if input.items.len() > 2000 {
        return Err(AppError::invalid_input("items: 題目數量超過上限"));
    }
    for item in &input.items {
        if let Some(question_id) = item.question_id {
            if question_id <= 0 {
                return Err(AppError::invalid_input("items.questionId: 必須是正整數"));
            }
        }
        if let Some(points) = item.points {
            if !(0.0..=1000.0).contains(&points) {
                return Err(AppError::invalid_input("items.points: 必須介於 0 到 1000"));
            }
        }
        validate_content(&item.snapshot.stem, "items.snapshot.stem")?;
        if item.snapshot.options.len() > 26 {
            return Err(AppError::invalid_input(
                "items.snapshot.options: 最多 26 個選項",
            ));
        }
        for option in &item.snapshot.options {
            validate_content(&option.content, "items.snapshot.options.content")?;
        }
    }
    Ok(input)
}

pub fn validate_template_input(value: &Value) -> AppResult<ExamTemplateInput> {
    let input: ExamTemplateInput = from_value(value, "template")?;
    let name_len = input.name.chars().count();
    if name_len == 0 || name_len > 200 {
        return Err(AppError::invalid_input("name: 長度必須介於 1 到 200"));
    }
    validate_exam_settings(&input.settings)?;
    Ok(input)
}

pub fn require_id(value: &Value) -> AppResult<i64> {
    let map = object(value, "input")?;
    positive_id(field(map, "id"), "id")
}

pub fn require_ids(value: &Value) -> AppResult<Vec<i64>> {
    let map = object(value, "input")?;
    let items = field(map, "ids")
        .as_array()
        .ok_or_else(|| AppError::invalid_input("ids: 必須是陣列"))?;
    if items.is_empty() || items.len() > 10_000 {
        return Err(AppError::invalid_input("ids: 數量必須介於 1 到 10000"));
    }
    items.iter().map(|item| positive_id(item, "ids")).collect()
}

pub fn require_name(value: &Value, max: usize) -> AppResult<String> {
    let map = object(value, "input")?;
    bounded_string(field(map, "name"), "name", 1, max)
}

pub fn require_id_and_name(value: &Value, max: usize) -> AppResult<(i64, String)> {
    let map = object(value, "input")?;
    Ok((
        positive_id(field(map, "id"), "id")?,
        bounded_string(field(map, "name"), "name", 1, max)?,
    ))
}

pub fn require_key(value: &Value, max: usize) -> AppResult<String> {
    let map = object(value, "input")?;
    bounded_string(field(map, "key"), "key", 1, max)
}

pub fn require_settings_pair(value: &Value) -> AppResult<(String, String)> {
    let map = object(value, "input")?;
    let key = bounded_string(field(map, "key"), "key", 1, 200)?;
    let setting = bounded_string(field(map, "value"), "value", 0, 1_000_000)?;
    Ok((key, setting))
}

pub fn require_path(value: &Value, label: &str, optional: bool) -> AppResult<Option<String>> {
    let map = object(value, "input")?;
    let path = field(map, "path");
    if optional {
        optional_bounded_string(path, label, 2000)
    } else {
        bounded_string(path, label, 1, 2000).map(Some)
    }
}

pub struct SaveFileInput {
    pub default_name: String,
    pub filters: Vec<(String, Vec<String>)>,
    pub data: Value,
}

pub fn require_file_save(value: &Value) -> AppResult<SaveFileInput> {
    let map = object(value, "input")?;
    let default_name = bounded_string(field(map, "defaultName"), "defaultName", 1, 300)?;
    let filters = field(map, "filters")
        .as_array()
        .ok_or_else(|| AppError::invalid_input("filters: 必須是陣列"))?;
    if filters.len() > 20 {
        return Err(AppError::invalid_input("filters: 最多 20 組"));
    }
    let mut parsed_filters = Vec::new();
    for filter in filters {
        let filter_map = object(filter, "filters")?;
        let name = bounded_string(field(filter_map, "name"), "filters.name", 0, 100)?;
        let extensions = field(filter_map, "extensions")
            .as_array()
            .ok_or_else(|| AppError::invalid_input("filters.extensions: 必須是陣列"))?;
        if extensions.len() > 20 {
            return Err(AppError::invalid_input(
                "filters.extensions: 最多 20 個副檔名",
            ));
        }
        let mut parsed_extensions = Vec::new();
        for extension in extensions {
            parsed_extensions.push(bounded_string(extension, "filters.extensions", 0, 20)?);
        }
        parsed_filters.push((name, parsed_extensions));
    }
    let data = field(map, "data").clone();
    let bytes = decode_bytes(&data)?;
    if bytes.is_empty() {
        return Err(AppError::invalid_input("data: 檔案內容不可為空"));
    }
    Ok(SaveFileInput {
        default_name,
        filters: parsed_filters,
        data,
    })
}

pub fn require_asset_save(value: &Value) -> AppResult<(String, String, Value)> {
    let map = object(value, "input")?;
    let file_name = bounded_string(field(map, "fileName"), "fileName", 1, 300)?;
    let mime_type = bounded_string(field(map, "mimeType"), "mimeType", 1, 200)?;
    let data = field(map, "data").clone();
    if decode_bytes(&data)?.is_empty() {
        return Err(AppError::invalid_input("data: 檔案內容不可為空"));
    }
    Ok((file_name, mime_type, data))
}

pub fn require_asset_id(value: &Value) -> AppResult<String> {
    let map = object(value, "input")?;
    bounded_string(field(map, "assetId"), "assetId", 1, 200)
}

pub const MAX_OCR_DIMENSION: usize = 8192;
pub const MAX_OCR_PIXELS_BYTES: usize = 64 * 1024 * 1024;

pub fn validate_ocr_task_id(task_id: &str) -> AppResult<()> {
    let length = task_id.chars().count();
    if length == 0 || length > 100 {
        return Err(AppError::invalid_input("taskId: 長度必須介於 1 到 100"));
    }
    Ok(())
}

pub fn validate_ocr_pixels(width: usize, height: usize, pixels: &[u8]) -> AppResult<()> {
    if !(8..=MAX_OCR_DIMENSION).contains(&width) || !(8..=MAX_OCR_DIMENSION).contains(&height) {
        return Err(AppError::invalid_input(format!(
            "width/height: 必須介於 8 到 {MAX_OCR_DIMENSION}"
        )));
    }
    if pixels.is_empty() || !pixels.len().is_multiple_of(4) {
        return Err(AppError::invalid_input("pixels: 必須是 RGBA 位元組資料"));
    }
    if pixels.len() > MAX_OCR_PIXELS_BYTES {
        return Err(AppError::invalid_input("pixels: 資料量超過上限"));
    }
    if pixels.len() != width * height * 4 {
        return Err(AppError::invalid_input("pixels: 長度與寬高不符"));
    }
    Ok(())
}

pub fn require_ocr_request(value: &Value) -> AppResult<(String, usize, usize, Vec<u8>)> {
    let map = object(value, "input")?;
    let task_id = bounded_string(field(map, "taskId"), "taskId", 1, 100)?;
    validate_ocr_task_id(&task_id)?;
    let width = field(map, "width")
        .as_u64()
        .ok_or_else(|| AppError::invalid_input("width: 必須是整數"))? as usize;
    let height = field(map, "height")
        .as_u64()
        .ok_or_else(|| AppError::invalid_input("height: 必須是整數"))? as usize;
    let pixels = decode_bytes(field(map, "pixels"))?;
    validate_ocr_pixels(width, height, &pixels)?;
    Ok((task_id, width, height, pixels))
}

pub fn require_task_id(value: &Value) -> AppResult<String> {
    let map = object(value, "input")?;
    bounded_string(field(map, "taskId"), "taskId", 1, 100)
}

pub fn require_limit(value: &Value, max: u32) -> AppResult<u32> {
    let map = object(value, "input")?;
    let limit = field(map, "limit")
        .as_u64()
        .ok_or_else(|| AppError::invalid_input("limit: 必須是整數"))?;
    if limit < 1 || limit > u64::from(max) {
        return Err(AppError::invalid_input(format!(
            "limit: 必須介於 1 到 {max}"
        )));
    }
    Ok(limit as u32)
}

pub struct OcrSaveRecordInput {
    pub latex: String,
    pub elapsed_ms: f64,
    pub image: Option<(String, Value)>,
}

pub fn require_ocr_save_record(value: &Value) -> AppResult<OcrSaveRecordInput> {
    let map = object(value, "input")?;
    let latex = bounded_string(field(map, "latex"), "latex", 0, 50_000)?;
    let elapsed_ms = field(map, "elapsedMs")
        .as_f64()
        .filter(|value| *value >= 0.0)
        .ok_or_else(|| AppError::invalid_input("elapsedMs: 必須是非負數"))?;
    let image_value = field(map, "image");
    let image = if image_value.is_null() {
        None
    } else {
        let image_map = object(image_value, "image")?;
        let mime_type = bounded_string(field(image_map, "mimeType"), "image.mimeType", 1, 200)?;
        let data = field(image_map, "data").clone();
        decode_bytes(&data)?;
        Some((mime_type, data))
    };
    Ok(OcrSaveRecordInput {
        latex,
        elapsed_ms,
        image,
    })
}

pub fn require_question_import(value: &Value) -> AppResult<Vec<QuestionInput>> {
    let map = object(value, "input")?;
    let items = field(map, "questions")
        .as_array()
        .ok_or_else(|| AppError::invalid_input("questions: 必須是陣列"))?;
    if items.is_empty() || items.len() > 50_000 {
        return Err(AppError::invalid_input(
            "questions: 數量必須介於 1 到 50000",
        ));
    }
    items.iter().map(validate_question_input).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_matching_rgba_payloads() {
        let pixels = vec![0u8; 8 * 8 * 4];
        assert!(validate_ocr_pixels(8, 8, &pixels).is_ok());
    }

    #[test]
    fn rejects_mismatched_or_partial_pixels() {
        assert!(validate_ocr_pixels(8, 8, &[0u8; 255]).is_err());
        assert!(validate_ocr_pixels(8, 8, &[0u8; 257]).is_err());
        assert!(validate_ocr_pixels(8, 8, &[0u8; 258]).is_err());
        assert!(validate_ocr_pixels(8, 8, &[]).is_err());
    }

    #[test]
    fn rejects_out_of_range_dimensions() {
        assert!(validate_ocr_pixels(4, 8, &[0u8; 4 * 8 * 4]).is_err());
        let width = MAX_OCR_DIMENSION + 1;
        assert!(validate_ocr_pixels(width, 8, &vec![0u8; width * 8 * 4]).is_err());
    }

    #[test]
    fn rejects_payloads_over_the_size_limit() {
        let width = MAX_OCR_DIMENSION;
        let height = MAX_OCR_PIXELS_BYTES / (width * 4) + 1;
        let pixels = vec![0u8; width * height * 4];
        assert!(pixels.len() > MAX_OCR_PIXELS_BYTES);
        assert!(validate_ocr_pixels(width, height, &pixels).is_err());
    }
}
