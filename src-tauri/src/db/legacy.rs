use super::{questions, settings, sqlite_header_is_valid, transaction};
use crate::error::{AppError, AppResult};
use crate::model::{
    now_iso, ContentBlock, QuestionAnswer, QuestionInput, QuestionOption, QuestionType, RichContent,
};
use fancy_regex::Regex;
use rusqlite::{types::Value as SqlValue, Connection};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LegacyMigrationResult {
    pub migrated: usize,
    pub skipped: usize,
    pub source_path: String,
    pub backup_path: String,
}

pub struct LegacyQuestionRow {
    pub id: i64,
    pub question: Option<String>,
    pub options: Option<String>,
    pub answer: Option<String>,
    pub tags: Option<String>,
    pub is_math: Option<i64>,
}

pub fn find_legacy_database(candidates: &[PathBuf]) -> Option<PathBuf> {
    candidates
        .iter()
        .find(|candidate| candidate.is_file() && sqlite_header_is_valid(candidate))
        .cloned()
}

fn has_question_table(connection: &Connection, schema: &str) -> AppResult<bool> {
    let count: i64 = connection.query_row(
        &format!("SELECT COUNT(*) FROM {schema}.sqlite_master WHERE type = 'table' AND name = 'Question'"),
        [],
        |row| row.get(0),
    )?;
    Ok(count > 0)
}

fn table_columns(connection: &Connection, schema: &str, table: &str) -> AppResult<Vec<String>> {
    let mut statement = connection.prepare(&format!("PRAGMA {schema}.table_info({table})"))?;
    let columns = statement
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(columns)
}

fn parse_string_array(raw: Option<&str>) -> Vec<String> {
    let Some(raw) = raw else { return Vec::new() };
    let Ok(serde_json::Value::Array(items)) = serde_json::from_str::<serde_json::Value>(raw) else {
        return Vec::new();
    };
    items
        .into_iter()
        .filter_map(|item| match item {
            serde_json::Value::String(text) if !text.trim().is_empty() => Some(text),
            _ => None,
        })
        .collect()
}

fn parse_options(raw: Option<&str>) -> Vec<String> {
    let Some(raw) = raw else { return Vec::new() };
    let Ok(serde_json::Value::Array(items)) = serde_json::from_str::<serde_json::Value>(raw) else {
        return Vec::new();
    };
    items
        .into_iter()
        .map(|item| match item {
            serde_json::Value::String(text) => text,
            serde_json::Value::Null => String::new(),
            other => other.to_string(),
        })
        .collect()
}

fn inline_math_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| Regex::new(r"\$([^$]+)\$").expect("inline math pattern"))
}

pub fn normalize_latex(raw: &str) -> String {
    let mut latex = raw.trim().to_string();
    for (prefix, suffix) in [("\\[", "\\]"), ("$$", "$$"), ("$", "$")] {
        if latex.starts_with(prefix)
            && latex.ends_with(suffix)
            && latex.len() >= prefix.len() + suffix.len()
        {
            latex = latex[prefix.len()..latex.len() - suffix.len()].to_string();
        }
    }
    latex.trim().to_string()
}

pub fn content_from_plain_text(input: &str) -> RichContent {
    let mut blocks: Vec<ContentBlock> = Vec::new();
    let mut last_end = 0usize;
    for found in inline_math_pattern().find_iter(input) {
        let Ok(found) = found else { break };
        let before = &input[last_end..found.start()];
        if !before.is_empty() {
            blocks.push(ContentBlock::Text {
                text: before.to_string(),
            });
        }
        let latex = normalize_latex(found.as_str().trim_matches('$'));
        if !latex.is_empty() {
            blocks.push(ContentBlock::InlineMath { latex });
        }
        last_end = found.end();
    }
    let rest = &input[last_end..];
    if !rest.is_empty() {
        blocks.push(ContentBlock::Text {
            text: rest.to_string(),
        });
    }
    RichContent { version: 1, blocks }
}

pub fn legacy_question_content(raw: &str, is_math: bool) -> RichContent {
    if raw.trim().is_empty() {
        return RichContent::empty();
    }
    if !is_math || inline_math_pattern().is_match(raw).unwrap_or(false) {
        return content_from_plain_text(raw);
    }
    let latex = normalize_latex(raw);
    if latex.is_empty() {
        return RichContent::empty();
    }
    RichContent {
        version: 1,
        blocks: vec![ContentBlock::DisplayMath { latex }],
    }
}

fn parse_int_prefix(raw: &str) -> Option<i64> {
    let trimmed = raw.trim_start();
    let mut chars = trimmed.char_indices();
    let (sign, rest) = match chars.next() {
        Some((_, '-')) => (-1i64, &trimmed[1..]),
        Some((_, '+')) => (1i64, &trimmed[1..]),
        _ => (1i64, trimmed),
    };
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return None;
    }
    digits.parse::<i64>().ok().map(|value| value * sign)
}

pub fn map_legacy_question(row: &LegacyQuestionRow) -> QuestionInput {
    let is_math = row.is_math.unwrap_or(0) == 1;
    let stem = legacy_question_content(row.question.as_deref().unwrap_or(""), is_math);
    let raw_options = parse_options(row.options.as_deref());
    let mut option_index_to_id: Vec<(usize, String)> = Vec::new();
    let mut options: Vec<QuestionOption> = Vec::new();
    for (index, text) in raw_options.iter().enumerate() {
        if text.trim().is_empty() {
            continue;
        }
        let id = uuid::Uuid::new_v4().to_string();
        option_index_to_id.push((index, id.clone()));
        options.push(QuestionOption {
            id,
            content: legacy_question_content(text, is_math),
        });
    }
    let lookup = |index: usize| {
        option_index_to_id
            .iter()
            .find(|(i, _)| *i == index)
            .map(|(_, id)| id.clone())
    };

    let raw_answer = row.answer.as_deref().unwrap_or("").trim().to_string();
    let mut answer = QuestionAnswer::Text {
        value: raw_answer.clone(),
    };
    let mut question_type = if options.is_empty() {
        QuestionType::FillBlank
    } else {
        QuestionType::MultipleChoice
    };

    if raw_answer == "O" || raw_answer == "X" {
        answer = QuestionAnswer::Boolean { value: raw_answer };
        question_type = QuestionType::TrueFalse;
    } else if !options.is_empty() {
        let as_index = parse_int_prefix(&raw_answer);
        let option_id = as_index.and_then(|index| {
            if index >= 1 {
                lookup((index - 1) as usize)
            } else {
                None
            }
        });
        if let Some(id) = option_id {
            answer = QuestionAnswer::Choice {
                option_ids: vec![id],
            };
        } else {
            let letter_index = if raw_answer.chars().count() == 1 {
                raw_answer
                    .chars()
                    .next()
                    .map(|ch| ch as i64 - 65)
                    .filter(|value| *value >= 0)
            } else {
                None
            };
            let letter_option = letter_index.and_then(|index| lookup(index as usize));
            answer = match letter_option {
                Some(id) => QuestionAnswer::Choice {
                    option_ids: vec![id],
                },
                None => QuestionAnswer::Text { value: raw_answer },
            };
        }
    }

    QuestionInput {
        question_type,
        stem,
        options,
        answer,
        explanation: None,
        tags: parse_string_array(row.tags.as_deref()),
        subject_id: None,
    }
}

fn sql_value_to_string(value: SqlValue) -> Option<String> {
    match value {
        SqlValue::Null => None,
        SqlValue::Text(text) => Some(text),
        SqlValue::Integer(number) => Some(number.to_string()),
        SqlValue::Real(number) => Some(number.to_string()),
        SqlValue::Blob(bytes) => String::from_utf8(bytes).ok(),
    }
}

fn sql_value_to_i64(value: SqlValue) -> Option<i64> {
    match value {
        SqlValue::Integer(number) => Some(number),
        SqlValue::Real(number) => Some(number as i64),
        SqlValue::Text(text) => text.trim().parse().ok(),
        _ => None,
    }
}

pub fn migrate_legacy_database(
    connection: &Connection,
    legacy_path: &Path,
    backup_dir: &Path,
) -> AppResult<LegacyMigrationResult> {
    std::fs::create_dir_all(backup_dir)?;
    let backup_path = backup_dir.join(format!(
        "legacy-questions-{}.db",
        crate::model::timestamp_for_file_name()
    ));

    let escaped = legacy_path.to_string_lossy().replace('\'', "''");
    connection.execute_batch(&format!("ATTACH DATABASE '{escaped}' AS legacy"))?;
    let outcome = (|| -> AppResult<LegacyMigrationResult> {
        // `VACUUM legacy INTO` snapshots the attached database including any
        // committed WAL content, unlike copying the main file.
        connection.execute(
            "VACUUM legacy INTO ?1",
            [backup_path.to_string_lossy().into_owned()],
        )?;
        if !has_question_table(connection, "legacy")? {
            return Err(AppError::handler("舊資料庫中找不到題目資料表（Question）"));
        }
        let columns = table_columns(connection, "legacy", "Question")?;
        let pick = |name: &str, fallback: &str| {
            if columns.iter().any(|column| column == name) {
                format!("\"{name}\"")
            } else {
                fallback.to_string()
            }
        };
        let sql = format!(
            "SELECT {} AS id, {} AS question, {} AS options, {} AS answer, {} AS tags, {} AS isMath FROM legacy.Question ORDER BY id ASC",
            pick("id", "rowid"),
            pick("question", "''"),
            pick("options", "NULL"),
            pick("answer", "NULL"),
            pick("tags", "NULL"),
            pick("isMath", "0"),
        );
        let mut statement = connection.prepare(&sql)?;
        let rows = statement
            .query_map([], |row| {
                Ok(LegacyQuestionRow {
                    id: sql_value_to_i64(row.get(0)?).unwrap_or(0),
                    question: sql_value_to_string(row.get(1)?),
                    options: sql_value_to_string(row.get(2)?),
                    answer: sql_value_to_string(row.get(3)?),
                    tags: sql_value_to_string(row.get(4)?),
                    is_math: sql_value_to_i64(row.get(5)?),
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(statement);

        let mut migrated = 0usize;
        let mut skipped = 0usize;
        transaction(connection, || {
            for row in &rows {
                let legacy_id = row.id;
                if questions::find_by_legacy_id(connection, legacy_id)?.is_some() {
                    skipped += 1;
                    continue;
                }
                let input = map_legacy_question(row);
                if input.stem.blocks.is_empty() && input.options.is_empty() {
                    skipped += 1;
                    continue;
                }
                questions::create(connection, &input, Some(legacy_id))?;
                migrated += 1;
            }
            settings::set(connection, "legacy_migrated_at", &now_iso())?;
            Ok(())
        })?;
        Ok(LegacyMigrationResult {
            migrated,
            skipped,
            source_path: legacy_path.to_string_lossy().into_owned(),
            backup_path: backup_path.to_string_lossy().into_owned(),
        })
    })();
    let detach = connection.execute_batch("DETACH DATABASE legacy");
    match outcome {
        Ok(result) => {
            detach?;
            Ok(result)
        }
        Err(error) => {
            let _ = detach;
            Err(error)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_wrapped_latex() {
        assert_eq!(normalize_latex("  $$x^2$$ "), "x^2");
        assert_eq!(normalize_latex("\\[\\frac{1}{2}\\]"), "\\frac{1}{2}");
        assert_eq!(normalize_latex("$a+b$"), "a+b");
    }

    #[test]
    fn parses_inline_math_content() {
        let content = legacy_question_content("求 $x^2$ 的值", false);
        assert_eq!(content.blocks.len(), 3);
        assert!(matches!(&content.blocks[1], ContentBlock::InlineMath { latex } if latex == "x^2"));
    }

    #[test]
    fn maps_true_false_and_choice_answers() {
        let row = LegacyQuestionRow {
            id: 1,
            question: Some("地球是圓的".into()),
            options: Some("[]".into()),
            answer: Some("O".into()),
            tags: Some("[\"自然\"]".into()),
            is_math: Some(0),
        };
        let input = map_legacy_question(&row);
        assert_eq!(input.question_type, QuestionType::TrueFalse);
        assert!(matches!(input.answer, QuestionAnswer::Boolean { ref value } if value == "O"));

        let row = LegacyQuestionRow {
            id: 2,
            question: Some("質數？".into()),
            options: Some("[\"4\",\"7\"]".into()),
            answer: Some("2".into()),
            tags: None,
            is_math: Some(0),
        };
        let input = map_legacy_question(&row);
        let second = input.options[1].id.clone();
        assert_eq!(input.question_type, QuestionType::MultipleChoice);
        assert!(
            matches!(input.answer, QuestionAnswer::Choice { ref option_ids } if option_ids == &vec![second])
        );
    }
}
