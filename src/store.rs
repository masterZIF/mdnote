use crate::error::{NoteError, Result};
use crate::parser::{self, NoteMetadata};
use chrono::{DateTime, Local};
use std::path::{Path, PathBuf};

/// 笔记文件系统操作模块，管理笔记目录中的 `.md` 文件增删读列。
pub struct NoteStore {
    /// 笔记存储目录，默认 `~/.mdnote/notes/`
    pub notes_dir: PathBuf,
    /// 索引文件路径，默认 `~/.mdnote/index.json`
    pub index_path: PathBuf,
}

impl NoteStore {
    /// 初始化 NoteStore，确保必要目录存在。
    ///
    /// 笔记目录优先读取环境变量 `MDNOTE_DIR`，否则使用 `~/.mdnote/notes/`。
    pub fn new() -> Result<Self> {
        let base_dir = if let Ok(custom) = std::env::var("MDNOTE_DIR") {
            PathBuf::from(custom)
        } else {
            let home = home::home_dir().ok_or(NoteError::HomeDirNotFound)?;
            home.join(".mdnote")
        };

        let notes_dir = base_dir.join("notes");
        let index_path = base_dir.join("index.json");

        std::fs::create_dir_all(&notes_dir)?;

        Ok(Self {
            notes_dir,
            index_path,
        })
    }

    /// 创建新笔记，内容写入 `<notes_dir>/<slug>.md`。
    ///
    /// 如果同名文件已存在则返回错误。
    /// 返回创建的文件绝对路径。
    pub fn create_note(&self, title: &str, content: &str) -> Result<PathBuf> {
        let filename = Self::title_to_filename(title);
        let path = self.notes_dir.join(&filename);

        if path.exists() {
            return Err(NoteError::NoteNotFound(format!(
                "笔记 `{}` 已存在，请换一个标题",
                filename
            )));
        }

        // 若内容开头没有一级标题则自动插入
        let final_content = if parser::extract_title(content).is_none() {
            format!("# {}\n\n{}", title, content)
        } else {
            content.to_string()
        };

        std::fs::write(&path, final_content)?;
        Ok(path)
    }

    /// 读取笔记的原始 Markdown 文本内容。
    ///
    /// `filename` 可以带或不带 `.md` 后缀。
    pub fn read_note(&self, filename: &str) -> Result<String> {
        let path = self.resolve_path(filename);
        if !path.exists() {
            return Err(NoteError::NoteNotFound(filename.to_string()));
        }
        Ok(std::fs::read_to_string(path)?)
    }

    /// 删除指定笔记文件。
    pub fn delete_note(&self, filename: &str) -> Result<()> {
        let path = self.resolve_path(filename);
        if !path.exists() {
            return Err(NoteError::NoteNotFound(filename.to_string()));
        }
        std::fs::remove_file(path)?;
        Ok(())
    }

    /// 列出笔记目录下所有 `.md` 文件的文件名（不含路径，含 `.md` 后缀）。
    pub fn list_notes(&self) -> Result<Vec<String>> {
        let mut names: Vec<String> = std::fs::read_dir(&self.notes_dir)?
            .filter_map(|entry| entry.ok())
            .filter(|e| e.path().extension().map(|ext| ext == "md").unwrap_or(false))
            .filter_map(|e| e.file_name().into_string().ok())
            .collect();
        names.sort();
        Ok(names)
    }

    /// 解析笔记元数据（用于外部模块在创建/重建索引时调用）。
    pub fn load_metadata(&self, filename: &str) -> Result<NoteMetadata> {
        let path = self.resolve_path(filename);
        if !path.exists() {
            return Err(NoteError::NoteNotFound(filename.to_string()));
        }
        let content = std::fs::read_to_string(&path)?;
        let created_at = Self::get_created_at(&path)?;
        let stem = filename.trim_end_matches(".md");
        Ok(parser::parse_metadata(&content, stem, &created_at))
    }

    /// 将笔记标题转换为 slug 文件名（含 `.md` 后缀）。
    ///
    /// 规则：转小写，非字母数字中文字符替换为 `-`，去掉首尾 `-`，合并连续 `-`。
    pub fn title_to_filename(title: &str) -> String {
        let slug: String = title
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || ('\u{4e00}'..='\u{9fff}').contains(&c) {
                    c.to_lowercase().next().unwrap_or(c)
                } else {
                    '-'
                }
            })
            .collect();

        // 合并连续 '-' 并去掉首尾
        let mut result = String::new();
        let mut last_was_dash = false;
        for c in slug.chars() {
            if c == '-' {
                if !last_was_dash && !result.is_empty() {
                    result.push('-');
                }
                last_was_dash = true;
            } else {
                result.push(c);
                last_was_dash = false;
            }
        }
        let result = result.trim_end_matches('-').to_string();

        format!(
            "{}.md",
            if result.is_empty() {
                "note".to_string()
            } else {
                result
            }
        )
    }

    /// 获取文件的创建时间，格式化为 RFC3339 字符串。
    ///
    /// macOS 上使用 `created` 时间；Linux fallback 到 `modified` 时间。
    pub fn get_created_at(path: &Path) -> Result<String> {
        let meta = std::fs::metadata(path)?;
        let system_time = meta.created().or_else(|_| meta.modified())?;
        let dt: DateTime<Local> = system_time.into();
        Ok(dt.to_rfc3339())
    }

    /// 根据文件名（可含或不含 `.md`）解析为完整路径。
    fn resolve_path(&self, filename: &str) -> PathBuf {
        if filename.ends_with(".md") {
            self.notes_dir.join(filename)
        } else {
            self.notes_dir.join(format!("{}.md", filename))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn make_store(tmp: &TempDir) -> NoteStore {
        let notes_dir = tmp.path().join("notes");
        std::fs::create_dir_all(&notes_dir).unwrap();
        let index_path = tmp.path().join("index.json");
        NoteStore {
            notes_dir,
            index_path,
        }
    }

    #[test]
    fn test_title_to_filename_basic() {
        assert_eq!(
            NoteStore::title_to_filename("Hello World"),
            "hello-world.md"
        );
    }

    #[test]
    fn test_title_to_filename_spaces() {
        assert_eq!(
            NoteStore::title_to_filename("Rust 所有权"),
            "rust-所有权.md"
        );
    }

    #[test]
    fn test_title_to_filename_special_chars() {
        assert_eq!(NoteStore::title_to_filename("My Note! v2"), "my-note-v2.md");
    }

    #[test]
    fn test_title_to_filename_consecutive_dashes() {
        assert_eq!(NoteStore::title_to_filename("a  b  c"), "a-b-c.md");
    }

    #[test]
    fn test_create_and_read_note() {
        let tmp = TempDir::new().unwrap();
        let store = make_store(&tmp);
        store.create_note("Test Note", "这是测试内容。").unwrap();
        let content = store.read_note("test-note.md").unwrap();
        assert!(content.contains("这是测试内容。"));
    }

    #[test]
    fn test_create_note_adds_title() {
        let tmp = TempDir::new().unwrap();
        let store = make_store(&tmp);
        // 内容中没有标题，应该自动插入
        store.create_note("Auto Title", "正文内容").unwrap();
        let content = store.read_note("auto-title").unwrap();
        assert!(content.contains("# Auto Title"));
    }

    #[test]
    fn test_create_note_duplicate_fails() {
        let tmp = TempDir::new().unwrap();
        let store = make_store(&tmp);
        store.create_note("Dup Note", "内容").unwrap();
        assert!(store.create_note("Dup Note", "内容2").is_err());
    }

    #[test]
    fn test_delete_note() {
        let tmp = TempDir::new().unwrap();
        let store = make_store(&tmp);
        store.create_note("Delete Me", "内容").unwrap();
        store.delete_note("delete-me").unwrap();
        assert!(store.read_note("delete-me").is_err());
    }

    #[test]
    fn test_list_notes() {
        let tmp = TempDir::new().unwrap();
        let store = make_store(&tmp);
        store.create_note("Note One", "内容1").unwrap();
        store.create_note("Note Two", "内容2").unwrap();
        let list = store.list_notes().unwrap();
        assert_eq!(list.len(), 2);
        assert!(list.contains(&"note-one.md".to_string()));
        assert!(list.contains(&"note-two.md".to_string()));
    }

    #[test]
    fn test_read_note_without_extension() {
        let tmp = TempDir::new().unwrap();
        let store = make_store(&tmp);
        store.create_note("Ext Test", "内容").unwrap();
        // 不带 .md 也能读
        let content = store.read_note("ext-test").unwrap();
        assert!(content.contains("内容"));
    }
}
