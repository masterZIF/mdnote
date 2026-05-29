// 配置文件路径：~/.mdnote/config.json
// 所有字段都有默认值，第一次运行不需要手动创建

use crate::error::{NoteError, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    #[serde(default = "default_editor")]
    pub editor: String,

    #[serde(default = "default_max_search_results")]
    pub max_search_results: usize,

    // 摘要前后各取多少字符，太小会看不清上下文
    #[serde(default = "default_snippet_context_chars")]
    pub snippet_context_chars: usize,

    #[serde(default = "default_true")]
    pub show_snippets: bool,

    #[serde(default = "default_true")]
    pub color_output: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            editor: default_editor(),
            max_search_results: default_max_search_results(),
            snippet_context_chars: default_snippet_context_chars(),
            show_snippets: default_true(),
            color_output: default_true(),
        }
    }
}

impl Config {
    pub fn load_or_default(config_path: &Path) -> Self {
        Self::load(config_path).unwrap_or_default()
    }

    pub fn load(config_path: &Path) -> Result<Self> {
        if !config_path.exists() {
            return Err(NoteError::NoteNotFound(
                config_path.display().to_string(),
            ));
        }
        let text = std::fs::read_to_string(config_path)?;
        let config: Config = serde_json::from_str(&text)?;
        Ok(config)
    }

    pub fn save(&self, config_path: &Path) -> Result<()> {
        let text = serde_json::to_string_pretty(self)?;
        std::fs::write(config_path, text)?;
        Ok(())
    }

    // 优先读 MDNOTE_DIR 环境变量，方便测试和多笔记库场景
    pub fn default_path() -> Option<PathBuf> {
        let base = if let Ok(custom) = std::env::var("MDNOTE_DIR") {
            PathBuf::from(custom)
        } else {
            home::home_dir()?.join(".mdnote")
        };
        Some(base.join("config.json"))
    }

    pub fn validate(&self) -> Vec<String> {
        let mut errors = Vec::new();
        if self.editor.trim().is_empty() {
            errors.push("editor 不能为空".to_string());
        }
        if self.max_search_results == 0 {
            errors.push("max_search_results 必须大于 0".to_string());
        }
        if self.snippet_context_chars < 10 {
            errors.push("snippet_context_chars 不能小于 10".to_string());
        }
        errors
    }

    pub fn display(&self) -> String {
        format!(
            "当前配置：\n  editor                = {}\n  max_search_results    = {}\n  snippet_context_chars = {}\n  show_snippets         = {}\n  color_output          = {}",
            self.editor,
            self.max_search_results,
            self.snippet_context_chars,
            self.show_snippets,
            self.color_output,
        )
    }

    // 支持用字符串 key 动态设置字段，主要给 `config set` 命令用
    pub fn set_field(&mut self, key: &str, value: &str) -> Result<()> {
        match key {
            "editor" => {
                self.editor = value.to_string();
            }
            "max_search_results" => {
                self.max_search_results = value
                    .parse::<usize>()
                    .map_err(|_| NoteError::ParseError(format!("无效的数字: {}", value)))?;
            }
            "snippet_context_chars" => {
                self.snippet_context_chars = value
                    .parse::<usize>()
                    .map_err(|_| NoteError::ParseError(format!("无效的数字: {}", value)))?;
            }
            "show_snippets" => {
                self.show_snippets = parse_bool(value)?;
            }
            "color_output" => {
                self.color_output = parse_bool(value)?;
            }
            unknown => {
                return Err(NoteError::ParseError(format!(
                    "未知配置项: `{}`\n可配置的字段: editor, max_search_results, snippet_context_chars, show_snippets, color_output",
                    unknown
                )));
            }
        }
        Ok(())
    }
}

// 支持多种写法：true/false/1/0/yes/no/on/off，不区分大小写
fn parse_bool(s: &str) -> Result<bool> {
    match s.to_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Ok(true),
        "false" | "0" | "no" | "off" => Ok(false),
        other => Err(NoteError::ParseError(format!(
            "无效的布尔值: `{}`，期望 true/false/yes/no",
            other
        ))),
    }
}

// ── 默认值函数（serde default 要求是函数，不能是常量） ──

fn default_editor() -> String {
    std::env::var("EDITOR").unwrap_or_else(|_| "vim".to_string())
}

fn default_max_search_results() -> usize {
    20
}

fn default_snippet_context_chars() -> usize {
    80
}

fn default_true() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_config_default_values() {
        let cfg = Config::default();
        assert_eq!(cfg.max_search_results, 20);
        assert_eq!(cfg.snippet_context_chars, 80);
        assert!(cfg.show_snippets);
        assert!(cfg.color_output);
    }

    #[test]
    fn test_config_save_and_load() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("config.json");

        let mut cfg = Config::default();
        cfg.editor = "nano".to_string();
        cfg.max_search_results = 10;
        cfg.save(&path).unwrap();

        let loaded = Config::load(&path).unwrap();
        assert_eq!(loaded.editor, "nano");
        assert_eq!(loaded.max_search_results, 10);
    }

    #[test]
    fn test_config_load_nonexistent_returns_err() {
        let path = PathBuf::from("/nonexistent/config.json");
        assert!(Config::load(&path).is_err());
    }

    #[test]
    fn test_config_load_or_default_on_missing() {
        let path = PathBuf::from("/nonexistent/config.json");
        let cfg = Config::load_or_default(&path);
        // 文件不存在时应返回默认值
        assert_eq!(cfg.max_search_results, 20);
    }

    #[test]
    fn test_config_validate_ok() {
        let cfg = Config::default();
        assert!(cfg.validate().is_empty());
    }

    #[test]
    fn test_config_validate_empty_editor() {
        let mut cfg = Config::default();
        cfg.editor = "  ".to_string();
        let errors = cfg.validate();
        assert!(!errors.is_empty());
        assert!(errors[0].contains("editor"));
    }

    #[test]
    fn test_config_validate_zero_results() {
        let mut cfg = Config::default();
        cfg.max_search_results = 0;
        let errors = cfg.validate();
        assert!(!errors.is_empty());
    }

    #[test]
    fn test_config_set_field_editor() {
        let mut cfg = Config::default();
        cfg.set_field("editor", "nano").unwrap();
        assert_eq!(cfg.editor, "nano");
    }

    #[test]
    fn test_config_set_field_max_results() {
        let mut cfg = Config::default();
        cfg.set_field("max_search_results", "5").unwrap();
        assert_eq!(cfg.max_search_results, 5);
    }

    #[test]
    fn test_config_set_field_bool_true() {
        let mut cfg = Config::default();
        cfg.set_field("show_snippets", "false").unwrap();
        assert!(!cfg.show_snippets);
        cfg.set_field("show_snippets", "yes").unwrap();
        assert!(cfg.show_snippets);
    }

    #[test]
    fn test_config_set_field_invalid_key() {
        let mut cfg = Config::default();
        assert!(cfg.set_field("unknown_key", "value").is_err());
    }

    #[test]
    fn test_config_set_field_invalid_number() {
        let mut cfg = Config::default();
        assert!(cfg.set_field("max_search_results", "not_a_number").is_err());
    }

    #[test]
    fn test_config_set_field_invalid_bool() {
        let mut cfg = Config::default();
        assert!(cfg.set_field("show_snippets", "maybe").is_err());
    }

    #[test]
    fn test_parse_bool_variants() {
        for s in &["true", "1", "yes", "on", "TRUE", "YES"] {
            assert!(parse_bool(s).unwrap(), "Expected true for: {}", s);
        }
        for s in &["false", "0", "no", "off", "FALSE"] {
            assert!(!parse_bool(s).unwrap(), "Expected false for: {}", s);
        }
        assert!(parse_bool("maybe").is_err());
    }

    #[test]
    fn test_config_display_contains_fields() {
        let cfg = Config::default();
        let display = cfg.display();
        assert!(display.contains("editor"));
        assert!(display.contains("max_search_results"));
        assert!(display.contains("show_snippets"));
    }

    #[test]
    fn test_config_roundtrip_json() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("cfg.json");
        let original = Config {
            editor: "code --wait".to_string(),
            max_search_results: 15,
            snippet_context_chars: 120,
            show_snippets: false,
            color_output: true,
        };
        original.save(&path).unwrap();
        let loaded = Config::load(&path).unwrap();
        assert_eq!(loaded.editor, "code --wait");
        assert_eq!(loaded.max_search_results, 15);
        assert!(!loaded.show_snippets);
    }
}
