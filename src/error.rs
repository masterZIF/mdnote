/// 项目统一错误类型，覆盖所有可能发生的错误场景。
#[derive(Debug, thiserror::Error)]
pub enum NoteError {
    #[error("IO 错误: {0}")]
    Io(#[from] std::io::Error),

    #[error("笔记不存在: {0}")]
    NoteNotFound(String),

    #[error("索引损坏或不存在，请运行 `mdnote reindex` 重建索引")]
    IndexError,

    #[error("解析错误: {0}")]
    #[allow(dead_code)]
    ParseError(String),

    #[error("序列化错误: {0}")]
    SerdeError(#[from] serde_json::Error),

    #[error("无法获取用户主目录")]
    HomeDirNotFound,

    #[error("编辑器错误: {0}")]
    EditorError(String),
}

/// 项目统一 Result 类型别名。
pub type Result<T> = std::result::Result<T, NoteError>;
