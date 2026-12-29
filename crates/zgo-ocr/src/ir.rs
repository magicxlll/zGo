//! Intermediate document representation (`DocumentIr`, Middle JSON) shared across OS OCR,
//! digital PDF extraction, CamScanner preprocessing, and multi-format exporters.

use serde::{Deserialize, Serialize};

/// Normalized bounding box in `[0.0, 1.0]` with top-left origin.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct BBox {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl BBox {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self {
            x: x.clamp(0.0, 1.0),
            y: y.clamp(0.0, 1.0),
            w: w.clamp(0.0, 1.0),
            h: h.clamp(0.0, 1.0),
        }
    }

    pub fn from_pixels(x: f32, y: f32, w: f32, h: f32, img_w: f32, img_h: f32) -> Self {
        if img_w <= 0.0 || img_h <= 0.0 {
            return Self::default();
        }
        Self::new(x / img_w, y / img_h, w / img_w, h / img_h)
    }

    /// Converts a normalized bottom-left origin bbox (e.g., Apple Vision) to top-left origin.
    pub fn from_bottom_left(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self::new(x, 1.0 - y - h, w, h)
    }

    pub fn center(&self) -> (f32, f32) {
        (self.x + self.w * 0.5, self.y + self.h * 0.5)
    }

    pub fn contains_point(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }

    pub fn union(&self, other: &Self) -> Self {
        let x0 = self.x.min(other.x);
        let y0 = self.y.min(other.y);
        let x1 = (self.x + self.w).max(other.x + other.w);
        let y1 = (self.y + self.h).max(other.y + other.h);
        Self::new(x0, y0, (x1 - x0).max(0.0), (y1 - y0).max(0.0))
    }

    pub fn is_valid(&self) -> bool {
        self.w > 0.0 && self.h > 0.0
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    DigitalPdf,
    ScannedPdf,
    MixedPdf,
    #[default]
    Image,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DocumentIr {
    pub doc_id: String,
    pub source_path: String,
    pub source_sha256: String,
    pub source_kind: SourceKind,
    pub has_digital_signature: bool,
    pub pages: Vec<PageIr>,
}

impl DocumentIr {
    pub fn plain_text(&self) -> String {
        let mut out = String::new();
        for (idx, page) in self.pages.iter().enumerate() {
            if idx > 0 {
                out.push_str("\n\n");
            }
            out.push_str(&page.plain_text());
        }
        out
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PageIr {
    pub page_index: u32,
    pub width_px: u32,
    pub height_px: u32,
    pub rotation_deg: u16,
    pub engine_used: String,
    pub confidence: f32,
    #[serde(default)]
    pub warnings: Vec<String>,
    pub blocks: Vec<BlockIr>,
}

impl PageIr {
    pub fn plain_text(&self) -> String {
        let mut parts = Vec::new();
        for block in &self.blocks {
            let t = block.plain_text();
            if !t.trim().is_empty() {
                parts.push(t);
            }
        }
        parts.join("\n\n")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BlockIr {
    Heading {
        level: u8,
        reading_order: u32,
        bbox: BBox,
        lines: Vec<LineIr>,
    },
    Paragraph {
        reading_order: u32,
        bbox: BBox,
        lines: Vec<LineIr>,
    },
    List {
        ordered: bool,
        reading_order: u32,
        bbox: BBox,
        items: Vec<Vec<LineIr>>,
    },
    Table {
        reading_order: u32,
        bbox: BBox,
        rows: u32,
        cols: u32,
        cells: Vec<TableCell>,
    },
    Figure {
        reading_order: u32,
        bbox: BBox,
        caption: Option<String>,
        crop_asset_id: Option<String>,
        /// Optional embedded PNG bytes (base64) for direct DOCX/MD export.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        png_base64: Option<String>,
    },
    Header {
        bbox: BBox,
        text: String,
    },
    Footer {
        bbox: BBox,
        text: String,
    },
}

impl BlockIr {
    pub fn reading_order(&self) -> u32 {
        match self {
            Self::Heading { reading_order, .. }
            | Self::Paragraph { reading_order, .. }
            | Self::List { reading_order, .. }
            | Self::Table { reading_order, .. }
            | Self::Figure { reading_order, .. } => *reading_order,
            Self::Header { .. } => 0,
            Self::Footer { .. } => u32::MAX,
        }
    }

    pub fn plain_text(&self) -> String {
        match self {
            Self::Heading { lines, .. } | Self::Paragraph { lines, .. } => lines
                .iter()
                .map(|l| l.text.as_str())
                .collect::<Vec<_>>()
                .join("\n"),
            Self::List { items, ordered, .. } => items
                .iter()
                .enumerate()
                .map(|(i, lines)| {
                    let body = lines
                        .iter()
                        .map(|l| l.text.as_str())
                        .collect::<Vec<_>>()
                        .join(" ");
                    if *ordered {
                        format!("{}. {body}", i + 1)
                    } else {
                        format!("- {body}")
                    }
                })
                .collect::<Vec<_>>()
                .join("\n"),
            Self::Table {
                rows, cols, cells, ..
            } => {
                let mut grid = vec![vec![String::new(); *cols as usize]; *rows as usize];
                for c in cells {
                    if (c.row as usize) < grid.len() && (c.col as usize) < grid[0].len() {
                        grid[c.row as usize][c.col as usize] = c.text.clone();
                    }
                }
                grid.into_iter()
                    .map(|r| r.join("\t"))
                    .collect::<Vec<_>>()
                    .join("\n")
            }
            Self::Figure { caption, .. } => caption.clone().unwrap_or_default(),
            Self::Header { text, .. } | Self::Footer { text, .. } => text.clone(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LineIr {
    pub bbox: BBox,
    pub text: String,
    #[serde(default)]
    pub words: Vec<WordIr>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WordIr {
    pub bbox: BBox,
    pub text: String,
    #[serde(default)]
    pub confidence: Option<f32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TableCell {
    pub row: u32,
    pub col: u32,
    #[serde(default = "default_span")]
    pub rowspan: u32,
    #[serde(default = "default_span")]
    pub colspan: u32,
    pub text: String,
    #[serde(default)]
    pub bbox: Option<BBox>,
    #[serde(default)]
    pub confidence: Option<f32>,
}

fn default_span() -> u32 {
    1
}

/// Raw OCR/PDF page input handed from native hosts (Vision, WinRT) or `pdf_oxide` into Rust IR builder.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OcrPageRaw {
    pub page_index: u32,
    pub width_px: u32,
    pub height_px: u32,
    #[serde(default)]
    pub rotation_deg: u16,
    #[serde(default)]
    pub engine_used: String,
    #[serde(default)]
    pub angle_deg: f32,
    #[serde(default)]
    pub warnings: Vec<String>,
    #[serde(default)]
    pub lines: Vec<LineIr>,
    /// Optional structured tables detected natively (e.g., macOS 26+ document request or future pack).
    #[serde(default)]
    pub native_tables: Vec<BlockIr>,
}

/// Probe result for a single PDF document.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PdfProbeResult {
    pub path: String,
    pub page_count: u32,
    pub has_digital_signature: bool,
    pub is_encrypted: bool,
    pub source_kind: SourceKind,
    pub digital_pages: Vec<u32>,
    pub scan_pages: Vec<u32>,
    pub file_size_bytes: u64,
    pub sha256: String,
}
