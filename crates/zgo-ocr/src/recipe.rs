//! Non-destructive page editing recipes and layout modes for the scanner studio.

use serde::{Deserialize, Serialize};

use crate::ir::BBox;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScanFilter {
    Original,
    #[default]
    MagicColor,
    CleanDoc,
    AdaptiveBw,
    Grayscale,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OcrLayoutMode {
    #[default]
    Natural,
    SingleLine,
    Code,
    Table,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PageEditRecipe {
    pub rotation_deg: u16,
    /// Four corners in normalized `[0.0, 1.0]` coordinates: TL, TR, BR, BL.
    pub quad: Option<[[f32; 2]; 4]>,
    pub skew_deg: f32,
    /// When set (`0.25..=0.75`), splits a two-page book spread vertically.
    pub split_spread_x: Option<f32>,
    pub trim_dark_borders: bool,
    pub filter: ScanFilter,
    pub contrast: f32,
    pub brightness: f32,
    pub ignore_regions: Vec<BBox>,
    pub selected: bool,
}

impl Default for PageEditRecipe {
    fn default() -> Self {
        Self {
            rotation_deg: 0,
            quad: None,
            skew_deg: 0.0,
            split_spread_x: None,
            trim_dark_borders: false,
            filter: ScanFilter::Original,
            contrast: 1.0,
            brightness: 0.0,
            ignore_regions: Vec::new(),
            selected: true,
        }
    }
}

impl PageEditRecipe {
    pub fn sanitized(&self) -> Self {
        let rot = match self.rotation_deg % 360 {
            90 => 90,
            180 => 180,
            270 => 270,
            _ => 0,
        };
        let quad = self
            .quad
            .map(|pts| pts.map(|[x, y]| [x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)]));
        let split_spread_x = self.split_spread_x.map(|x| x.clamp(0.25, 0.75));
        Self {
            rotation_deg: rot,
            quad,
            skew_deg: self.skew_deg.clamp(-45.0, 45.0),
            split_spread_x,
            trim_dark_borders: self.trim_dark_borders,
            filter: self.filter,
            contrast: self.contrast.clamp(0.5, 2.0),
            brightness: self.brightness.clamp(-0.5, 0.5),
            ignore_regions: self
                .ignore_regions
                .iter()
                .map(|r| BBox::new(r.x, r.y, r.w, r.h))
                .filter(BBox::is_valid)
                .collect(),
            selected: self.selected,
        }
    }
}
