//! CLI 参数解析模块（纯标准库实现，不依赖第三方 crate）。
//!
//! 支持的子命令：
//! - `new <title> [--stdin]`
//! - `view <filename>`
//! - `list [--tag <tag>]`
//! - `search <kw1> [kw2 ...]`
//! - `delete <filename> [--force]`
//! - `reindex`
//! - `stats`
//! - `export [--format json|csv|md] [--output <path>]`
//! - `config show`
//! - `config set <key> <value>`

/// 解析后的子命令枚举。
#[derive(Debug)]
pub enum Commands {
    /// 创建新笔记
    New { title: String, stdin: bool },
    /// 查看笔记内容
    View { filename: String },
    /// 列出笔记（可按标签过滤）
    List { tag: Option<String> },
    /// 全文搜索
    Search { keywords: Vec<String> },
    /// 删除笔记
    Delete { filename: String, force: bool },
    /// 重建索引
    Reindex,
    /// 统计信息
    Stats,
    /// 导出笔记库
    Export {
        /// 导出格式：json / csv / md
        format: String,
        /// 输出文件路径（None 表示输出到 stdout）
        output: Option<String>,
    },
    /// 配置管理
    Config { action: ConfigAction },
}

/// 配置管理的子操作。
#[derive(Debug)]
pub enum ConfigAction {
    /// 显示当前配置
    Show,
    /// 设置配置项
    Set { key: String, value: String },
}

/// 解析命令行参数，返回子命令或错误字符串。
pub fn parse_args(args: &[String]) -> Result<Commands, String> {
    let sub = args.get(1).map(|s| s.as_str()).unwrap_or("help");

    match sub {
        "new" => {
            let title = args
                .get(2)
                .ok_or_else(|| "用法: mdnote new <标题> [--stdin]".to_string())?
                .clone();
            let stdin = args.iter().any(|a| a == "--stdin" || a == "-s");
            Ok(Commands::New { title, stdin })
        }
        "view" => {
            let filename = args
                .get(2)
                .ok_or_else(|| "用法: mdnote view <文件名>".to_string())?
                .clone();
            Ok(Commands::View { filename })
        }
        "list" => {
            let tag = find_flag_value(args, &["--tag", "-t"]);
            Ok(Commands::List { tag })
        }
        "search" => {
            let keywords: Vec<String> = args.iter().skip(2).cloned().collect();
            if keywords.is_empty() {
                return Err("用法: mdnote search <关键词1> [关键词2 ...]".to_string());
            }
            Ok(Commands::Search { keywords })
        }
        "delete" => {
            let filename = args
                .get(2)
                .ok_or_else(|| "用法: mdnote delete <文件名> [--force]".to_string())?
                .clone();
            let force = args.iter().any(|a| a == "--force" || a == "-f");
            Ok(Commands::Delete { filename, force })
        }
        "reindex" => Ok(Commands::Reindex),
        "stats" => Ok(Commands::Stats),
        "export" => {
            let format = find_flag_value(args, &["--format", "-f"])
                .unwrap_or_else(|| "json".to_string());
            let output = find_flag_value(args, &["--output", "-o"]);
            Ok(Commands::Export { format, output })
        }
        "config" => {
            let action_str = args.get(2).map(|s| s.as_str()).unwrap_or("show");
            let action = match action_str {
                "show" => ConfigAction::Show,
                "set" => {
                    let key = args
                        .get(3)
                        .ok_or_else(|| "用法: mdnote config set <键> <值>".to_string())?
                        .clone();
                    let value = args
                        .get(4)
                        .ok_or_else(|| "用法: mdnote config set <键> <值>".to_string())?
                        .clone();
                    ConfigAction::Set { key, value }
                }
                other => {
                    return Err(format!(
                        "未知的 config 子命令: `{}`，可选: show / set",
                        other
                    ))
                }
            };
            Ok(Commands::Config { action })
        }
        "help" | "--help" | "-h" => Err(help_text()),
        "--version" | "-V" => Err("mdnote 0.1.0".to_string()),
        other => Err(format!("未知子命令: `{}`\n\n{}", other, help_text())),
    }
}

/// 在 args 列表中查找 `--flag <value>` 形式的值。
fn find_flag_value(args: &[String], flags: &[&str]) -> Option<String> {
    args.windows(2).find_map(|w| {
        if flags.contains(&w[0].as_str()) {
            Some(w[1].clone())
        } else {
            None
        }
    })
}

/// 返回完整帮助文本。
pub fn help_text() -> String {
    r#"mdnote 0.1.0 — 本地 Markdown 笔记管理与全文搜索工具

用法:
    mdnote <子命令> [参数]

子命令:
    new <标题> [--stdin]            创建新笔记（默认打开 $EDITOR）
    view <文件名>                    查看笔记内容
    list [--tag <标签>]             列出所有笔记（可按标签过滤）
    search <关键词...>               全文搜索（AND 语义，支持前缀匹配）
    delete <文件名> [--force]        删除笔记
    reindex                         重建全量索引（并行加速）
    stats                           显示统计信息
    export [--format json|csv|md]   导出笔记库
           [--output <文件路径>]
    config show                     查看当前配置
    config set <键> <值>             修改配置项
    help                            显示此帮助

配置项 (config set):
    editor                编辑器命令（默认: vim）
    max_search_results    搜索最大结果数（默认: 20）
    snippet_context_chars 摘要上下文字符数（默认: 80）
    show_snippets         是否显示摘要（true/false）
    color_output          是否彩色输出（true/false）

示例:
    mdnote new "Rust 所有权"
    mdnote list --tag rust
    mdnote search ownership borrowing
    mdnote export --format json --output notes.json
    mdnote config set editor nano
    mdnote config set max_search_results 10
"#
    .to_string()
}
