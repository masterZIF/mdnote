// 搜索结果高亮 + 上下文摘要，用于 search 命令的预览输出

// 摘要片段，带高亮位置信息
#[derive(Debug, Clone, PartialEq)]
pub struct Snippet {
    pub text: String,
    // 每个匹配区间的 (start, end)，字符级，左闭右开
    pub matches: Vec<(usize, usize)>,
}

impl Snippet {
    // ANSI 粗体黄色高亮，非终端环境调用 plain() 就好
    pub fn render_highlighted(&self) -> String {
        if self.matches.is_empty() {
            return self.text.clone();
        }

        let chars: Vec<char> = self.text.chars().collect();
        let mut result = String::with_capacity(self.text.len() + self.matches.len() * 16);
        let mut cursor = 0_usize;

        for &(start, end) in &self.matches {
            result.extend(chars[cursor..start.min(chars.len())].iter());
            if start < chars.len() {
                result.push_str("\x1b[1;33m");
                result.extend(chars[start..end.min(chars.len())].iter());
                result.push_str("\x1b[0m");
            }
            cursor = end.min(chars.len());
        }
        result.extend(chars[cursor..].iter());
        result
    }

    pub fn plain(&self) -> &str {
        &self.text
    }
}

/// 从 Markdown 文本中提取关键词周围的上下文摘要。
///
/// 返回 `None` 表示正文中找不到任何关键词。
pub fn extract_snippet(content: &str, keywords: &[&str], context_chars: usize) -> Option<Snippet> {
    let plain = strip_markdown(content);
    let plain_lower = plain.to_lowercase();

    // 找第一个命中词的位置，作为摘要中心
    let first_match = keywords.iter().find_map(|kw| {
        let kw_lower = kw.to_lowercase();
        find_char_pos(&plain_lower, &kw_lower)
    })?;

    let chars: Vec<char> = plain.chars().collect();
    let snippet_start = first_match.saturating_sub(context_chars);
    let snippet_end = (first_match + context_chars * 2).min(chars.len());

    let prefix = if snippet_start > 0 { "…" } else { "" };
    let suffix = if snippet_end < chars.len() { "…" } else { "" };
    let snippet_text = format!(
        "{}{}{}",
        prefix,
        chars[snippet_start..snippet_end].iter().collect::<String>(),
        suffix
    );

    // 在截取出的摘要里重新找所有关键词的位置，用于高亮
    let snippet_lower = snippet_text.to_lowercase();
    let mut matches: Vec<(usize, usize)> = Vec::new();

    for kw in keywords {
        let kw_lower = kw.to_lowercase();
        let mut search_from = 0;
        let snippet_chars: Vec<char> = snippet_text.chars().collect();
        let snippet_lower_chars: Vec<char> = snippet_lower.chars().collect();

        while search_from < snippet_lower_chars.len() {
            if let Some(pos) = char_find(&snippet_lower_chars[search_from..], &kw_lower) {
                let abs_start = search_from + pos;
                let abs_end = abs_start + kw_lower.chars().count();
                matches.push((abs_start, abs_end));
                search_from = abs_end;
            } else {
                break;
            }
            let _ = snippet_chars.len(); // suppress unused warning
        }
    }

    matches.sort_by_key(|m| m.0);
    let matches = merge_ranges(matches);

    Some(Snippet {
        text: snippet_text,
        matches,
    })
}

// 把 Markdown 文本里的语法符号剥掉，只留可读文字
// 不是完整的 Markdown 解析，够用就行
pub fn strip_markdown(text: &str) -> String {
    let mut result = String::with_capacity(text.len());

    for line in text.lines() {
        let line = line.trim();

        // 行首的 # 是标题，去掉
        let line = if let Some(rest) = line.strip_prefix('#') {
            rest.trim_start_matches('#').trim()
        } else {
            line
        };

        // 引用块
        let line = line.trim_start_matches('>').trim();

        let line = remove_links(line);
        let line = remove_inline_markers(&line);

        if !line.is_empty() {
            result.push_str(&line);
            result.push(' ');
        }
    }

    result
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

// 把 [文字](url) 换成文字，![alt](url) 直接丢掉
fn remove_links(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;

    while i < chars.len() {
        if chars[i] == '!' && i + 1 < chars.len() && chars[i + 1] == '[' {
            if let Some(end) = find_link_end(&chars, i + 1) {
                i = end;
                continue;
            }
        } else if chars[i] == '[' {
            if let Some(bracket_end) = find_closing(&chars, i, '[', ']') {
                if bracket_end + 1 < chars.len() && chars[bracket_end + 1] == '(' {
                    if let Some(paren_end) = find_closing(&chars, bracket_end + 1, '(', ')') {
                        result.extend(&chars[i + 1..bracket_end]);
                        i = paren_end + 1;
                        continue;
                    }
                }
            }
        }
        result.push(chars[i]);
        i += 1;
    }
    result
}

fn remove_inline_markers(text: &str) -> String {
    let mut s = text.to_string();
    for marker in &["**", "__", "*", "_", "`"] {
        s = s.replace(marker, "");
    }
    s
}

fn find_closing(chars: &[char], start: usize, open: char, close: char) -> Option<usize> {
    let mut depth = 0;
    for (i, &c) in chars.iter().enumerate().skip(start) {
        if c == open {
            depth += 1;
        } else if c == close {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
        }
    }
    None
}

fn find_link_end(chars: &[char], bracket_start: usize) -> Option<usize> {
    let bracket_end = find_closing(chars, bracket_start, '[', ']')?;
    if bracket_end + 1 < chars.len() && chars[bracket_end + 1] == '(' {
        find_closing(chars, bracket_end + 1, '(', ')').map(|e| e + 1)
    } else {
        None
    }
}

// 用 windows 滑窗做字符级子串搜索，因为 str::find 是字节级的，处理中文会出问题
fn find_char_pos(haystack: &str, needle: &str) -> Option<usize> {
    let h_chars: Vec<char> = haystack.chars().collect();
    let n_chars: Vec<char> = needle.chars().collect();
    if n_chars.is_empty() || h_chars.len() < n_chars.len() {
        return None;
    }
    h_chars
        .windows(n_chars.len())
        .position(|w| w == n_chars.as_slice())
}

fn char_find(haystack: &[char], needle: &str) -> Option<usize> {
    let n_chars: Vec<char> = needle.chars().collect();
    if n_chars.is_empty() || haystack.len() < n_chars.len() {
        return None;
    }
    haystack
        .windows(n_chars.len())
        .position(|w| w == n_chars.as_slice())
}

// 合并区间列表里的重叠部分，输入需要已排序
fn merge_ranges(ranges: Vec<(usize, usize)>) -> Vec<(usize, usize)> {
    if ranges.is_empty() {
        return ranges;
    }
    let mut merged: Vec<(usize, usize)> = Vec::new();
    let mut current = ranges[0];

    for &(start, end) in &ranges[1..] {
        if start <= current.1 {
            current.1 = current.1.max(end);
        } else {
            merged.push(current);
            current = (start, end);
        }
    }
    merged.push(current);
    merged
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_strip_markdown_headings() {
        let text = "# 一级标题\n## 二级标题\n正文内容";
        let stripped = strip_markdown(text);
        assert!(!stripped.contains('#'));
        assert!(stripped.contains("一级标题"));
        assert!(stripped.contains("正文内容"));
    }

    #[test]
    fn test_strip_markdown_bold_italic() {
        let text = "**粗体** 和 *斜体* 以及 __下划线粗体__";
        let stripped = strip_markdown(text);
        assert!(!stripped.contains("**"));
        assert!(!stripped.contains("__"));
        assert!(stripped.contains("粗体"));
        assert!(stripped.contains("斜体"));
    }

    #[test]
    fn test_strip_markdown_links() {
        let text = "查看 [Rust 文档](https://doc.rust-lang.org) 了解更多";
        let stripped = strip_markdown(text);
        assert!(stripped.contains("Rust 文档"));
        assert!(!stripped.contains("https://"));
    }

    #[test]
    fn test_strip_markdown_code() {
        let text = "使用 `cargo build` 编译项目";
        let stripped = strip_markdown(text);
        assert!(!stripped.contains('`'));
        assert!(stripped.contains("cargo build"));
    }

    #[test]
    fn test_extract_snippet_basic() {
        let content = "Rust 是一门系统编程语言。它强调内存安全和并发。ownership 是核心特性。";
        let snippet = extract_snippet(content, &["ownership"], 20);
        assert!(snippet.is_some());
        let s = snippet.unwrap();
        assert!(s.text.contains("ownership"));
    }

    #[test]
    fn test_extract_snippet_not_found() {
        let content = "这是一段不包含目标词的文字。";
        let snippet = extract_snippet(content, &["python"], 20);
        assert!(snippet.is_none());
    }

    #[test]
    fn test_extract_snippet_with_context() {
        let content = "前面有很多内容。然后出现了 keyword 关键词。后面还有内容。";
        let snippet = extract_snippet(content, &["keyword"], 10);
        assert!(snippet.is_some());
        let s = snippet.unwrap();
        assert!(s.text.contains("keyword"));
    }

    #[test]
    fn test_snippet_render_highlighted() {
        let snippet = Snippet {
            text: "hello world".to_string(),
            matches: vec![(6, 11)],
        };
        let rendered = snippet.render_highlighted();
        assert!(rendered.contains("\x1b[1;33m"));
        assert!(rendered.contains("world"));
        assert!(rendered.contains("\x1b[0m"));
    }

    #[test]
    fn test_snippet_no_matches_render() {
        let snippet = Snippet {
            text: "plain text".to_string(),
            matches: vec![],
        };
        assert_eq!(snippet.render_highlighted(), "plain text");
    }

    #[test]
    fn test_merge_ranges_overlap() {
        let ranges = vec![(0, 5), (3, 8), (10, 15)];
        let merged = merge_ranges(ranges);
        assert_eq!(merged, vec![(0, 8), (10, 15)]);
    }

    #[test]
    fn test_merge_ranges_adjacent() {
        let ranges = vec![(0, 5), (5, 10)];
        let merged = merge_ranges(ranges);
        assert_eq!(merged, vec![(0, 10)]);
    }

    #[test]
    fn test_merge_ranges_empty() {
        let ranges: Vec<(usize, usize)> = vec![];
        assert!(merge_ranges(ranges).is_empty());
    }

    #[test]
    fn test_find_char_pos() {
        assert_eq!(find_char_pos("hello world", "world"), Some(6));
        assert_eq!(find_char_pos("hello", "xyz"), None);
        assert_eq!(find_char_pos("rust语言", "语言"), Some(4));
    }

    #[test]
    fn test_strip_markdown_blockquote() {
        let text = "> 这是引用的内容";
        let stripped = strip_markdown(text);
        assert!(!stripped.starts_with('>'));
        assert!(stripped.contains("这是引用的内容"));
    }
}
