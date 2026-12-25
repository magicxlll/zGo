//! File category and content extraction classification.

use serde::{Deserialize, Serialize};

/// How text content is extracted from a file.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContentKind {
    Text,
    Html,
    Pdf,
    Docx,
    Xlsx,
    Pptx,
    Odf,
    Epub,
    Rtf,
}

/// Broad file category for UI chips and `type:` filters.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FileCategory {
    #[default]
    Other,
    Folder,
    Document,
    Pdf,
    Spreadsheet,
    Presentation,
    Text,
    Code,
    Image,
    Audio,
    Video,
    Archive,
    Executable,
    Ebook,
}

impl FileCategory {
    /// Parses user-supplied `type:` filter aliases or UI chip ids.
    pub fn from_slug(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "folder" | "dir" | "directory" => Some(Self::Folder),
            "doc" | "document" | "documents" | "word" => Some(Self::Document),
            "pdf" => Some(Self::Pdf),
            "sheet" | "spreadsheet" | "excel" | "xls" | "xlsx" => Some(Self::Spreadsheet),
            "slide" | "presentation" | "ppt" | "pptx" => Some(Self::Presentation),
            "text" | "txt" | "md" | "notes" => Some(Self::Text),
            "code" | "src" | "source" => Some(Self::Code),
            "image" | "img" | "photo" | "pic" | "picture" => Some(Self::Image),
            "audio" | "music" | "sound" => Some(Self::Audio),
            "video" | "movie" | "film" => Some(Self::Video),
            "archive" | "zip" => Some(Self::Archive),
            "exe" | "exec" | "executable" | "app" => Some(Self::Executable),
            "ebook" | "book" | "epub" => Some(Self::Ebook),
            "other" => Some(Self::Other),
            _ => None,
        }
    }

    /// Stable lowercase slug returned to UI.
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Other => "other",
            Self::Folder => "folder",
            Self::Document => "document",
            Self::Pdf => "pdf",
            Self::Spreadsheet => "spreadsheet",
            Self::Presentation => "presentation",
            Self::Text => "text",
            Self::Code => "code",
            Self::Image => "image",
            Self::Audio => "audio",
            Self::Video => "video",
            Self::Archive => "archive",
            Self::Executable => "executable",
            Self::Ebook => "ebook",
        }
    }

    /// Vietnamese user-facing label.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Other => "Tệp khác",
            Self::Folder => "Thư mục",
            Self::Document => "Tài liệu",
            Self::Pdf => "PDF",
            Self::Spreadsheet => "Bảng tính",
            Self::Presentation => "Trình chiếu",
            Self::Text => "Văn bản",
            Self::Code => "Mã nguồn",
            Self::Image => "Hình ảnh",
            Self::Audio => "Âm thanh",
            Self::Video => "Video",
            Self::Archive => "Tệp nén",
            Self::Executable => "Ứng dụng",
            Self::Ebook => "Sách điện tử",
        }
    }
}

/// Extracts lowercase extension without leading dot.
pub fn extension_of(name: &str) -> &str {
    match name.rfind('.') {
        Some(idx) if idx > 0 && idx + 1 < name.len() => &name[idx + 1..],
        _ => "",
    }
}

/// Classifies a lowercase extension into `(FileCategory, Option<ContentKind>)`.
pub fn classify_extension(ext_lower: &str) -> (FileCategory, Option<ContentKind>) {
    match ext_lower {
        // PDF
        "pdf" => (FileCategory::Pdf, Some(ContentKind::Pdf)),
        // Word / Document
        "docx" | "docm" | "dotx" | "dotm" => (FileCategory::Document, Some(ContentKind::Docx)),
        "odt" | "fodt" => (FileCategory::Document, Some(ContentKind::Odf)),
        "rtf" => (FileCategory::Document, Some(ContentKind::Rtf)),
        "doc" => (FileCategory::Document, None),
        // Spreadsheets
        "xlsx" | "xlsm" | "xltx" | "xltm" => (FileCategory::Spreadsheet, Some(ContentKind::Xlsx)),
        "ods" | "fods" => (FileCategory::Spreadsheet, Some(ContentKind::Odf)),
        "csv" | "tsv" => (FileCategory::Spreadsheet, Some(ContentKind::Text)),
        "xls" | "xlsb" => (FileCategory::Spreadsheet, None),
        // Presentations
        "pptx" | "pptm" | "ppsx" | "potx" => (FileCategory::Presentation, Some(ContentKind::Pptx)),
        "odp" | "fodp" => (FileCategory::Presentation, Some(ContentKind::Odf)),
        "ppt" => (FileCategory::Presentation, None),
        // Ebooks
        "epub" => (FileCategory::Ebook, Some(ContentKind::Epub)),
        "mobi" | "azw3" | "fb2" => (FileCategory::Ebook, None),
        // HTML / Markup
        "html" | "htm" | "xhtml" | "xml" | "svg" => (FileCategory::Code, Some(ContentKind::Html)),
        // Text & Notes
        "txt" | "md" | "markdown" | "rst" | "log" | "tex" | "org" | "adoc" | "ini" | "cfg"
        | "conf" | "env" => (FileCategory::Text, Some(ContentKind::Text)),
        // Source Code & Data
        "rs" | "js" | "mjs" | "cjs" | "ts" | "tsx" | "jsx" | "py" | "go" | "c" | "h" | "cpp"
        | "hpp" | "cc" | "cs" | "java" | "kt" | "swift" | "rb" | "php" | "sh" | "bash" | "zsh"
        | "ps1" | "bat" | "cmd" | "lsp" | "lua" | "sql" | "json" | "jsonc" | "yaml" | "yml"
        | "toml" | "css" | "scss" | "sass" | "less" | "vue" | "svelte" | "gradle" | "proto"
        | "graphql" | "dockerfile" | "makefile" => (FileCategory::Code, Some(ContentKind::Text)),
        // Images
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "ico" | "tif" | "tiff" | "heic"
        | "avif" | "psd" | "ai" | "dwg" | "dxf" => (FileCategory::Image, None),
        // Audio
        "mp3" | "wav" | "flac" | "m4a" | "aac" | "ogg" | "opus" | "wma" => {
            (FileCategory::Audio, None)
        }
        // Video
        "mp4" | "mkv" | "mov" | "avi" | "webm" | "wmv" | "flv" | "m4v" => {
            (FileCategory::Video, None)
        }
        // Archives
        "zip" | "7z" | "rar" | "tar" | "gz" | "xz" | "bz2" | "zst" => (FileCategory::Archive, None),
        // Executables
        "exe" | "msi" | "app" | "dmg" | "pkg" | "dll" | "so" | "dylib" | "apk" => {
            (FileCategory::Executable, None)
        }
        _ => (FileCategory::Other, None),
    }
}
