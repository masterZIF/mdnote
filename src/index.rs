use crate::error::{NoteError, Result};
use crate::parser::{self, NoteMetadata};
use crate::store::NoteStore;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

/// 一次搜索的结果条目。
#[derive(Debug)]
pub struct SearchResult {
    /// 笔记文件名（含 `.md`）
    pub filename: String,
    /// 笔记元数据
    pub metadata: NoteMetadata,
    /// 相关度得分（匹配词的词频之和）
    pub score: usize,
}

/// 可搜索对象的抽象 trait。
///
/// 实现此 trait 的类型可以进行关键词搜索和标签过滤。
pub trait Searchable {
    /// 按关键词（AND 语义）搜索，返回按相关度降序排列的结果。
    fn search(&self, keywords: &[&str]) -> Vec<SearchResult>;

    /// 按标签名过滤，返回包含该标签的所有笔记元数据引用。
    fn filter_by_tag<'a>(&'a self, tag: &str) -> Vec<&'a NoteMetadata>;
}

/// 倒排索引数据结构。
///
/// 将词映射到包含该词的笔记及其词频，支持全文关键词搜索。
/// 可序列化为 JSON 持久化到磁盘。
#[derive(Debug, Serialize, Deserialize)]
pub struct InvertedIndex {
    /// 倒排表：词（小写）-> Vec<(文件名, 词频)>
    pub entries: HashMap<String, Vec<(String, usize)>>,
    /// 笔记元数据表：文件名（含 `.md`）-> NoteMetadata
    pub notes: HashMap<String, NoteMetadata>,
}

impl Default for InvertedIndex {
    fn default() -> Self {
        Self::new()
    }
}

impl InvertedIndex {
    /// 创建一个空的倒排索引。
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
            notes: HashMap::new(),
        }
    }

    /// 从磁盘加载索引文件（JSON 格式）。
    ///
    /// 文件不存在时返回 `NoteError::IndexError`，解析失败时返回 `NoteError::IndexCorrupted`。
    pub fn load(index_path: &Path) -> Result<Self> {
        if !index_path.exists() {
            return Err(NoteError::IndexError);
        }
        let data = std::fs::read_to_string(index_path)?;
        let index: InvertedIndex =
            serde_json::from_str(&data).map_err(|e| NoteError::IndexCorrupted(e.to_string()))?;
        Ok(index)
    }

    /// 将当前索引序列化为 JSON 并保存到磁盘。
    pub fn save(&self, index_path: &Path) -> Result<()> {
        let data = serde_json::to_string_pretty(self)?;
        std::fs::write(index_path, data)?;
        Ok(())
    }

    /// 将单篇笔记加入索引。
    ///
    /// 若该文件名已存在索引中，先移除旧条目再重新添加，实现幂等更新。
    pub fn add_note(&mut self, filename: &str, content: &str, metadata: NoteMetadata) {
        // 先移除旧条目（幂等）
        self.remove_note(filename);

        // 分词并计算词频
        let tokens = parser::tokenize(content);
        let mut freq: HashMap<String, usize> = HashMap::new();
        for token in tokens {
            *freq.entry(token).or_insert(0) += 1;
        }

        // 更新倒排表
        for (word, count) in freq {
            self.entries
                .entry(word)
                .or_default()
                .push((filename.to_string(), count));
        }

        // 保存元数据
        self.notes.insert(filename.to_string(), metadata);
    }

    /// 从索引中移除一篇笔记的所有条目。
    pub fn remove_note(&mut self, filename: &str) {
        self.notes.remove(filename);
        for postings in self.entries.values_mut() {
            postings.retain(|(f, _)| f != filename);
        }
        // 清理空的词条
        self.entries.retain(|_, v| !v.is_empty());
    }

    /// 将另一个倒排索引合并到当前索引中。
    pub fn merge(&mut self, other: InvertedIndex) {
        // 合并笔记元数据表
        self.notes.extend(other.notes);

        // 合并倒排表
        for (word, postings) in other.entries {
            self.entries.entry(word).or_default().extend(postings);
        }
    }

    /// 使用单次分词并行构建单个笔记的子索引。
    pub fn build_single_note_index(filename: &str, content: &str, created_at: &str) -> Self {
        let title = parser::extract_title(content)
            .unwrap_or_else(|| filename.trim_end_matches(".md").to_string());
        let tags = parser::extract_tags(content);
        let tokens = parser::tokenize(content);
        let word_count = tokens.len();

        let metadata = NoteMetadata {
            title,
            tags,
            word_count,
            created_at: created_at.to_string(),
        };

        let mut freq: HashMap<String, usize> = HashMap::new();
        for token in tokens {
            *freq.entry(token).or_insert(0) += 1;
        }

        let mut entries = HashMap::new();
        for (word, count) in freq {
            entries.insert(word, vec![(filename.to_string(), count)]);
        }

        let mut notes = HashMap::new();
        notes.insert(filename.to_string(), metadata);

        Self { entries, notes }
    }

    /// 并行扫描全部 .md 文件重建倒排索引（并发 Map-Reduce 架构）。
    pub fn rebuild(store: &NoteStore) -> Result<Self> {
        let filenames = store.list_notes()?;

        // 使用 Rayon 并行化构建各笔记子索引并通过 Reduce 进行分治树状合并
        let index = filenames
            .par_iter()
            .map(|filename| {
                let content = store.read_note(filename)?;
                let path = store.notes_dir.join(filename);
                let created_at = NoteStore::get_created_at(&path)?;
                let mini_index = Self::build_single_note_index(filename, &content, &created_at);
                Ok(mini_index)
            })
            .reduce(
                || Ok(Self::new()),
                |a: Result<Self>, b: Result<Self>| {
                    let mut a = a?;
                    let b = b?;
                    a.merge(b);
                    Ok(a)
                },
            )?;

        index.save(&store.index_path)?;
        Ok(index)
    }

    pub fn note_count(&self) -> usize {
        self.notes.len()
    }
}

impl Searchable for InvertedIndex {
    /// 按关键词进行全文搜索（AND 语义：所有关键词都必须出现）。
    ///
    /// 相关度得分 = 所有匹配词的词频之和，得分越高排名越前。
    fn search(&self, keywords: &[&str]) -> Vec<SearchResult> {
        if keywords.is_empty() {
            return Vec::new();
        }

        // 对每个关键词，找到包含该词的文件集合（词频 map）
        let mut candidate_scores: HashMap<String, usize> = HashMap::new();
        let mut is_first = true;

        for keyword in keywords {
            let kw_lower = keyword.to_lowercase();
            // 当前词命中的文件名集合
            let mut current_hits: HashMap<String, usize> = HashMap::new();

            for (word, postings) in &self.entries {
                // 支持前缀匹配：word 以 kw_lower 开头即命中
                if word.starts_with(kw_lower.as_str()) {
                    for (filename, freq) in postings {
                        *current_hits.entry(filename.clone()).or_insert(0) += freq;
                    }
                }
            }

            if is_first {
                candidate_scores = current_hits;
                is_first = false;
            } else {
                // AND 语义：只保留两个集合的交集，得分累加
                candidate_scores.retain(|f, score| {
                    if let Some(extra) = current_hits.get(f) {
                        *score += extra;
                        true
                    } else {
                        false
                    }
                });
            }
        }

        // 构建结果列表
        let mut results: Vec<SearchResult> = candidate_scores
            .into_iter()
            .filter_map(|(filename, score)| {
                self.notes.get(&filename).map(|meta| SearchResult {
                    filename,
                    metadata: meta.clone(),
                    score,
                })
            })
            .collect();

        // 按得分降序排序
        results.sort_by_key(|r| std::cmp::Reverse(r.score));
        results
    }

    /// 按标签名（不含 `#`）过滤笔记，返回包含该标签的所有笔记元数据引用。
    ///
    /// 比较时两端均转为小写，支持大小写不敏感过滤。
    fn filter_by_tag<'a>(&'a self, tag: &str) -> Vec<&'a NoteMetadata> {
        let tag_lower = tag.to_lowercase();
        self.notes
            .values()
            .filter(|meta| meta.tags.iter().any(|t| t.to_lowercase() == tag_lower))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn make_store_and_index(tmp: &TempDir) -> (NoteStore, InvertedIndex) {
        let notes_dir = tmp.path().join("notes");
        std::fs::create_dir_all(&notes_dir).unwrap();
        let index_path = tmp.path().join("index.json");
        let store = NoteStore {
            notes_dir,
            index_path,
        };
        let index = InvertedIndex::new();
        (store, index)
    }

    fn dummy_meta(title: &str, tags: Vec<&str>) -> NoteMetadata {
        NoteMetadata {
            title: title.to_string(),
            tags: tags.iter().map(|t| t.to_string()).collect(),
            word_count: 10,
            created_at: "2025-01-01T00:00:00+08:00".to_string(),
        }
    }

    #[test]
    fn test_add_and_search_single_note() {
        let tmp = TempDir::new().unwrap();
        let (_, mut index) = make_store_and_index(&tmp);
        let meta = dummy_meta("Rust 所有权", vec!["rust"]);
        index.add_note(
            "rust-ownership.md",
            "rust ownership borrowing lifetime",
            meta,
        );

        let results = index.search(&["rust"]);
        assert!(!results.is_empty());
        assert_eq!(results[0].filename, "rust-ownership.md");
    }

    #[test]
    fn test_search_and_semantics() {
        let tmp = TempDir::new().unwrap();
        let (_, mut index) = make_store_and_index(&tmp);
        index.add_note(
            "a.md",
            "rust ownership memory safety",
            dummy_meta("A", vec![]),
        );
        index.add_note("b.md", "python django web", dummy_meta("B", vec![]));

        // AND：rust AND memory 只能在 a.md 中找到
        let results = index.search(&["rust", "memory"]);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].filename, "a.md");
    }

    #[test]
    fn test_remove_note() {
        let tmp = TempDir::new().unwrap();
        let (_, mut index) = make_store_and_index(&tmp);
        index.add_note("rm.md", "remove this note", dummy_meta("Rm", vec![]));
        index.remove_note("rm.md");

        let results = index.search(&["remove"]);
        assert!(results.is_empty());
    }

    #[test]
    fn test_filter_by_tag() {
        let tmp = TempDir::new().unwrap();
        let (_, mut index) = make_store_and_index(&tmp);
        index.add_note("a.md", "content", dummy_meta("A", vec!["rust", "编程"]));
        index.add_note("b.md", "content", dummy_meta("B", vec!["python"]));

        let rust_notes = index.filter_by_tag("rust");
        assert_eq!(rust_notes.len(), 1);
        assert_eq!(rust_notes[0].title, "A");
    }

    #[test]
    fn test_search_ranking() {
        let tmp = TempDir::new().unwrap();
        let (_, mut index) = make_store_and_index(&tmp);
        // a.md 中 rust 出现更多次
        index.add_note(
            "a.md",
            "rust rust rust rust programming",
            dummy_meta("A", vec![]),
        );
        index.add_note("b.md", "rust programming language", dummy_meta("B", vec![]));

        let results = index.search(&["rust"]);
        assert_eq!(results.len(), 2);
        // a.md 应该排在第一（词频更高）
        assert_eq!(results[0].filename, "a.md");
    }

    #[test]
    fn test_save_and_load() {
        let tmp = TempDir::new().unwrap();
        let index_path = tmp.path().join("index.json");
        let mut index = InvertedIndex::new();
        index.add_note(
            "test.md",
            "hello world rust",
            dummy_meta("Test", vec!["rust"]),
        );
        index.save(&index_path).unwrap();

        let loaded = InvertedIndex::load(&index_path).unwrap();
        assert!(loaded.notes.contains_key("test.md"));
        let results = loaded.search(&["hello"]);
        assert!(!results.is_empty());
    }

    #[test]
    fn test_search_prefix_match() {
        let tmp = TempDir::new().unwrap();
        let (_, mut index) = make_store_and_index(&tmp);
        index.add_note("a.md", "rustacean loves rust", dummy_meta("A", vec![]));

        // "rust" 应该能匹配到 "rustacean"（前缀匹配）
        let results = index.search(&["rust"]);
        assert!(!results.is_empty());
    }

    #[test]
    fn test_note_count() {
        let tmp = TempDir::new().unwrap();
        let (_, mut index) = make_store_and_index(&tmp);
        assert_eq!(index.note_count(), 0);
        index.add_note("a.md", "content a", dummy_meta("A", vec![]));
        assert_eq!(index.note_count(), 1);
        index.add_note("b.md", "content b", dummy_meta("B", vec![]));
        assert_eq!(index.note_count(), 2);
        index.remove_note("a.md");
        assert_eq!(index.note_count(), 1);
    }

    #[test]
    fn test_search_empty_keywords() {
        let tmp = TempDir::new().unwrap();
        let (_, index) = make_store_and_index(&tmp);
        let results = index.search(&[]);
        assert!(results.is_empty());
    }

    #[test]
    fn test_add_note_idempotent() {
        // 同一文件名添加两次，索引中只应有一份
        let tmp = TempDir::new().unwrap();
        let (_, mut index) = make_store_and_index(&tmp);
        index.add_note("dup.md", "hello world", dummy_meta("Dup", vec![]));
        index.add_note(
            "dup.md",
            "hello world updated",
            dummy_meta("Dup v2", vec![]),
        );

        assert_eq!(index.note_count(), 1);
        assert_eq!(index.notes["dup.md"].title, "Dup v2");
    }

    #[test]
    fn test_filter_by_tag_case_insensitive() {
        let tmp = TempDir::new().unwrap();
        let (_, mut index) = make_store_and_index(&tmp);
        index.add_note("a.md", "content", dummy_meta("A", vec!["Rust"]));

        // 标签比较应大小写不敏感
        let results = index.filter_by_tag("rust");
        assert_eq!(results.len(), 1);
    }

    #[test]
    fn test_remove_nonexistent_is_noop() {
        let tmp = TempDir::new().unwrap();
        let (_, mut index) = make_store_and_index(&tmp);
        // 移除不存在的笔记不应 panic
        index.remove_note("nonexistent.md");
        assert_eq!(index.note_count(), 0);
    }

    #[test]
    fn test_search_no_results() {
        let tmp = TempDir::new().unwrap();
        let (_, mut index) = make_store_and_index(&tmp);
        index.add_note("a.md", "hello world", dummy_meta("A", vec![]));
        let results = index.search(&["nonexistent_keyword_xyz"]);
        assert!(results.is_empty());
    }

    #[test]
    fn test_rebuild_with_store() {
        let tmp = TempDir::new().unwrap();
        let notes_dir = tmp.path().join("notes");
        std::fs::create_dir_all(&notes_dir).unwrap();
        let index_path = tmp.path().join("index.json");
        let store = NoteStore {
            notes_dir: notes_dir.clone(),
            index_path,
        };

        // 写入两篇测试笔记
        std::fs::write(notes_dir.join("a.md"), "# Note A\n\nrust ownership").unwrap();
        std::fs::write(notes_dir.join("b.md"), "# Note B\n\npython django").unwrap();

        let index = InvertedIndex::rebuild(&store).unwrap();
        assert_eq!(index.note_count(), 2);

        let results = index.search(&["rust"]);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].filename, "a.md");
    }

    #[test]
    fn test_merge_and_build_single_note_index() {
        let idx1 = InvertedIndex::build_single_note_index(
            "a.md",
            "# Title A\n\nrust ownership borrowing",
            "2025-01-01T00:00:00+08:00",
        );
        let idx2 = InvertedIndex::build_single_note_index(
            "b.md",
            "# Title B\n\npython django web #tag1",
            "2025-01-02T00:00:00+08:00",
        );

        let mut merged = idx1;
        merged.merge(idx2);

        assert_eq!(merged.note_count(), 2);
        assert!(merged.notes.contains_key("a.md"));
        assert!(merged.notes.contains_key("b.md"));

        assert_eq!(merged.notes["a.md"].title, "Title A");
        assert_eq!(merged.notes["b.md"].title, "Title B");

        // Verify entries
        let results_rust = merged.search(&["rust"]);
        assert_eq!(results_rust.len(), 1);
        assert_eq!(results_rust[0].filename, "a.md");

        let results_python = merged.search(&["python"]);
        assert_eq!(results_python.len(), 1);
        assert_eq!(results_python[0].filename, "b.md");
    }
}
