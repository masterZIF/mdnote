use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NoteMetadata {
    // 取第一个 # 一级标题；没有的话用文件名
    pub title: String,
    // 正文里的 #tag，排除 Markdown 标题行，存的是去重后的小写形式
    pub tags: Vec<String>,
    pub word_count: usize,
    pub created_at: String,
}

pub fn parse_metadata(content: &str, filename: &str, created_at: &str) -> NoteMetadata {
    let title = extract_title(content).unwrap_or_else(|| filename.to_string());
    let tags = extract_tags(content);
    let word_count = tokenize(content).len();
    NoteMetadata {
        title,
        tags,
        word_count,
        created_at: created_at.to_string(),
    }
}

pub fn extract_title(content: &str) -> Option<String> {
    for line in content.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("# ") {
            let title = rest.trim().to_string();
            if !title.is_empty() {
                return Some(title);
            }
        }
    }
    None
}

// 不能直接 split('#') 来提取标签，因为 Markdown 标题行也是 # 开头
// 所以要逐字符扫，先判断当前行是不是标题，再找 #tag
pub fn extract_tags(content: &str) -> Vec<String> {
    let mut tags: Vec<String> = Vec::new();
    let mut in_code_block = false;

    for line in content.lines() {
        let trimmed = line.trim();

        // 检查是否进入/离开代码块
        if trimmed.starts_with("```") {
            in_code_block = !in_code_block;
            continue;
        }

        if in_code_block {
            continue;
        }

        // 标题行（# 后面跟空格）跳过整行，不做标签提取
        if trimmed.starts_with('#') {
            let after_hashes = trimmed.trim_start_matches('#');
            if after_hashes.starts_with(' ') || after_hashes.is_empty() {
                continue;
            }
        }

        // 逐字符扫，只有 # 前面是空白（或行首）才算标签起始
        let chars: Vec<char> = line.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            if chars[i] == '#' {
                let preceded_by_space = i == 0 || chars[i - 1].is_whitespace();
                if preceded_by_space && i + 1 < chars.len() {
                    let start = i + 1;
                    let mut end = start;
                    while end < chars.len() && is_tag_char(chars[end]) {
                        end += 1;
                    }
                    if end > start {
                        let tag: String = chars[start..end].iter().collect();
                        let tag_lower = tag.to_lowercase();
                        if !tags.contains(&tag_lower) {
                            tags.push(tag_lower);
                        }
                        i = end;
                        continue;
                    }
                }
            }
            i += 1;
        }
    }

    tags
}

fn is_tag_char(c: char) -> bool {
    // 中文范围 4e00-9fff 是 CJK 基本汉字，能覆盖常用汉字
    c.is_alphanumeric() || c == '_' || ('\u{4e00}'..='\u{9fff}').contains(&c)
}

// 分词比较简单：按空白切，去掉 Markdown 标点，过滤短词和纯数字
// 中文分词的问题暂时不处理，搜索中文词组的话用户可以手动加空格
// TODO: 考虑接 jieba-rs 做更准确的中文分词
pub fn tokenize(text: &str) -> Vec<String> {
    text.split_whitespace()
        .map(|word| {
            word.chars()
                .filter(|c| !is_markdown_punct(*c))
                .collect::<String>()
                .to_lowercase()
        })
        .filter(|word| word.len() >= 2 && !word.chars().all(|c| c.is_ascii_digit()))
        .collect()
}

fn is_markdown_punct(c: char) -> bool {
    matches!(
        c,
        '#' | '*' | '_' | '`' | '[' | ']' | '(' | ')' | '>' | '-' | '!' | '~' | '|'
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extract_title_with_heading() {
        let content = "# Rust 所有权\n\n这是正文。";
        assert_eq!(extract_title(content), Some("Rust 所有权".to_string()));
    }

    #[test]
    fn test_extract_title_no_heading() {
        let content = "这是正文，没有标题。\n## 二级标题";
        assert_eq!(extract_title(content), None);
    }

    #[test]
    fn test_extract_title_ignores_h2() {
        let content = "## 二级标题\n# 一级标题";
        // 第一行是 ##，不是一级，第二行才是
        assert_eq!(extract_title(content), Some("一级标题".to_string()));
    }

    #[test]
    fn test_extract_tags_basic() {
        let content = "这是一篇关于 #rust #编程 的笔记";
        let tags = extract_tags(content);
        assert!(tags.contains(&"rust".to_string()));
        assert!(tags.contains(&"编程".to_string()));
    }

    #[test]
    fn test_extract_tags_not_heading() {
        // 行首 # 标题不应被当作标签
        let content = "# 这是标题\n## 二级标题\n正文 #tag1";
        let tags = extract_tags(content);
        assert!(!tags.contains(&"这是标题".to_string()));
        assert!(tags.contains(&"tag1".to_string()));
    }

    #[test]
    fn test_extract_tags_dedup() {
        let content = "标签 #rust 和 #rust 重复了";
        let tags = extract_tags(content);
        assert_eq!(tags.iter().filter(|t| t.as_str() == "rust").count(), 1);
    }

    #[test]
    fn test_extract_tags_case_insensitive() {
        let content = "标签 #Rust 转小写";
        let tags = extract_tags(content);
        assert!(tags.contains(&"rust".to_string()));
    }

    #[test]
    fn test_tokenize_basic() {
        let tokens = tokenize("hello world");
        assert!(tokens.contains(&"hello".to_string()));
        assert!(tokens.contains(&"world".to_string()));
    }

    #[test]
    fn test_tokenize_filters_short_words() {
        let tokens = tokenize("a bb ccc");
        assert!(!tokens.contains(&"a".to_string()));
        assert!(tokens.contains(&"bb".to_string()));
        assert!(tokens.contains(&"ccc".to_string()));
    }

    #[test]
    fn test_tokenize_lowercase() {
        let tokens = tokenize("Hello WORLD Rust");
        assert!(tokens.contains(&"hello".to_string()));
        assert!(tokens.contains(&"world".to_string()));
        assert!(tokens.contains(&"rust".to_string()));
    }

    #[test]
    fn test_tokenize_filters_pure_numbers() {
        let tokens = tokenize("item1 42 hello 2024");
        assert!(!tokens.contains(&"42".to_string()));
        assert!(!tokens.contains(&"2024".to_string()));
        // item1 包含字母，不是纯数字，应保留
        assert!(tokens.contains(&"item1".to_string()));
    }

    #[test]
    fn test_tokenize_strips_markdown_punct() {
        let tokens = tokenize("**bold** `code` #heading");
        assert!(tokens.contains(&"bold".to_string()));
        assert!(tokens.contains(&"code".to_string()));
        assert!(tokens.contains(&"heading".to_string()));
    }

    #[test]
    fn test_parse_metadata_full() {
        let content = "# 测试笔记\n\n这是 #rust 相关内容。";
        let meta = parse_metadata(content, "test-note", "2025-01-01T00:00:00+08:00");
        assert_eq!(meta.title, "测试笔记");
        assert!(meta.tags.contains(&"rust".to_string()));
        assert!(meta.word_count > 0);
    }

    #[test]
    fn test_parse_metadata_fallback_title() {
        let content = "没有标题的笔记内容。";
        let meta = parse_metadata(content, "my-note", "2025-01-01T00:00:00+08:00");
        assert_eq!(meta.title, "my-note");
    }

    #[test]
    fn test_extract_tags_ignore_code_blocks() {
        let content = "正文包含 #rust_tag\n\n```python\n# 这是注释，不是标签\nx = #python_tag\n```\n正文尾部 #tag2";
        let tags = extract_tags(content);
        assert!(tags.contains(&"rust_tag".to_string()));
        assert!(tags.contains(&"tag2".to_string()));
        assert!(!tags.contains(&"python_tag".to_string()));
    }
}
