use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Integer microsecond timestamp (`1_000_000 = 1s`). Eliminates cumulative floating-point drift.
pub type TimeUs = i64;
pub const US_PER_SEC: TimeUs = 1_000_000;
pub const MAX_HISTORY_ENTRIES: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RationalFps {
    pub num: u32,
    pub den: u32,
}

impl Default for RationalFps {
    fn default() -> Self {
        Self { num: 30, den: 1 }
    }
}

impl RationalFps {
    pub fn as_f64(self) -> f64 {
        if self.den == 0 {
            30.0
        } else {
            self.num as f64 / self.den as f64
        }
    }

    pub fn frame_duration_us(self) -> TimeUs {
        if self.num == 0 {
            return US_PER_SEC / 30;
        }
        ((US_PER_SEC as i128 * self.den as i128) / self.num as i128) as TimeUs
    }

    pub fn us_to_frame(self, time_us: TimeUs) -> i64 {
        if self.den == 0 || self.num == 0 {
            return 0;
        }
        ((time_us as i128 * self.num as i128) / (US_PER_SEC as i128 * self.den as i128)) as i64
    }

    pub fn frame_to_us(self, frame: i64) -> TimeUs {
        if self.num == 0 {
            return 0;
        }
        ((frame as i128 * US_PER_SEC as i128 * self.den as i128) / self.num as i128) as TimeUs
    }

    pub fn snap_us_to_frame(self, time_us: TimeUs) -> TimeUs {
        self.frame_to_us(self.us_to_frame(time_us))
    }

    pub fn format_timecode(self, time_us: TimeUs) -> String {
        let clamped = time_us.max(0);
        let total_secs = clamped / US_PER_SEC;
        let hours = total_secs / 3600;
        let mins = (total_secs % 3600) / 60;
        let secs = total_secs % 60;
        let fps_int = self.as_f64().round().max(1.0) as i64;
        let rem_us = clamped % US_PER_SEC;
        let frame = ((rem_us as i128 * self.num as i128) / (US_PER_SEC as i128 * self.den.max(1) as i128))
            as i64;
        format!("{hours:02}:{mins:02}:{secs:02}:{:02}", frame.clamp(0, fps_int - 1))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TrackKind {
    Video,
    Audio,
    Overlay,
    Text,
    Subtitle,
    Sticker,
    Adjustment,
    Effect,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ClipKind {
    Video,
    Audio,
    Image,
    Gif,
    Text,
    Subtitle,
    Sticker,
    Graphic,
    Adjustment,
    Effect,
    Compound,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BlendMode {
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    Add,
    SoftLight,
}

impl Default for BlendMode {
    fn default() -> Self {
        Self::Normal
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipTransform {
    pub x: f64,
    pub y: f64,
    pub scale_x: f64,
    pub scale_y: f64,
    pub rotation_deg: f64,
    pub anchor_x: f64,
    pub anchor_y: f64,
}

impl Default for ClipTransform {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
            rotation_deg: 0.0,
            anchor_x: 0.5,
            anchor_y: 0.5,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ClipCrop {
    pub top: f64,
    pub bottom: f64,
    pub left: f64,
    pub right: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColorWheel {
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub luma: f64,
}

impl Default for ColorWheel {
    fn default() -> Self {
        Self {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            luma: 0.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RgbCurves {
    pub master: Vec<(f64, f64)>,
    pub r: Vec<(f64, f64)>,
    pub g: Vec<(f64, f64)>,
    pub b: Vec<(f64, f64)>,
}

impl Default for RgbCurves {
    fn default() -> Self {
        let lin = vec![(0.0, 0.0), (1.0, 1.0)];
        Self {
            master: lin.clone(),
            r: lin.clone(),
            g: lin.clone(),
            b: lin,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipColorGrade {
    pub enabled: bool,
    pub exposure: f64,      // -2.0 .. 2.0
    pub brightness: f64,    // -1.0 .. 1.0
    pub contrast: f64,      // -1.0 .. 1.0
    pub saturation: f64,    // 0.0 .. 3.0 (1.0 neutral)
    pub temperature: f64,   // -1.0 .. 1.0
    pub tint: f64,          // -1.0 .. 1.0
    pub highlights: f64,    // -1.0 .. 1.0
    pub shadows: f64,       // -1.0 .. 1.0
    pub whites: f64,        // -1.0 .. 1.0
    pub blacks: f64,        // -1.0 .. 1.0
    pub sharpen: f64,       // 0.0 .. 2.0
    pub vignette: f64,      // 0.0 .. 1.0
    pub hue_shift_deg: f64, // -180 .. 180
    pub lift: ColorWheel,
    pub gamma: ColorWheel,
    pub gain: ColorWheel,
    pub curves: RgbCurves,
    pub lut_path: Option<String>,
    pub lut_intensity: f64, // 0.0 .. 1.0
}

impl Default for ClipColorGrade {
    fn default() -> Self {
        Self {
            enabled: true,
            exposure: 0.0,
            brightness: 0.0,
            contrast: 0.0,
            saturation: 1.0,
            temperature: 0.0,
            tint: 0.0,
            highlights: 0.0,
            shadows: 0.0,
            whites: 0.0,
            blacks: 0.0,
            sharpen: 0.0,
            vignette: 0.0,
            hue_shift_deg: 0.0,
            lift: ColorWheel::default(),
            gamma: ColorWheel::default(),
            gain: ColorWheel::default(),
            curves: RgbCurves::default(),
            lut_path: None,
            lut_intensity: 1.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MaskShape {
    Rectangle,
    Circle,
    Linear,
    Polygon,
    Bezier,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MaskPoint {
    pub x: f64,
    pub y: f64,
    pub cp1_x: Option<f64>,
    pub cp1_y: Option<f64>,
    pub cp2_x: Option<f64>,
    pub cp2_y: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipMask {
    pub id: String,
    pub shape: MaskShape,
    pub enabled: bool,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub rotation_deg: f64,
    pub feather: f64,
    pub expansion: f64,
    pub invert: bool,
    pub points: Vec<MaskPoint>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChromaKeySettings {
    pub enabled: bool,
    pub color_hex: String,
    pub tolerance: f64,
    pub softness: f64,
    pub spill_suppression: f64,
}

impl Default for ChromaKeySettings {
    fn default() -> Self {
        Self {
            enabled: false,
            color_hex: "#00FF00".into(),
            tolerance: 0.18,
            softness: 0.08,
            spill_suppression: 0.3,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LumaKeySettings {
    pub enabled: bool,
    pub threshold: f64,
    pub tolerance: f64,
    pub softness: f64,
    pub invert: bool,
}

impl Default for LumaKeySettings {
    fn default() -> Self {
        Self {
            enabled: false,
            threshold: 0.08,
            tolerance: 0.12,
            softness: 0.05,
            invert: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipEffect {
    pub id: String,
    pub effect_id: String,
    pub enabled: bool,
    pub intensity: f64,
    pub params: BTreeMap<String, f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipTransition {
    pub transition_id: String,
    pub duration_us: TimeUs,
    pub params: BTreeMap<String, f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EasingKind {
    Linear,
    Hold,
    EaseIn,
    EaseOut,
    EaseInOut,
    Bezier,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LoopMode {
    None,
    Loop,
    PingPong,
}

impl Default for LoopMode {
    fn default() -> Self {
        Self::None
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Keyframe {
    pub id: String,
    pub time_us: TimeUs, // relative to clip start
    pub value: f64,
    pub easing: EasingKind,
    pub bezier: Option<[f64; 4]>, // x1, y1, x2, y2
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyframeTrack {
    pub property: String,
    pub loop_mode: LoopMode,
    pub keyframes: Vec<Keyframe>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SpeedPoint {
    pub position: f64, // 0.0 .. 1.0 normalized timeline position
    pub speed: f64,    // 0.1 .. 10.0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioSettings {
    pub volume: f64, // 0.0 .. 4.0 (1.0 = 0dB)
    pub pan: f64,    // -1.0 .. 1.0
    pub muted: bool,
    pub fade_in_us: TimeUs,
    pub fade_out_us: TimeUs,
    pub eq_low_db: f64,
    pub eq_mid_db: f64,
    pub eq_high_db: f64,
    pub compressor_enabled: bool,
    pub noise_reduction: f64, // 0.0 .. 1.0
    pub voice_enhance: bool,
    pub normalize_lufs: Option<f64>, // e.g. -14.0
    pub pitch_semitones: f64,
    pub preserve_pitch: bool,
    pub ducking_enabled: bool,
    pub ducking_amount_db: f64,
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self {
            volume: 1.0,
            pan: 0.0,
            muted: false,
            fade_in_us: 0,
            fade_out_us: 0,
            eq_low_db: 0.0,
            eq_mid_db: 0.0,
            eq_high_db: 0.0,
            compressor_enabled: false,
            noise_reduction: 0.0,
            voice_enhance: false,
            normalize_lufs: None,
            pitch_semitones: 0.0,
            preserve_pitch: true,
            ducking_enabled: false,
            ducking_amount_db: -10.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextStyle {
    pub content: String,
    pub font_family: String,
    pub font_size: f64,
    pub font_weight: u16,
    pub color: String,
    pub gradient_end: Option<String>,
    pub align: String, // "left" | "center" | "right"
    pub letter_spacing: f64,
    pub line_height: f64,
    pub stroke_color: String,
    pub stroke_width: f64,
    pub shadow_color: String,
    pub shadow_blur: f64,
    pub shadow_offset_x: f64,
    pub shadow_offset_y: f64,
    pub background_color: Option<String>,
    pub background_opacity: f64,
    pub background_padding: f64,
    pub animation_preset: String, // "none"|"fade"|"typewriter"|"pop"|"bounce"|"slide"|"karaoke"|"wordByWord"
    pub curve_amount: f64,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            content: "Tiêu đề".into(),
            font_family: "Noto Sans".into(),
            font_size: 56.0,
            font_weight: 700,
            color: "#FFFFFF".into(),
            gradient_end: None,
            align: "center".into(),
            letter_spacing: 0.0,
            line_height: 1.25,
            stroke_color: "#171717".into(),
            stroke_width: 3.0,
            shadow_color: "#000000".into(),
            shadow_blur: 6.0,
            shadow_offset_x: 0.0,
            shadow_offset_y: 3.0,
            background_color: None,
            background_opacity: 0.72,
            background_padding: 12.0,
            animation_preset: "none".into(),
            curve_amount: 0.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubtitleWord {
    pub text: String,
    pub start_us: TimeUs,
    pub end_us: TimeUs,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct AssDocumentMeta {
    #[serde(default)]
    pub source_format: String, // "srt" | "vtt" | "ass" | "ssa"
    #[serde(default)]
    pub script_info_raw: String,
    #[serde(default)]
    pub play_res_x: Option<u32>,
    #[serde(default)]
    pub play_res_y: Option<u32>,
    #[serde(default)]
    pub styles_raw: String,
    #[serde(default)]
    pub style_names: Vec<String>,
    #[serde(default)]
    pub raw_ass_source: Option<String>,
    #[serde(default)]
    pub missing_fonts: Vec<String>,
    #[serde(default)]
    pub fallback_font: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubtitleCue {
    pub id: String,
    pub start_us: TimeUs,
    pub end_us: TimeUs,
    pub text: String,
    pub speaker: Option<String>,
    pub words: Vec<SubtitleWord>,
    #[serde(default)]
    pub layer: i32,
    #[serde(default)]
    pub style_name: Option<String>,
    #[serde(default)]
    pub raw_ass_text: Option<String>,
    #[serde(default)]
    pub ass_override_prefix: Option<String>,
    #[serde(default)]
    pub margin_l: i32,
    #[serde(default)]
    pub margin_r: i32,
    #[serde(default)]
    pub margin_v: i32,
    #[serde(default)]
    pub effect: Option<String>,
    #[serde(default)]
    pub is_drawing: bool,
    #[serde(default)]
    pub is_duplicate_layer: bool,
    #[serde(default)]
    pub spoken_text: Option<String>,
    #[serde(default)]
    pub timing_source: Option<String>,
    #[serde(default)]
    pub has_karaoke_tags: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphicElement {
    pub graphic_id: String,
    pub kind: String, // "sticker"|"shape"|"lowerThird"|"progressBar"|"countdown"|"logo"|"svg"
    pub label: String,
    pub color: String,
    pub secondary_color: Option<String>,
    pub svg_markup: Option<String>,
    pub animation: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NleClip {
    pub id: String,
    pub name: String,
    pub kind: ClipKind,
    pub asset_id: Option<String>,
    pub start_us: TimeUs,
    pub duration_us: TimeUs,
    pub source_in_us: TimeUs,
    pub source_out_us: TimeUs,
    pub speed: f64,
    pub speed_ramp: Vec<SpeedPoint>,
    pub reverse: bool,
    pub freeze_frame_us: Option<TimeUs>,
    pub transform: ClipTransform,
    pub crop: ClipCrop,
    pub flip_h: bool,
    pub flip_v: bool,
    pub opacity: f64,
    pub blend_mode: BlendMode,
    pub color: ClipColorGrade,
    pub masks: Vec<ClipMask>,
    pub chroma_key: ChromaKeySettings,
    pub luma_key: LumaKeySettings,
    pub track_matte_clip_id: Option<String>,
    pub effects: Vec<ClipEffect>,
    pub transition_in: Option<ClipTransition>,
    pub transition_out: Option<ClipTransition>,
    pub keyframes: Vec<KeyframeTrack>,
    pub audio: AudioSettings,
    pub text: Option<TextStyle>,
    pub subtitles: Vec<SubtitleCue>,
    #[serde(default)]
    pub ass_meta: Option<AssDocumentMeta>,
    pub graphic: Option<GraphicElement>,
    pub linked_clip_id: Option<String>,
    pub group_id: Option<String>,
    pub compound_id: Option<String>,
    pub color_tag: Option<String>,
    pub enabled: bool,
}

impl NleClip {
    pub fn end_us(&self) -> TimeUs {
        self.start_us.saturating_add(self.duration_us)
    }

    pub fn new_basic(
        id: String,
        name: String,
        kind: ClipKind,
        asset_id: Option<String>,
        start_us: TimeUs,
        duration_us: TimeUs,
    ) -> Self {
        Self {
            id,
            name,
            kind,
            asset_id,
            start_us,
            duration_us,
            source_in_us: 0,
            source_out_us: duration_us,
            speed: 1.0,
            speed_ramp: Vec::new(),
            reverse: false,
            freeze_frame_us: None,
            transform: ClipTransform::default(),
            crop: ClipCrop::default(),
            flip_h: false,
            flip_v: false,
            opacity: 1.0,
            blend_mode: BlendMode::Normal,
            color: ClipColorGrade::default(),
            masks: Vec::new(),
            chroma_key: ChromaKeySettings::default(),
            luma_key: LumaKeySettings::default(),
            track_matte_clip_id: None,
            effects: Vec::new(),
            transition_in: None,
            transition_out: None,
            keyframes: Vec::new(),
            audio: AudioSettings::default(),
            text: None,
            subtitles: Vec::new(),
            ass_meta: None,
            graphic: None,
            linked_clip_id: None,
            group_id: None,
            compound_id: None,
            color_tag: None,
            enabled: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NleTrack {
    pub id: String,
    pub name: String,
    pub kind: TrackKind,
    pub order: i32,
    pub locked: bool,
    pub visible: bool,
    pub muted: bool,
    pub solo: bool,
    pub volume: f64,
    pub pan: f64,
    pub clips: Vec<NleClip>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NleMarker {
    pub id: String,
    pub time_us: TimeUs,
    pub label: String,
    pub color: String,
    pub marker_type: String, // "chapter" | "beat" | "note" | "todo"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompoundSequence {
    pub id: String,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub fps: RationalFps,
    pub tracks: Vec<NleTrack>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NleTimeline {
    pub schema_version: u32,
    pub width: u32,
    pub height: u32,
    pub fps: RationalFps,
    pub aspect_preset: String,
    pub background_color: String,
    pub duration_us: TimeUs,
    #[serde(default)]
    pub in_point_us: Option<TimeUs>,
    #[serde(default)]
    pub out_point_us: Option<TimeUs>,
    pub tracks: Vec<NleTrack>,
    pub markers: Vec<NleMarker>,
    pub groups: Vec<Vec<String>>,
    pub compound_sequences: Vec<CompoundSequence>,
}

impl NleTimeline {
    pub fn recompute_duration(&mut self) {
        let max_end = self
            .tracks
            .iter()
            .flat_map(|t| t.clips.iter())
            .map(NleClip::end_us)
            .max()
            .unwrap_or(0);
        self.duration_us = max_end;
    }

    pub fn default_for_resolution(width: u32, height: u32, fps: RationalFps, aspect_preset: &str) -> Self {
        Self {
            schema_version: 1,
            width,
            height,
            fps,
            aspect_preset: aspect_preset.to_string(),
            background_color: "#111111".into(),
            duration_us: 0,
            in_point_us: None,
            out_point_us: None,
            tracks: vec![
                NleTrack {
                    id: uuid::Uuid::new_v4().to_string(),
                    name: "Text".into(),
                    kind: TrackKind::Text,
                    order: 0,
                    locked: false,
                    visible: true,
                    muted: false,
                    solo: false,
                    volume: 1.0,
                    pan: 0.0,
                    clips: Vec::new(),
                },
                NleTrack {
                    id: uuid::Uuid::new_v4().to_string(),
                    name: "Video 2".into(),
                    kind: TrackKind::Overlay,
                    order: 1,
                    locked: false,
                    visible: true,
                    muted: false,
                    solo: false,
                    volume: 1.0,
                    pan: 0.0,
                    clips: Vec::new(),
                },
                NleTrack {
                    id: uuid::Uuid::new_v4().to_string(),
                    name: "Video 1".into(),
                    kind: TrackKind::Video,
                    order: 2,
                    locked: false,
                    visible: true,
                    muted: false,
                    solo: false,
                    volume: 1.0,
                    pan: 0.0,
                    clips: Vec::new(),
                },
                NleTrack {
                    id: uuid::Uuid::new_v4().to_string(),
                    name: "Audio".into(),
                    kind: TrackKind::Audio,
                    order: 3,
                    locked: false,
                    visible: true,
                    muted: false,
                    solo: false,
                    volume: 1.0,
                    pan: 0.0,
                    clips: Vec::new(),
                },
            ],
            markers: Vec::new(),
            groups: Vec::new(),
            compound_sequences: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NleProject {
    pub id: String,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub fps: RationalFps,
    pub duration_us: TimeUs,
    pub archived: bool,
    #[serde(default = "default_revision")]
    pub revision: i64,
    pub timeline: NleTimeline,
    pub has_recovery: bool,
    pub created_at: String,
    pub updated_at: String,
    pub last_opened_at: String,
}

fn default_revision() -> i64 {
    1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NleProjectSummary {
    pub id: String,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub fps: RationalFps,
    pub duration_us: TimeUs,
    pub archived: bool,
    #[serde(default = "default_revision")]
    pub revision: i64,
    pub updated_at: String,
    pub last_opened_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NleMediaAsset {
    pub id: String,
    pub project_id: String,
    pub name: String,
    pub source_path: String,
    pub managed_copy: bool,
    pub kind: String, // "video"|"audio"|"image"|"gif"|"subtitle"
    pub duration_us: TimeUs,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub fps_num: Option<u32>,
    pub fps_den: Option<u32>,
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
    pub sample_rate: Option<u32>,
    pub channels: Option<u32>,
    pub file_size: u64,
    pub proxy_path: Option<String>,
    pub thumbnail_path: Option<String>,
    pub waveform_path: Option<String>,
    pub folder: String,
    pub tags: Vec<String>,
    pub missing: bool,
    pub created_at: String,
}

impl NleMediaAsset {
    pub fn has_audio_stream(&self) -> bool {
        self.audio_codec.is_some() || self.kind == "audio"
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NleTemplate {
    pub id: String,
    pub name: String,
    pub category: String,
    pub description: String,
    pub aspect: String,
    pub built_in: bool,
    pub timeline: NleTimeline,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NlePerformanceSettings {
    pub mode: String, // "auto" | "low_ram" | "balanced" | "high_quality"
    pub preview_quality: String, // "full" | "half" | "quarter"
    pub frame_cache_mb: u32,
    pub auto_proxy_4k: bool,
    pub proxy_height: u32,
    pub max_workers: u32,
    pub hardware_accel: bool,
    pub disk_cache_quota_mb: u32,
}

impl Default for NlePerformanceSettings {
    fn default() -> Self {
        Self {
            mode: "auto".into(),
            preview_quality: "half".into(),
            frame_cache_mb: 128,
            auto_proxy_4k: true,
            proxy_height: 540,
            max_workers: 2,
            hardware_accel: true,
            disk_cache_quota_mb: 2048,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NleCacheUsage {
    pub thumbnails_bytes: u64,
    pub waveforms_bytes: u64,
    pub previews_bytes: u64,
    pub proxies_bytes: u64,
    pub ai_models_bytes: u64,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NleEncoderCapability {
    pub codec: String,
    pub encoder: String,
    pub hardware: bool,
    pub verified: bool,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NleCapabilities {
    pub ffmpeg_version: Option<String>,
    pub ffprobe_available: bool,
    pub libass_available: bool,
    pub rubberband_available: bool,
    pub gstreamer_available: bool,
    pub video_encoders: Vec<NleEncoderCapability>,
    pub audio_encoders: Vec<String>,
    pub supported_containers: Vec<String>,
    pub hardware_accels: Vec<String>,
    pub audio_input_devices: Vec<String>,
    pub video_capture_devices: Vec<String>,
    pub screen_capture_available: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NleRenderRequest {
    pub project_id: String,
    pub output_path: String,
    pub format: String, // "mp4"|"mov"|"webm"|"mkv"|"gif"|"mp3"|"wav"|"aac"|"opus"|"flac"|"png_seq"|"jpg_seq"
    pub width: u32,
    pub height: u32,
    pub fps: RationalFps,
    pub video_codec: String, // "h264"|"h265"|"vp9"|"av1"|"prores"|"none"
    pub audio_codec: Option<String>, // "aac"|"mp3"|"opus"|"flac"|"pcm"|"none"
    pub preset: String, // "fast"|"balanced"|"high"|"lossless"
    pub video_bitrate_kbps: Option<u32>,
    pub audio_bitrate_kbps: Option<u32>,
    pub crf: Option<u32>,
    pub use_hardware: bool,
    pub burn_subtitles: bool,
    pub transparent_alpha: bool,
    pub range_start_us: Option<TimeUs>,
    pub range_end_us: Option<TimeUs>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NleRenderJob {
    pub id: String,
    pub project_id: String,
    pub output_path: String,
    pub format: String,
    pub video_codec: String,
    pub audio_codec: Option<String>,
    pub width: u32,
    pub height: u32,
    pub fps: RationalFps,
    pub status: String, // "queued"|"running"|"completed"|"failed"|"cancelled"|"interrupted"
    pub progress: f64,
    pub eta_secs: Option<u64>,
    pub error: Option<String>,
    pub hardware_encoder: bool,
    pub encoder_used: Option<String>,
    pub file_size_bytes: Option<u64>,
    pub started_at: String,
    pub finished_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NleRenderProgressEvent {
    pub job_id: String,
    pub project_id: String,
    pub status: String,
    pub progress: f64,
    pub speed_x: Option<f64>,
    pub eta_secs: Option<u64>,
    pub output_path: Option<String>,
    pub error: Option<String>,
    pub file_size_bytes: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NlePluginManifest {
    pub schema_version: u32,
    pub id: String,
    pub name: String,
    pub version: String,
    pub kind: String, // "effect"|"transition"|"export_preset"|"ai_provider"|"template"|"edit_operation"
    pub min_editor_version: String,
    pub permissions: Vec<String>,
    pub entry: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NlePluginRecord {
    pub id: String,
    pub name: String,
    pub version: String,
    pub kind: String,
    pub enabled: bool,
    pub manifest: NlePluginManifest,
    pub install_dir: String,
    pub installed_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NleAiModelStatus {
    pub id: String,
    pub name: String,
    pub category: String,
    pub description: String,
    pub license: String,
    pub disk_size_mb: u64,
    pub hardware_req: String,
    pub status: String, // "available"|"not_installed"|"unavailable"
    pub local_path: Option<String>,
    pub executable: Option<String>,
    pub requires_cloud_consent: bool,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NleEditOperation {
    pub op: String,
    pub track_id: Option<String>,
    pub clip_id: Option<String>,
    pub time_us: Option<TimeUs>,
    pub duration_us: Option<TimeUs>,
    pub text: Option<String>,
    pub transition_id: Option<String>,
    pub effect_id: Option<String>,
    pub volume: Option<f64>,
    pub aspect: Option<String>,
    pub destructive: bool,
    pub params: BTreeMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NleAgentEditPlan {
    pub plan_id: String,
    pub schema_version: u32,
    pub project_id: String,
    pub summary: String,
    pub requires_confirmation: bool,
    pub operations: Vec<NleEditOperation>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NleCheckpoint {
    pub id: String,
    pub project_id: String,
    pub revision: i64,
    pub label: String,
    pub source: String, // "manual" | "ai_pre_edit" | "autosave"
    pub created_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NleAgentMode {
    Chat,
    Analyze,
    Plan,
    Edit,
    AutoEdit,
    Review,
    Export,
}

impl Default for NleAgentMode {
    fn default() -> Self {
        Self::Plan
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NlePermissionPolicy {
    ReadOnly,
    ConfirmBeforeApply,
    AllowRoutine,
    SessionAuto,
}

impl Default for NlePermissionPolicy {
    fn default() -> Self {
        Self::ConfirmBeforeApply
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NleAgentSession {
    pub id: String,
    pub project_id: String,
    pub agent_profile_id: Option<String>,
    pub title: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NleAgentMessage {
    pub id: String,
    pub session_id: String,
    pub role: String, // "user" | "assistant" | "system"
    pub mode: String,
    pub content: String,
    #[serde(default)]
    pub attachments: Vec<String>,
    pub transaction_json: Option<String>,
    pub status: String, // "running" | "completed" | "failed" | "cancelled"
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NleAgentStreamEvent {
    pub run_id: String,
    pub project_id: String,
    pub session_id: String,
    pub message_id: String,
    pub status: String, // "running" | "completed" | "failed" | "cancelled"
    pub text_delta: Option<String>,
    pub log_line: Option<String>,
    pub transaction_json: Option<String>,
    pub applied_revision: Option<i64>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MotionTrackPoint {
    pub time_us: TimeUs,
    pub x: f64,
    pub y: f64,
    pub confidence: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MotionTrackPath {
    pub id: String,
    pub label: String,
    pub provider: String,
    pub points: Vec<MotionTrackPoint>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CollaborationConfig {
    pub enabled: bool,
    pub endpoint_url: Option<String>,
    pub workspace_id: Option<String>,
    pub status: String,
    pub note: String,
}

impl Default for CollaborationConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            endpoint_url: None,
            workspace_id: None,
            status: "disabled".into(),
            note: "Local-first editing active. Cloud collaboration is optional and never required.".into(),
        }
    }
}
