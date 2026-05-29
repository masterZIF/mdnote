//! 笔记导出模块。
//!
//! 支持将笔记库中的全部（或过滤后的）笔记导出为以下格式：
//! - **JSON**：包含元数据与完整正文，便于程序处理
//! - **CSV**：仅元数据，便于电子表格软件导入
//! - **Markdown 索引**：生成一个汇总所有笔记标题与标签的 Markdown 文档

use crate::error::{NoteError, Result};
use crate::index::InvertedIndex;
use crate::store::NoteStore;
use serde::{Deserialize, Serialize};

/// 导出格式枚举。
#[derive(Debug, Clone, PartialEq)]
pub enum ExportFormat {
    /// JSON 格式（含完整正文）
    Json,
    /// CSV 格式（仅元数据）
    Csv,
    /// Markdown 索引格式
    MarkdownIndex,
}

impl ExportFormat {
    /// 从字符串解析导出格式。
    ///
    /// 支持 `"json"`、`"csv"`、`"md"` / `"markdown"`（大小写不敏感）。
    pub fn from_str(s: &str) -> Result<Self> {
        match s.to_lowercase().as_str() {
            "json" => Ok(ExportFormat::Json),
            "csv" => Ok(ExportFormat::Csv),
            "md" | "markdown" => Ok(ExportFormat::MarkdownIndex),
            other => Err(NoteError::ParseError(format!(
                "不支持的导出格式: `{}`，可选: json / csv / md",
                other
            ))),
        }
    }

    /// 返回对应的文件扩展名。
    pub fn extension(&self) -> &'static str {
        match self {
            ExportFormat::Json => "json",
            ExportFormat::Csv => "csv",
            ExportFormat::MarkdownIndex => "md",
        }
    }
}

/// 单篇笔记的完整导出记录。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportRecord {
    /// 文件名（含 `.md`）
    pub filename: String,
    /// 笔记标题
    pub title: String,
    /// 标签列表
    pub tags: Vec<String>,
    /// 词数
    pub word_count: usize,
    /// 创建时间（RFC3339）
    pub created_at: String,
    /// 完整正文（JSON 格式时包含，CSV 格式时为空）
    #[serde(skip_serializing_if = "String::is_empty")]
    pub content: String,
}

/// 将笔记库导出为指定格式的字符串。
///
/// # 参数
/// * `store`  - 笔记文件系统操作句柄
/// * `index`  - 倒排索引（提供元数据）
/// * `format` - 目标导出格式
///
/// 返回格式化后的完整文本内容（调用方负责写入文件或打印）。
pub fn export_notes(
    store: &NoteStore,
    index: &InvertedIndex,
    format: &ExportFormat,
) -> Result<String> {
    let mut records: Vec<ExportRecord> = collect_records(store, index, format)?;
    // 按文件名字母序排列
    records.sort_by(|a, b| a.filename.cmp(&b.filename));

    match format {
        ExportFormat::Json => export_json(&records),
        ExportFormat::Csv => Ok(export_csv(&records)),
        ExportFormat::MarkdownIndex => Ok(export_markdown_index(&records)),
    }
}

/// 从 store 和 index 收集所有笔记的导出记录。
fn collect_records(
    store: &NoteStore,
    index: &InvertedIndex,
    format: &ExportFormat,
) -> Result<Vec<ExportRecord>> {
    let filenames = store.list_notes()?;
    let mut records = Vec::with_capacity(filenames.len());

    for filename in &filenames {
        let meta = index.notes.get(filename).cloned();

        // 若索引中无元数据则实时解析
        let meta = match meta {
            Some(m) => m,
            None => store.load_metadata(filename)?,
        };

        // JSON 格式需要读取完整正文
        let content = if *format == ExportFormat::Json {
            store.read_note(filename).unwrap_or_default()
        } else {
            String::new()
        };

        records.push(ExportRecord {
            filename: filename.clone(),
            title: meta.title,
            tags: meta.tags,
            word_count: meta.word_count,
            created_at: meta.created_at,
            content,
        });
    }

    Ok(records)
}

/// 将记录序列化为格式化 JSON 数组。
fn export_json(records: &[ExportRecord]) -> Result<String> {
    serde_json::to_string_pretty(records).map_err(NoteError::SerdeError)
}

/// 将记录序列化为 CSV 格式（含 BOM，支持 Excel 打开中文）。
///
/// 列顺序：filename, title, tags, word_count, created_at
fn export_csv(records: &[ExportRecord]) -> String {
    let mut csv = String::new();
    // CSV BOM（UTF-8）让 Excel 正确识别中文
    csv.push('\u{feff}');
    csv.push_str("filename,title,tags,word_count,created_at\n");

    for r in records {
        let tags = r.tags.join(";");
        csv.push_str(&format!(
            "{},{},{},{},{}\n",
            csv_escape(&r.filename),
            csv_escape(&r.title),
            csv_escape(&tags),
            r.word_count,
            csv_escape(&r.created_at),
        ));
    }
    csv
}

/// 对 CSV 字段值进行转义（含逗号、引号或换行的值用双引号包裹）。
fn csv_escape(s: &str) -> String {
    if s.contains(',') || s.contains('"') || s.contains('\n') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// 生成 Markdown 格式的笔记索引文档。
///
/// 输出格式：
/// ```markdown
/// # 笔记索引
///
/// | 文件名 | 标题 | 标签 | 词数 | 创建时间 |
/// |---|---|---|---|---|
/// | rust-ownership.md | Rust 所有权 | #rust | 312 | 2025-05-20 |
/// ```
fn export_markdown_index(records: &[ExportRecord]) -> String {
    let mut md = String::new();
    md.push_str("# 笔记索引\n\n");
    md.push_str(&format!(
        "共 {} 篇笔记，导出时间：{}\n\n",
        records.len(),
        current_date()
    ));
    md.push_str("| 文件名 | 标题 | 标签 | 词数 | 创建时间 |\n");
    md.push_str("|---|---|---|---|---|\n");

    for r in records {
        let tags = if r.tags.is_empty() {
            "—".to_string()
        } else {
            r.tags
                .iter()
                .map(|t| format!("#{}", t))
                .collect::<Vec<_>>()
                .join(" ")
        };
        let date = r.created_at.get(..10).unwrap_or(&r.created_at);
        md.push_str(&format!(
            "| {} | {} | {} | {} | {} |\n",
            r.filename, r.title, tags, r.word_count, date
        ));
    }

    md
}

/// 返回当前日期字符串（YYYY-MM-DD）。
fn current_date() -> String {
    let now = chrono::Local::now();
    now.format("%Y-%m-%d").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_record(filename: &str, title: &str, tags: Vec<&str>) -> ExportRecord {
        ExportRecord {
            filename: filename.to_string(),
            title: title.to_string(),
            tags: tags.iter().map(|t| t.to_string()).collect(),
            word_count: 100,
            created_at: "2025-01-01T00:00:00+08:00".to_string(),
            content: "测试内容".to_string(),
        }
    }

    #[test]
    fn test_export_format_from_str() {
        assert_eq!(ExportFormat::from_str("json").unwrap(), ExportFormat::Json);
        assert_eq!(ExportFormat::from_str("JSON").unwrap(), ExportFormat::Json);
        assert_eq!(ExportFormat::from_str("csv").unwrap(), ExportFormat::Csv);
        assert_eq!(
            ExportFormat::from_str("md").unwrap(),
            ExportFormat::MarkdownIndex
        );
        assert_eq!(
            ExportFormat::from_str("markdown").unwrap(),
            ExportFormat::MarkdownIndex
        );
        assert!(ExportFormat::from_str("xml").is_err());
    }

    #[test]
    fn test_export_format_extension() {
        assert_eq!(ExportFormat::Json.extension(), "json");
        assert_eq!(ExportFormat::Csv.extension(), "csv");
        assert_eq!(ExportFormat::MarkdownIndex.extension(), "md");
    }

    #[test]
    fn test_export_json_structure() {
        let records = vec![make_record("test.md", "测试笔记", vec!["rust"])];
        let json = export_json(&records).unwrap();
        assert!(json.contains("\"filename\""));
        assert!(json.contains("test.md"));
        assert!(json.contains("测试笔记"));
        assert!(json.contains("rust"));
    }

    #[test]
    fn test_export_json_is_valid() {
        let records = vec![
            make_record("a.md", "A 笔记", vec!["tag1"]),
            make_record("b.md", "B 笔记", vec!["tag2", "tag3"]),
        ];
        let json = export_json(&records).unwrap();
        // 验证是合法的 JSON 数组
        let parsed: Vec<serde_json::Value> = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.len(), 2);
    }

    #[test]
    fn test_export_csv_header() {
        let records = vec![make_record("note.md", "标题", vec![])];
        let csv = export_csv(&records);
        assert!(csv.contains("filename,title,tags,word_count,created_at"));
    }

    #[test]
    fn test_export_csv_content() {
        let records = vec![make_record("rust.md", "Rust 笔记", vec!["rust", "编程"])];
        let csv = export_csv(&records);
        assert!(csv.contains("rust.md"));
        assert!(csv.contains("Rust 笔记"));
        assert!(csv.contains("rust;编程"));
    }

    #[test]
    fn test_csv_escape_with_comma() {
        let escaped = csv_escape("hello, world");
        assert_eq!(escaped, "\"hello, world\"");
    }

    #[test]
    fn test_csv_escape_with_quotes() {
        let escaped = csv_escape("say \"hello\"");
        assert_eq!(escaped, "\"say \"\"hello\"\"\"");
    }

    #[test]
    fn test_csv_escape_plain() {
        let escaped = csv_escape("plain text");
        assert_eq!(escaped, "plain text");
    }

    #[test]
    fn test_export_markdown_index_structure() {
        let records = vec![make_record("note.md", "测试", vec!["rust"])];
        let md = export_markdown_index(&records);
        assert!(md.contains("# 笔记索引"));
        assert!(md.contains("| 文件名 |"));
        assert!(md.contains("note.md"));
        assert!(md.contains("#rust"));
    }

    #[test]
    fn test_export_markdown_index_no_tags() {
        let records = vec![make_record("note.md", "无标签笔记", vec![])];
        let md = export_markdown_index(&records);
        assert!(md.contains('—'));
    }

    #[test]
    fn test_export_record_serialize_skip_empty_content() {
        let mut r = make_record("test.md", "Test", vec![]);
        r.content = String::new();
        let json = serde_json::to_string(&r).unwrap();
        // content 为空时应被跳过
        assert!(!json.contains("\"content\""));
    }
}
