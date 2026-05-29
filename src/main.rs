mod cli;
mod config;
mod error;
mod export;
mod highlight;
mod index;
mod parser;
mod store;

use cli::{Commands, ConfigAction};
use config::Config;
use error::{NoteError, Result};
use export::ExportFormat;
use index::{InvertedIndex, Searchable};
use store::NoteStore;

fn main() {
    let args: Vec<String> = std::env::args().collect();

    match cli::parse_args(&args) {
        Ok(cmd) => {
            if let Err(e) = run(cmd) {
                eprintln!("错误: {}", e);
                std::process::exit(1);
            }
        }
        Err(msg) => {
            println!("{}", msg);
            if msg.starts_with("未知子命令") {
                std::process::exit(1);
            }
        }
    }
}

fn run(cmd: Commands) -> Result<()> {
    let store = NoteStore::new()?;
    let mut index = match InvertedIndex::load(&store.index_path) {
        Ok(index) => index,
        Err(NoteError::IndexError) => {
            if let Ok(notes) = store.list_notes() {
                if !notes.is_empty() {
                    eprintln!("⚠️ 警告: 检测到本地存在笔记文件，但索引文件不存在。");
                    eprintln!(
                        "   建议运行 `mdnote reindex` 重建全文索引以确保搜索和列表功能正常。\n"
                    );
                }
            }
            InvertedIndex::new()
        }
        Err(e) => return Err(e),
    };

    // 加载用户配置（文件不存在时使用默认值）
    let config_path = Config::default_path();
    let cfg = config_path
        .as_deref()
        .map(Config::load_or_default)
        .unwrap_or_default();

    match cmd {
        Commands::New { title, stdin } => cmd_new(&store, &mut index, &cfg, &title, stdin)?,
        Commands::View { filename } => cmd_view(&store, &filename)?,
        Commands::List { tag } => cmd_list(&index, tag.as_deref())?,
        Commands::Search { keywords } => cmd_search(&store, &index, &cfg, &keywords)?,
        Commands::Delete { filename, force } => cmd_delete(&store, &mut index, &filename, force)?,
        Commands::Reindex => cmd_reindex(&store)?,
        Commands::Stats => cmd_stats(&index)?,
        Commands::Export { format, output } => {
            cmd_export(&store, &index, &format, output.as_deref())?
        }
        Commands::Config { action } => cmd_config(&cfg, action, config_path.as_deref())?,
    }

    Ok(())
}

// ──────────────────────────────────────────────
//  命令实现
// ──────────────────────────────────────────────

/// `mdnote new <title> [--stdin]`
///
/// 创建一篇新笔记，内容来源为标准输入或系统编辑器。
fn cmd_new(
    store: &NoteStore,
    index: &mut InvertedIndex,
    cfg: &Config,
    title: &str,
    from_stdin: bool,
) -> Result<()> {
    let content = if from_stdin {
        eprintln!("请输入笔记内容（输入完成后按 Ctrl+D）：");
        let mut buf = String::new();
        use std::io::Read;
        std::io::stdin().read_to_string(&mut buf)?;
        buf
    } else {
        open_in_editor(title, &cfg.editor)?
    };

    let path = store.create_note(title, &content)?;
    let filename = path
        .file_name()
        .ok_or_else(|| NoteError::ParseError(format!("无法从路径获取文件名: {}", path.display())))?
        .to_string_lossy()
        .to_string();

    let saved_content = std::fs::read_to_string(&path)?;
    let created_at = NoteStore::get_created_at(&path)?;
    let stem = filename.trim_end_matches(".md");
    let metadata = parser::parse_metadata(&saved_content, stem, &created_at);

    index.add_note(&filename, &saved_content, metadata);
    index.save(&store.index_path)?;

    println!("✓ 笔记已创建: {}", filename);
    Ok(())
}

/// `mdnote view <filename>`
///
/// 打印笔记原始 Markdown 内容。
fn cmd_view(store: &NoteStore, filename: &str) -> Result<()> {
    let content = store.read_note(filename)?;
    println!("{}", content);
    Ok(())
}

/// `mdnote list [--tag <tag>]`
///
/// 以表格形式列出笔记，可按标签过滤。
fn cmd_list(index: &InvertedIndex, tag: Option<&str>) -> Result<()> {
    let mut notes: Vec<(&String, &parser::NoteMetadata)> = if let Some(t) = tag {
        let filtered = index.filter_by_tag(t);
        if filtered.is_empty() {
            println!("没有找到标签 #{} 的笔记。", t);
            return Ok(());
        }
        index
            .notes
            .iter()
            .filter(|(_, meta)| meta.tags.contains(&t.to_lowercase()))
            .collect()
    } else {
        index.notes.iter().collect()
    };

    if notes.is_empty() {
        println!("暂无笔记。使用 `mdnote new <标题>` 创建第一篇笔记。");
        return Ok(());
    }

    notes.sort_by(|a, b| a.0.cmp(b.0));

    println!(
        "{:<32} {:<25} {:<22} {:<6} 创建时间",
        "文件名", "标题", "标签", "词数"
    );
    println!("{}", "─".repeat(105));

    for (filename, meta) in &notes {
        let tags_str = if meta.tags.is_empty() {
            "—".to_string()
        } else {
            meta.tags
                .iter()
                .map(|t| format!("#{}", t))
                .collect::<Vec<_>>()
                .join(" ")
        };
        let time_display = meta.created_at.get(..10).unwrap_or(&meta.created_at);

        println!(
            "{:<32} {:<25} {:<22} {:<6} {}",
            truncate(filename, 30),
            truncate(&meta.title, 23),
            truncate(&tags_str, 20),
            meta.word_count,
            time_display
        );
    }
    println!("\n共 {} 篇笔记", notes.len());
    Ok(())
}

/// `mdnote search <keyword1> [keyword2 ...]`
///
/// 全文关键词搜索，AND 语义，按相关度排序，可选显示摘要。
fn cmd_search(
    store: &NoteStore,
    index: &InvertedIndex,
    cfg: &Config,
    keywords: &[String],
) -> Result<()> {
    let kw_refs: Vec<&str> = keywords.iter().map(|s| s.as_str()).collect();
    let results = index.search(&kw_refs);

    if results.is_empty() {
        println!("未找到包含 \"{}\" 的笔记。", keywords.join(" "));
        return Ok(());
    }

    let display_count = results.len().min(cfg.max_search_results);
    println!(
        "搜索 \"{}\" — 共 {} 条结果（显示前 {}）\n",
        keywords.join(" "),
        results.len(),
        display_count
    );

    for (i, result) in results.iter().take(display_count).enumerate() {
        let tags_str = if result.metadata.tags.is_empty() {
            "无标签".to_string()
        } else {
            result
                .metadata
                .tags
                .iter()
                .map(|t| format!("#{}", t))
                .collect::<Vec<_>>()
                .join(" ")
        };

        println!(
            "[#{rank}] {filename}  (相关度: {score})",
            rank = i + 1,
            filename = result.filename,
            score = result.score
        );
        println!("     标题: {}", result.metadata.title);
        println!(
            "     标签: {}  词数: {}",
            tags_str, result.metadata.word_count
        );

        // 显示摘要（若配置启用）
        if cfg.show_snippets {
            if let Ok(content) = store.read_note(&result.filename) {
                if let Some(snippet) =
                    highlight::extract_snippet(&content, &kw_refs, cfg.snippet_context_chars)
                {
                    let preview = if cfg.color_output {
                        snippet.render_highlighted()
                    } else {
                        snippet.plain().to_string()
                    };
                    println!("     摘要: {}", preview);
                }
            }
        }
        println!();
    }
    Ok(())
}

/// `mdnote delete <filename> [--force]`
///
/// 删除笔记并从索引中移除。
fn cmd_delete(
    store: &NoteStore,
    index: &mut InvertedIndex,
    filename: &str,
    force: bool,
) -> Result<()> {
    let canonical = if filename.ends_with(".md") {
        filename.to_string()
    } else {
        format!("{}.md", filename)
    };

    if !force {
        print!("确认删除 {}? [y/N] ", canonical);
        use std::io::Write;
        std::io::stdout().flush()?;
        let mut input = String::new();
        std::io::stdin().read_line(&mut input)?;
        if !input.trim().eq_ignore_ascii_case("y") {
            println!("已取消。");
            return Ok(());
        }
    }

    store.delete_note(&canonical)?;
    index.remove_note(&canonical);
    index.save(&store.index_path)?;

    println!("✓ 已删除: {}", canonical);
    Ok(())
}

/// `mdnote reindex`
///
/// 并行扫描全部 .md 文件重建倒排索引。
fn cmd_reindex(store: &NoteStore) -> Result<()> {
    println!("正在重建索引（并行模式）...");
    let index = InvertedIndex::rebuild(store)?;
    println!("✓ 索引重建完成，共索引 {} 篇笔记。", index.note_count());
    Ok(())
}

/// `mdnote stats`
///
/// 打印笔记库统计：总数、总词数、Top 5 标签。
fn cmd_stats(index: &InvertedIndex) -> Result<()> {
    let total_notes = index.notes.len();
    if total_notes == 0 {
        println!("暂无笔记。");
        return Ok(());
    }

    let total_words: usize = index.notes.values().map(|m| m.word_count).sum();

    let mut tag_freq: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for meta in index.notes.values() {
        for tag in &meta.tags {
            *tag_freq.entry(tag.clone()).or_insert(0) += 1;
        }
    }
    let mut tag_list: Vec<(String, usize)> = tag_freq.into_iter().collect();
    tag_list.sort_by_key(|b| std::cmp::Reverse(b.1));

    let indexed_words = index.entries.len();

    println!("──── 笔记统计 ────");
    println!("总笔记数:   {}", total_notes);
    println!("总词数:     {}", total_words);
    println!("平均词数:   {:.0}", total_words as f64 / total_notes as f64);
    println!("索引词条数: {}", indexed_words);

    if !tag_list.is_empty() {
        println!("\n最常用标签 Top {}:", tag_list.len().min(5));
        for (tag, count) in tag_list.iter().take(5) {
            println!("  #{:<20} {} 篇", tag, count);
        }
    } else {
        println!("\n尚未使用任何标签。");
    }

    // 列出词数最多的 Top 5 笔记
    let mut notes_by_words: Vec<(&String, &parser::NoteMetadata)> = index.notes.iter().collect();
    notes_by_words.sort_by_key(|b| std::cmp::Reverse(b.1.word_count));
    if !notes_by_words.is_empty() {
        println!("\n篇幅最长的笔记 Top {}:", notes_by_words.len().min(5));
        for (filename, meta) in notes_by_words.iter().take(5) {
            println!(
                "  {:<30} {} 词  — {}",
                filename, meta.word_count, meta.title
            );
        }
    }

    Ok(())
}

/// `mdnote export [--format json|csv|md] [--output <path>]`
///
/// 将笔记库导出为指定格式，输出到文件或 stdout。
fn cmd_export(
    store: &NoteStore,
    index: &InvertedIndex,
    format_str: &str,
    output: Option<&str>,
) -> Result<()> {
    let format = ExportFormat::from_str(format_str)?;
    let content = export::export_notes(store, index, &format)?;

    match output {
        Some(path) => {
            std::fs::write(path, &content)?;
            println!(
                "✓ 已导出 {} 格式到: {}",
                format.extension().to_uppercase(),
                path
            );
        }
        None => {
            print!("{}", content);
        }
    }
    Ok(())
}

/// `mdnote config show` / `mdnote config set <key> <value>`
///
/// 查看或修改用户配置。
fn cmd_config(
    cfg: &Config,
    action: ConfigAction,
    config_path: Option<&std::path::Path>,
) -> Result<()> {
    match action {
        ConfigAction::Show => {
            println!("{}", cfg.display());
            if let Some(path) = config_path {
                println!("\n配置文件: {}", path.display());
            }
        }
        ConfigAction::Set { key, value } => {
            let mut new_cfg = cfg.clone();
            new_cfg.set_field(&key, &value)?;

            let errors = new_cfg.validate();
            if !errors.is_empty() {
                for e in &errors {
                    eprintln!("配置校验失败: {}", e);
                }
                return Ok(());
            }

            if let Some(path) = config_path {
                new_cfg.save(path)?;
                println!("✓ 配置已更新: {} = {}", key, value);
            } else {
                eprintln!("警告: 无法确定配置文件路径，配置未保存。");
            }
        }
    }
    Ok(())
}

// ──────────────────────────────────────────────
//  辅助函数
// ──────────────────────────────────────────────

/// 打开指定编辑器让用户编辑新笔记，返回编辑后内容。
fn open_in_editor(title: &str, editor: &str) -> Result<String> {
    use error::NoteError;
    use std::process::Command;

    let tmp_file = std::env::temp_dir().join(format!("mdnote_{}.md", sanitize(title)));
    std::fs::write(&tmp_file, format!("# {}\n\n", title))?;

    let mut parts = editor.split_whitespace();
    let cmd_name = parts
        .next()
        .ok_or_else(|| NoteError::EditorError("编辑器配置不能为空".to_string()))?;

    let mut cmd = Command::new(cmd_name);
    for arg in parts {
        cmd.arg(arg);
    }
    let status = cmd
        .arg(&tmp_file)
        .status()
        .map_err(|e| NoteError::EditorError(format!("无法启动 `{}`: {}", cmd_name, e)))?;

    if !status.success() {
        return Err(NoteError::EditorError(format!(
            "编辑器 `{}` 异常退出",
            cmd_name
        )));
    }

    let content = std::fs::read_to_string(&tmp_file)?;
    let _ = std::fs::remove_file(&tmp_file);
    Ok(content)
}

/// 截断字符串到指定字符数（超出部分以 `…` 结尾）。
fn truncate(s: &str, max_chars: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max_chars {
        s.to_string()
    } else {
        format!(
            "{}…",
            chars[..max_chars.saturating_sub(1)]
                .iter()
                .collect::<String>()
        )
    }
}

/// 将字符串转换为只含 ASCII 字母数字的安全形式（用于临时文件名）。
fn sanitize(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .take(32)
        .collect()
}
