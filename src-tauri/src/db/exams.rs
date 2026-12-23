use super::transaction;
use crate::error::{AppError, AppResult};
use crate::model::{
    now_iso, parse_json_or, to_json, Exam, ExamInput, ExamItem, ExamItemSnapshot, ExamSettings,
    ExamSummary, ExamTemplate, ExamTemplateInput,
};
use rusqlite::{params, Connection, OptionalExtension, Row};

pub fn default_exam_settings() -> ExamSettings {
    crate::defaults::default_exam_settings()
}

pub fn parse_settings(raw: &str) -> ExamSettings {
    parse_json_or(Some(raw), default_exam_settings())
}

struct ExamRow {
    id: i64,
    title: String,
    template_id: Option<i64>,
    settings: String,
    created_at: String,
    updated_at: String,
}

fn exam_row(row: &Row<'_>) -> rusqlite::Result<ExamRow> {
    Ok(ExamRow {
        id: row.get("id")?,
        title: row.get("title")?,
        template_id: row.get("template_id")?,
        settings: row.get("settings")?,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
    })
}

struct TemplateRow {
    id: i64,
    name: String,
    settings: String,
    is_default: i64,
    created_at: String,
    updated_at: String,
}

fn template_row(row: &Row<'_>) -> rusqlite::Result<TemplateRow> {
    Ok(TemplateRow {
        id: row.get("id")?,
        name: row.get("name")?,
        settings: row.get("settings")?,
        is_default: row.get("is_default")?,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
    })
}

fn row_to_template(row: &TemplateRow) -> ExamTemplate {
    ExamTemplate {
        id: row.id,
        name: row.name.clone(),
        settings: parse_settings(&row.settings),
        is_default: row.is_default == 1,
        created_at: row.created_at.clone(),
        updated_at: row.updated_at.clone(),
    }
}

pub fn list_exams(connection: &Connection) -> AppResult<Vec<ExamSummary>> {
    let mut statement = connection.prepare(
        "SELECT e.id, e.title, e.template_id, e.created_at, e.updated_at,
                (SELECT COUNT(*) FROM exam_items i WHERE i.exam_id = e.id) AS item_count
         FROM exams e ORDER BY e.updated_at DESC",
    )?;
    let rows = statement
        .query_map([], |row| {
            Ok(ExamSummary {
                id: row.get(0)?,
                title: row.get(1)?,
                template_id: row.get(2)?,
                created_at: row.get(3)?,
                updated_at: row.get(4)?,
                item_count: row.get(5)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

pub fn get_exam(connection: &Connection, id: i64) -> AppResult<Option<Exam>> {
    let row = connection
        .query_row("SELECT * FROM exams WHERE id = ?", [id], exam_row)
        .optional()?;
    let Some(row) = row else {
        return Ok(None);
    };
    let mut statement = connection
        .prepare("SELECT * FROM exam_items WHERE exam_id = ? ORDER BY order_index ASC, id ASC")?;
    let items = statement
        .query_map([id], |item| {
            Ok(ExamItem {
                id: item.get("id")?,
                exam_id: item.get("exam_id")?,
                order_index: item.get("order_index")?,
                question_id: item.get("question_id")?,
                points: item.get("points")?,
                snapshot: parse_json_or(
                    Some(item.get::<_, String>("snapshot")?.as_str()),
                    fallback_snapshot(),
                ),
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(Some(Exam {
        id: row.id,
        title: row.title,
        template_id: row.template_id,
        settings: parse_settings(&row.settings),
        items,
        created_at: row.created_at,
        updated_at: row.updated_at,
    }))
}

fn fallback_snapshot() -> ExamItemSnapshot {
    ExamItemSnapshot {
        stem: crate::model::RichContent::empty(),
        question_type: crate::model::QuestionType::ShortAnswer,
        options: Vec::new(),
        answer: crate::model::QuestionAnswer::Text {
            value: String::new(),
        },
    }
}

fn insert_items(connection: &Connection, exam_id: i64, input: &ExamInput) -> AppResult<()> {
    let mut statement = connection.prepare(
        "INSERT INTO exam_items (exam_id, order_index, question_id, points, snapshot) VALUES (?, ?, ?, ?, ?)",
    )?;
    for (index, item) in input.items.iter().enumerate() {
        statement.execute(params![
            exam_id,
            index as i64,
            item.question_id,
            item.points,
            to_json(&item.snapshot)
        ])?;
    }
    Ok(())
}

pub fn create_exam(connection: &Connection, input: &ExamInput) -> AppResult<Exam> {
    transaction(connection, || {
        let stamp = now_iso();
        connection.execute(
            "INSERT INTO exams (title, template_id, settings, created_at, updated_at) VALUES (?, ?, ?, ?, ?)",
            params![input.title, input.template_id, to_json(&input.settings), stamp, stamp],
        )?;
        let id = connection.last_insert_rowid();
        insert_items(connection, id, input)?;
        get_exam(connection, id)?.ok_or_else(|| AppError::handler("考卷建立後無法讀取"))
    })
}

pub fn update_exam(connection: &Connection, id: i64, input: &ExamInput) -> AppResult<Exam> {
    transaction(connection, || {
        let changed = connection.execute(
            "UPDATE exams SET title = ?, template_id = ?, settings = ?, updated_at = ? WHERE id = ?",
            params![input.title, input.template_id, to_json(&input.settings), now_iso(), id],
        )?;
        if changed == 0 {
            return Err(AppError::handler("找不到要更新的考卷"));
        }
        connection.execute("DELETE FROM exam_items WHERE exam_id = ?", [id])?;
        insert_items(connection, id, input)?;
        get_exam(connection, id)?.ok_or_else(|| AppError::handler("考卷更新後無法讀取"))
    })
}

pub fn delete_exam(connection: &Connection, id: i64) -> AppResult<()> {
    connection.execute("DELETE FROM exams WHERE id = ?", [id])?;
    Ok(())
}

pub fn duplicate_exam(connection: &Connection, id: i64) -> AppResult<Exam> {
    let source =
        get_exam(connection, id)?.ok_or_else(|| AppError::handler("找不到要複製的考卷"))?;
    create_exam(
        connection,
        &ExamInput {
            title: format!("{}（複本）", source.title),
            template_id: source.template_id,
            settings: source.settings,
            items: source
                .items
                .into_iter()
                .map(|item| crate::model::ExamItemInput {
                    question_id: item.question_id,
                    points: item.points,
                    snapshot: item.snapshot,
                })
                .collect(),
        },
    )
}

pub fn list_templates(connection: &Connection) -> AppResult<Vec<ExamTemplate>> {
    let mut statement =
        connection.prepare("SELECT * FROM exam_templates ORDER BY is_default DESC, name ASC")?;
    let rows = statement
        .query_map([], template_row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows.iter().map(row_to_template).collect())
}

pub fn get_template(connection: &Connection, id: i64) -> AppResult<Option<ExamTemplate>> {
    let row = connection
        .query_row(
            "SELECT * FROM exam_templates WHERE id = ?",
            [id],
            template_row,
        )
        .optional()?;
    Ok(row.as_ref().map(row_to_template))
}

pub fn create_template(
    connection: &Connection,
    input: &ExamTemplateInput,
) -> AppResult<ExamTemplate> {
    transaction(connection, || {
        let stamp = now_iso();
        if input.is_default {
            connection.execute("UPDATE exam_templates SET is_default = 0", [])?;
        }
        connection.execute(
            "INSERT INTO exam_templates (name, settings, is_default, created_at, updated_at) VALUES (?, ?, ?, ?, ?)",
            params![input.name, to_json(&input.settings), i64::from(input.is_default), stamp, stamp],
        )?;
        get_template(connection, connection.last_insert_rowid())?
            .ok_or_else(|| AppError::handler("範本建立後無法讀取"))
    })
}

pub fn update_template(
    connection: &Connection,
    id: i64,
    input: &ExamTemplateInput,
) -> AppResult<ExamTemplate> {
    transaction(connection, || {
        if input.is_default {
            connection.execute("UPDATE exam_templates SET is_default = 0", [])?;
        }
        connection.execute(
            "UPDATE exam_templates SET name = ?, settings = ?, is_default = ?, updated_at = ? WHERE id = ?",
            params![input.name, to_json(&input.settings), i64::from(input.is_default), now_iso(), id],
        )?;
        get_template(connection, id)?.ok_or_else(|| AppError::handler("範本更新後無法讀取"))
    })
}

pub fn duplicate_template(connection: &Connection, id: i64) -> AppResult<ExamTemplate> {
    let source =
        get_template(connection, id)?.ok_or_else(|| AppError::handler("找不到要複製的範本"))?;
    create_template(
        connection,
        &ExamTemplateInput {
            name: format!("{}（複本）", source.name),
            settings: source.settings,
            is_default: false,
        },
    )
}

pub fn delete_template(connection: &Connection, id: i64) -> AppResult<()> {
    connection.execute("DELETE FROM exam_templates WHERE id = ?", [id])?;
    Ok(())
}

pub fn set_default_template(connection: &Connection, id: i64) -> AppResult<()> {
    transaction(connection, || {
        connection.execute("UPDATE exam_templates SET is_default = 0", [])?;
        connection.execute(
            "UPDATE exam_templates SET is_default = 1, updated_at = ? WHERE id = ?",
            params![now_iso(), id],
        )?;
        Ok(())
    })
}
