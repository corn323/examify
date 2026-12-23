use super::transaction;
use crate::error::{AppError, AppResult};
use crate::model::{
    normalize_search_text, now_iso, parse_json_or, to_json, Question, QuestionAnswer,
    QuestionInput, QuestionListFilter, QuestionListResult, QuestionOption, QuestionType,
    RichContent, QUESTION_TYPES,
};
use rusqlite::{params, params_from_iter, types::Value, Connection, OptionalExtension, Row};
use serde_json::json;
use std::collections::BTreeSet;

pub struct QuestionRow {
    pub id: i64,
    pub legacy_id: Option<i64>,
    pub question_type: String,
    pub stem: String,
    pub options: String,
    pub answer: String,
    pub explanation: Option<String>,
    pub subject_id: Option<i64>,
    pub created_at: String,
    pub updated_at: String,
}

fn row_from(row: &Row<'_>) -> rusqlite::Result<QuestionRow> {
    Ok(QuestionRow {
        id: row.get("id")?,
        legacy_id: row.get("legacy_id")?,
        question_type: row.get("type")?,
        stem: row.get("stem")?,
        options: row.get("options")?,
        answer: row.get("answer")?,
        explanation: row.get("explanation")?,
        subject_id: row.get("subject_id")?,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
    })
}

pub fn parse_content(raw: &str) -> RichContent {
    let parsed: RichContent = parse_json_or(Some(raw), RichContent::empty());
    if parsed.is_valid() {
        parsed
    } else {
        RichContent::empty()
    }
}

fn parse_options(raw: &str) -> Vec<QuestionOption> {
    let parsed: Vec<QuestionOption> = parse_json_or(Some(raw), Vec::new());
    if parsed.iter().all(|option| option.content.is_valid()) {
        parsed
    } else {
        Vec::new()
    }
}

fn row_tags(connection: &Connection, question_id: i64) -> AppResult<Vec<String>> {
    let mut statement = connection.prepare(
        "SELECT t.name AS name FROM question_tags qt JOIN tags t ON t.id = qt.tag_id WHERE qt.question_id = ? ORDER BY t.name",
    )?;
    let names = statement
        .query_map([question_id], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(names)
}

pub fn row_to_question(connection: &Connection, row: &QuestionRow) -> AppResult<Question> {
    let answer: QuestionAnswer = parse_json_or(
        Some(&row.answer),
        QuestionAnswer::Text {
            value: String::new(),
        },
    );
    Ok(Question {
        id: row.id,
        legacy_id: row.legacy_id,
        question_type: QuestionType::parse(&row.question_type).unwrap_or(QuestionType::ShortAnswer),
        stem: parse_content(&row.stem),
        options: parse_options(&row.options),
        answer,
        explanation: row
            .explanation
            .as_deref()
            .filter(|text| !text.is_empty())
            .map(parse_content),
        tags: row_tags(connection, row.id)?,
        subject_id: row.subject_id,
        created_at: row.created_at.clone(),
        updated_at: row.updated_at.clone(),
    })
}

pub fn build_search_text(input: &QuestionInput) -> String {
    let mut parts: Vec<String> = vec![input.stem.search_text()];
    for option in &input.options {
        parts.push(option.content.search_text());
    }
    if let QuestionAnswer::Text { value } = &input.answer {
        parts.push(value.clone());
    }
    parts.extend(input.tags.iter().cloned());
    normalize_search_text(&parts.join(" "))
}

fn ensure_tags(connection: &Connection, tag_names: &[String]) -> AppResult<Vec<i64>> {
    let mut ids: Vec<i64> = Vec::new();
    for raw_name in tag_names {
        let name = raw_name.trim();
        if name.is_empty() {
            continue;
        }
        connection.execute(
            "INSERT INTO tags (name, created_at) VALUES (?, ?) ON CONFLICT(name) DO NOTHING",
            params![name, now_iso()],
        )?;
        let id: Option<i64> = connection
            .query_row("SELECT id FROM tags WHERE name = ?", [name], |row| {
                row.get(0)
            })
            .optional()?;
        if let Some(id) = id {
            ids.push(id);
        }
    }
    let mut seen = BTreeSet::new();
    ids.retain(|id| seen.insert(*id));
    Ok(ids)
}

fn set_question_tags(connection: &Connection, question_id: i64, tag_ids: &[i64]) -> AppResult<()> {
    connection.execute(
        "DELETE FROM question_tags WHERE question_id = ?",
        [question_id],
    )?;
    let mut statement = connection
        .prepare("INSERT OR IGNORE INTO question_tags (question_id, tag_id) VALUES (?, ?)")?;
    for tag_id in tag_ids {
        statement.execute(params![question_id, tag_id])?;
    }
    Ok(())
}

pub fn list(connection: &Connection, filter: &QuestionListFilter) -> AppResult<QuestionListResult> {
    let offset = filter.offset.unwrap_or(0);
    let limit = filter.limit.unwrap_or(50);
    let mut conditions: Vec<&str> = Vec::new();
    let mut values: Vec<Value> = Vec::new();

    if let Some(search) = filter
        .search
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
    {
        conditions.push("q.search_text LIKE ?");
        values.push(Value::Text(format!("%{}%", normalize_search_text(search))));
    }
    if let Some(question_type) = filter.question_type {
        conditions.push("q.type = ?");
        values.push(Value::Text(question_type.as_str().to_string()));
    }
    if let Some(subject_id) = filter.subject_id {
        conditions.push("q.subject_id = ?");
        values.push(Value::Integer(subject_id));
    }
    if let Some(tag) = filter.tag.as_deref() {
        conditions.push(
            "EXISTS (SELECT 1 FROM question_tags qt JOIN tags t ON t.id = qt.tag_id WHERE qt.question_id = q.id AND t.name = ?)",
        );
        values.push(Value::Text(tag.to_string()));
    }

    let where_clause = if conditions.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", conditions.join(" AND "))
    };
    let order = if filter.sort.as_deref() == Some("oldest") {
        "ASC"
    } else {
        "DESC"
    };

    let total: i64 = connection.query_row(
        &format!("SELECT COUNT(*) AS total FROM questions q {where_clause}"),
        params_from_iter(values.iter()),
        |row| row.get(0),
    )?;

    let mut page_values = values;
    page_values.push(Value::Integer(i64::from(limit)));
    page_values.push(Value::Integer(i64::from(offset)));

    let mut statement = connection.prepare(&format!(
        "SELECT q.* FROM questions q {where_clause} ORDER BY q.created_at {order}, q.id {order} LIMIT ? OFFSET ?"
    ))?;
    let rows = statement
        .query_map(params_from_iter(page_values.iter()), row_from)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let items = rows
        .iter()
        .map(|row| row_to_question(connection, row))
        .collect::<AppResult<Vec<_>>>()?;

    Ok(QuestionListResult {
        items,
        total,
        offset,
        limit,
    })
}

pub fn get(connection: &Connection, id: i64) -> AppResult<Option<Question>> {
    let row = connection
        .query_row("SELECT * FROM questions WHERE id = ?", [id], row_from)
        .optional()?;
    row.as_ref()
        .map(|row| row_to_question(connection, row))
        .transpose()
}

pub fn create(
    connection: &Connection,
    input: &QuestionInput,
    legacy_id: Option<i64>,
) -> AppResult<Question> {
    transaction(connection, || {
        let stamp = now_iso();
        connection.execute(
            "INSERT INTO questions (legacy_id, type, stem, options, answer, explanation, subject_id, search_text, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                legacy_id,
                input.question_type.as_str(),
                to_json(&input.stem),
                to_json(&input.options),
                to_json(&input.answer),
                input.explanation.as_ref().map(to_json),
                input.subject_id,
                build_search_text(input),
                stamp,
                stamp,
            ],
        )?;
        let id = connection.last_insert_rowid();
        set_question_tags(connection, id, &ensure_tags(connection, &input.tags)?)?;
        get(connection, id)?.ok_or_else(|| AppError::handler("題目建立後無法讀取"))
    })
}

pub fn update(connection: &Connection, id: i64, input: &QuestionInput) -> AppResult<Question> {
    transaction(connection, || {
        let changed = connection.execute(
            "UPDATE questions SET type = ?, stem = ?, options = ?, answer = ?, explanation = ?, subject_id = ?, search_text = ?, updated_at = ?
             WHERE id = ?",
            params![
                input.question_type.as_str(),
                to_json(&input.stem),
                to_json(&input.options),
                to_json(&input.answer),
                input.explanation.as_ref().map(to_json),
                input.subject_id,
                build_search_text(input),
                now_iso(),
                id,
            ],
        )?;
        if changed == 0 {
            return Err(AppError::handler("找不到要更新的題目"));
        }
        set_question_tags(connection, id, &ensure_tags(connection, &input.tags)?)?;
        get(connection, id)?.ok_or_else(|| AppError::handler("題目更新後無法讀取"))
    })
}

pub fn delete(connection: &Connection, ids: &[i64]) -> AppResult<usize> {
    transaction(connection, || {
        let mut deleted = 0usize;
        for id in ids {
            deleted += connection.execute("DELETE FROM questions WHERE id = ?", [id])?;
        }
        Ok(deleted)
    })
}

pub fn all(connection: &Connection) -> AppResult<Vec<Question>> {
    let mut statement = connection.prepare("SELECT * FROM questions ORDER BY id ASC")?;
    let rows = statement
        .query_map([], row_from)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows.iter()
        .map(|row| row_to_question(connection, row))
        .collect()
}

pub fn stats(connection: &Connection) -> AppResult<serde_json::Value> {
    let mut by_type = serde_json::Map::new();
    for question_type in QUESTION_TYPES {
        by_type.insert(question_type.as_str().to_string(), json!(0));
    }
    {
        let mut statement =
            connection.prepare("SELECT type, COUNT(*) FROM questions GROUP BY type")?;
        let rows = statement.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })?;
        for row in rows {
            let (name, total) = row?;
            if QuestionType::parse(&name).is_some() {
                by_type.insert(name, json!(total));
            }
        }
    }
    let total: i64 =
        connection.query_row("SELECT COUNT(*) FROM questions", [], |row| row.get(0))?;
    let tag_count: i64 = connection.query_row("SELECT COUNT(*) FROM tags", [], |row| row.get(0))?;
    let subject_count: i64 =
        connection.query_row("SELECT COUNT(*) FROM subjects", [], |row| row.get(0))?;
    let mut statement =
        connection.prepare("SELECT * FROM questions ORDER BY created_at DESC, id DESC LIMIT 5")?;
    let recent = statement
        .query_map([], row_from)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let recent_questions = recent
        .iter()
        .map(|row| row_to_question(connection, row))
        .collect::<AppResult<Vec<_>>>()?;

    Ok(json!({
        "total": total,
        "byType": by_type,
        "tagCount": tag_count,
        "subjectCount": subject_count,
        "recentQuestions": recent_questions,
    }))
}

pub fn find_by_legacy_id(connection: &Connection, legacy_id: i64) -> AppResult<Option<Question>> {
    let row = connection
        .query_row(
            "SELECT * FROM questions WHERE legacy_id = ?",
            [legacy_id],
            row_from,
        )
        .optional()?;
    row.as_ref()
        .map(|row| row_to_question(connection, row))
        .transpose()
}
