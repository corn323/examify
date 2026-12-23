use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const QUESTION_TYPES: [QuestionType; 4] = [
    QuestionType::MultipleChoice,
    QuestionType::TrueFalse,
    QuestionType::FillBlank,
    QuestionType::ShortAnswer,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuestionType {
    MultipleChoice,
    TrueFalse,
    FillBlank,
    ShortAnswer,
}

impl QuestionType {
    pub fn as_str(self) -> &'static str {
        match self {
            QuestionType::MultipleChoice => "multiple_choice",
            QuestionType::TrueFalse => "true_false",
            QuestionType::FillBlank => "fill_blank",
            QuestionType::ShortAnswer => "short_answer",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "multiple_choice" => Some(QuestionType::MultipleChoice),
            "true_false" => Some(QuestionType::TrueFalse),
            "fill_blank" => Some(QuestionType::FillBlank),
            "short_answer" => Some(QuestionType::ShortAnswer),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum ContentBlock {
    #[serde(rename = "text")]
    Text { text: String },
    #[serde(rename = "inline_math")]
    InlineMath { latex: String },
    #[serde(rename = "display_math")]
    DisplayMath { latex: String },
    #[serde(rename = "image")]
    Image {
        #[serde(rename = "assetId")]
        asset_id: String,
        alt: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RichContent {
    pub version: u32,
    #[serde(default)]
    pub blocks: Vec<ContentBlock>,
}

impl RichContent {
    pub fn empty() -> Self {
        Self {
            version: 1,
            blocks: Vec::new(),
        }
    }

    pub fn is_valid(&self) -> bool {
        self.version == 1 && self.blocks.len() <= 2000
    }

    pub fn search_text(&self) -> String {
        self.blocks
            .iter()
            .map(|block| match block {
                ContentBlock::Text { text } => text.clone(),
                ContentBlock::InlineMath { latex } | ContentBlock::DisplayMath { latex } => {
                    format!(" {latex} ")
                }
                ContentBlock::Image { .. } => String::new(),
            })
            .collect::<Vec<_>>()
            .join("")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum QuestionAnswer {
    #[serde(rename = "choice")]
    Choice {
        #[serde(rename = "optionIds")]
        option_ids: Vec<String>,
    },
    #[serde(rename = "boolean")]
    Boolean { value: String },
    #[serde(rename = "text")]
    Text { value: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuestionOption {
    pub id: String,
    pub content: RichContent,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Question {
    pub id: i64,
    pub legacy_id: Option<i64>,
    #[serde(rename = "type")]
    pub question_type: QuestionType,
    pub stem: RichContent,
    pub options: Vec<QuestionOption>,
    pub answer: QuestionAnswer,
    pub explanation: Option<RichContent>,
    pub tags: Vec<String>,
    pub subject_id: Option<i64>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuestionInput {
    #[serde(rename = "type")]
    pub question_type: QuestionType,
    pub stem: RichContent,
    #[serde(default)]
    pub options: Vec<QuestionOption>,
    pub answer: QuestionAnswer,
    pub explanation: Option<RichContent>,
    #[serde(default)]
    pub tags: Vec<String>,
    pub subject_id: Option<i64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuestionListFilter {
    pub search: Option<String>,
    #[serde(rename = "type")]
    pub question_type: Option<QuestionType>,
    pub tag: Option<String>,
    pub subject_id: Option<i64>,
    pub offset: Option<u32>,
    pub limit: Option<u32>,
    pub sort: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuestionListResult {
    pub items: Vec<Question>,
    pub total: i64,
    pub offset: u32,
    pub limit: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Subject {
    pub id: i64,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tag {
    pub id: i64,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaxonomyList {
    pub subjects: Vec<Subject>,
    pub tags: Vec<Tag>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PaperSize {
    A4,
    A5,
    Letter,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PaperOrientation {
    Portrait,
    Landscape,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageSettings {
    pub size: PaperSize,
    pub orientation: PaperOrientation,
    pub margin_top: f64,
    pub margin_right: f64,
    pub margin_bottom: f64,
    pub margin_left: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HeaderFooterSettings {
    pub header_enabled: bool,
    pub header_text: String,
    pub footer_enabled: bool,
    pub footer_text: String,
    pub show_page_number: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TypographySettings {
    pub font_family: String,
    pub title_size: f64,
    pub body_size: f64,
    pub option_size: f64,
    pub line_spacing: f64,
    pub paragraph_spacing: f64,
    pub question_spacing: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum QuestionNumberStyle {
    #[serde(rename = "arabic-dot")]
    ArabicDot,
    #[serde(rename = "arabic-paren")]
    ArabicParen,
    #[serde(rename = "chinese-dot")]
    ChineseDot,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OptionLabelStyle {
    Alpha,
    Numeric,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LayoutSettings {
    pub question_number_style: QuestionNumberStyle,
    pub option_label_style: OptionLabelStyle,
    pub options_per_row: u32,
    pub show_points: bool,
    pub show_answers: bool,
    pub indent_options: bool,
    pub section_heading: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExamInfoSettings {
    pub school_name: String,
    pub subject: String,
    pub grade: String,
    pub class_name: String,
    pub exam_title: String,
    pub exam_date: String,
    pub instructions: String,
    pub show_student_name: bool,
    pub show_seat_number: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExamSettings {
    pub version: u32,
    pub page: PageSettings,
    pub header_footer: HeaderFooterSettings,
    pub typography: TypographySettings,
    pub layout: LayoutSettings,
    pub info: ExamInfoSettings,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExamItemSnapshot {
    pub stem: RichContent,
    #[serde(rename = "type")]
    pub question_type: QuestionType,
    pub options: Vec<QuestionOption>,
    pub answer: QuestionAnswer,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExamItem {
    pub id: i64,
    pub exam_id: i64,
    pub order_index: i64,
    pub question_id: Option<i64>,
    pub points: Option<f64>,
    pub snapshot: ExamItemSnapshot,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExamItemInput {
    pub question_id: Option<i64>,
    pub points: Option<f64>,
    pub snapshot: ExamItemSnapshot,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Exam {
    pub id: i64,
    pub title: String,
    pub template_id: Option<i64>,
    pub settings: ExamSettings,
    pub items: Vec<ExamItem>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExamSummary {
    pub id: i64,
    pub title: String,
    pub template_id: Option<i64>,
    pub item_count: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExamInput {
    pub title: String,
    pub template_id: Option<i64>,
    pub settings: ExamSettings,
    pub items: Vec<ExamItemInput>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExamTemplate {
    pub id: i64,
    pub name: String,
    pub settings: ExamSettings,
    pub is_default: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExamTemplateInput {
    pub name: String,
    pub settings: ExamSettings,
    pub is_default: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Asset {
    pub id: String,
    pub file_name: String,
    pub mime_type: String,
    pub byte_size: i64,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrRecord {
    pub id: i64,
    pub asset_id: Option<String>,
    pub latex: String,
    pub engine: String,
    pub model_version: String,
    pub elapsed_ms: f64,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupInfo {
    pub file_name: String,
    pub path: String,
    pub size_bytes: u64,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrModelFileInfo {
    pub name: String,
    pub size_bytes: i64,
    pub present: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrModelInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    pub installed: bool,
    pub directory: String,
    pub files: Vec<OcrModelFileInfo>,
    pub total_size_bytes: i64,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    pub name: String,
    pub version: String,
    pub platform: String,
    pub database_path: String,
    pub user_data_path: String,
    pub tauri: String,
    pub rust: String,
    pub webview: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LegacyStatus {
    pub found_path: Option<String>,
    pub migrated_at: Option<String>,
    pub candidates: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrProgressEvent {
    pub task_id: String,
    pub stage: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_steps: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

impl OcrProgressEvent {
    pub fn new(task_id: impl Into<String>, stage: &'static str) -> Self {
        Self {
            task_id: task_id.into(),
            stage,
            step: None,
            max_steps: None,
            message: None,
        }
    }

    pub fn with_steps(mut self, step: u32, max_steps: u32) -> Self {
        self.step = Some(step);
        self.max_steps = Some(max_steps);
        self
    }

    pub fn with_message(mut self, message: impl Into<String>) -> Self {
        self.message = Some(message.into());
        self
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrResult {
    pub task_id: String,
    pub latex: String,
    pub elapsed_ms: f64,
    pub model_version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrModelConfig {
    pub max_width: usize,
    pub max_height: usize,
    pub min_width: usize,
    pub min_height: usize,
    pub bos_token: i64,
    pub eos_token: i64,
    pub max_seq_len: usize,
}

impl Default for OcrModelConfig {
    fn default() -> Self {
        Self {
            max_width: 672,
            max_height: 192,
            min_width: 32,
            min_height: 32,
            bos_token: 1,
            eos_token: 2,
            max_seq_len: 512,
        }
    }
}

pub fn to_json(value: &impl Serialize) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "null".into())
}

pub fn parse_json_any(raw: Option<&str>) -> Value {
    raw.and_then(|text| serde_json::from_str(text).ok())
        .unwrap_or(Value::Null)
}

pub fn parse_json_or<T: serde::de::DeserializeOwned>(raw: Option<&str>, fallback: T) -> T {
    raw.and_then(|text| serde_json::from_str(text).ok())
        .unwrap_or(fallback)
}

pub fn normalize_search_text(input: &str) -> String {
    input
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn iso_from_system_time(time: std::time::SystemTime) -> String {
    let duration = time
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    iso_from_unix(duration.as_secs(), duration.subsec_millis())
}

pub fn now_iso() -> String {
    iso_from_system_time(std::time::SystemTime::now())
}

fn iso_from_unix(secs: u64, millis: u32) -> String {
    let days = secs / 86_400;
    let day_secs = secs % 86_400;
    let (year, month, day) = civil_from_days(days as i64);
    let hour = day_secs / 3600;
    let minute = (day_secs % 3600) / 60;
    let second = day_secs % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{millis:03}Z")
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

pub fn timestamp_for_file_name() -> String {
    now_iso().replace([':', '.'], "-")
}
