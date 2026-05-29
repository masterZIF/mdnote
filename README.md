# mdnote

本地 Markdown 笔记管理与全文搜索命令行工具，使用 Rust 编写。

## 功能特性

- **创建笔记**：打开 `$EDITOR` 编辑，或从标准输入读取内容
- **全文搜索**：基于自实现倒排索引，支持多关键词 AND 搜索与前缀匹配，搜索结果带关键词高亮摘要
- **标签系统**：自动从正文中提取 `#tag` 格式标签，支持按标签过滤
- **持久化索引**：索引以 JSON 格式存储于 `~/.mdnote/index.json`；缺失时提示重建，损坏时明确报错；支持 rayon 并行重建
- **笔记导出**：支持导出为 JSON / CSV / Markdown 索引三种格式
- **笔记统计**：总词数、标签 Top 5、篇幅最长笔记等统计信息
- **用户配置**：通过 `config set` 自定义编辑器、搜索结果数等偏好

## 安装

```bash
git clone <仓库地址>
cd mdnote
cargo install --path .
```

或直接运行开发版本：

```bash
cargo run -- <子命令>
```

## 用法

```
mdnote <子命令> [参数]
```

| 子命令 | 说明 |
|---|---|
| `new <标题> [--stdin]` | 创建新笔记（默认打开 `$EDITOR`） |
| `view <文件名>` | 查看笔记原始内容 |
| `list [--tag <标签>]` | 列出所有笔记，可按标签过滤 |
| `search <关键词...>` | 全文搜索（AND 语义，带摘要预览） |
| `delete <文件名> [--force]` | 删除笔记 |
| `reindex` | 重建全量索引（并行加速） |
| `stats` | 显示统计信息 |
| `export [--format json\|csv\|md] [--output <路径>]` | 导出笔记库 |
| `config show` | 查看当前配置 |
| `config set <键> <值>` | 修改配置项 |

### 示例

```bash
# 创建笔记（打开 vim）
mdnote new "Rust 所有权"

# 从标准输入创建
echo "# 快速笔记\n\n内容 #rust" | mdnote new "快速笔记" --stdin

# 列出所有笔记
mdnote list

# 按标签过滤
mdnote list --tag rust

# 多关键词搜索（结果带高亮摘要）
mdnote search ownership borrowing

# 查看笔记
mdnote view rust-所有权

# 删除（跳过确认）
mdnote delete rust-所有权 --force

# 重建索引
mdnote reindex

# 统计
mdnote stats

# 导出为 JSON
mdnote export --format json --output backup.json

# 导出为 CSV（输出到 stdout）
mdnote export --format csv

# 查看配置
mdnote config show

# 修改编辑器为 nano
mdnote config set editor nano
```

## 存储路径

| 路径 | 说明 |
|---|---|
| `~/.mdnote/notes/` | 笔记文件目录 |
| `~/.mdnote/index.json` | 倒排索引文件 |
| `~/.mdnote/config.json` | 用户配置文件 |

通过环境变量 `MDNOTE_DIR` 可自定义基础目录：

```bash
MDNOTE_DIR=/path/to/notes mdnote list
```

## 技术实现

- **倒排索引**：自实现 `HashMap<词, Vec<(文件名, 词频)>>` 结构，支持 AND 多词搜索与前缀匹配，按词频相关度排序
- **并行重建**：`reindex` 命令使用 `rayon` 采用高并发 Map-Reduce 架构分治构建且伴随单次分词优化
- **搜索摘要**：自实现关键词上下文提取与 ANSI 高亮，搜索时在终端展示匹配词周围的正文片段
- **Markdown 解析**：手动实现标题提取、标签逐字符扫描、文本分词（无第三方解析库）
- **序列化**：索引与配置均通过 `serde_json` 持久化到磁盘
- **错误处理**：全项目使用 `Result<T, NoteError>` + `?` 传播，生产路径避免裸 `unwrap()`

## 索引维护

`mdnote` 会在创建和删除笔记时自动更新索引。若索引文件不存在但本地已有笔记，程序会提示运行 `mdnote reindex`；若索引 JSON 损坏，程序会停止并要求先重建索引，避免静默返回空结果。

## 依赖

| Crate | 用途 |
|---|---|
| `serde` + `serde_json` | 索引与配置的 JSON 序列化/反序列化 |
| `thiserror` | 统一错误类型派生 |
| `home` | 跨平台获取用户主目录 |
| `chrono` | 文件时间格式化为 RFC3339 |
| `rayon` | 并行重建索引 |

## 编译与测试

```bash
# 编译
cargo build --release

# 运行全部测试（82 个单元测试）
cargo test

# 格式化
cargo fmt

# 静态检查
cargo clippy -- -D warnings
```
