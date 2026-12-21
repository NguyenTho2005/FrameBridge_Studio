export interface EffectItem {
  id: string;
  name: string;
  nameVi: string;
  category: string;
  defaultIntensity: number;
  previewFilter?: string;
}

export const EFFECTS: EffectItem[] = [
  { id: "gaussianBlur", name: "Gaussian Blur", nameVi: "Mờ Gaussian", category: "blur", defaultIntensity: 0.5 },
  { id: "motionBlur", name: "Motion Blur", nameVi: "Mờ chuyển động", category: "blur", defaultIntensity: 0.5 },
  { id: "radialBlur", name: "Radial Blur", nameVi: "Mờ tỏa tròn", category: "blur", defaultIntensity: 0.5 },
  { id: "lensBlur", name: "Lens Blur", nameVi: "Mờ ống kính", category: "blur", defaultIntensity: 0.5 },
  { id: "vhs", name: "VHS", nameVi: "Băng VHS", category: "retro", defaultIntensity: 0.65 },
  { id: "filmGrain", name: "Film Grain", nameVi: "Hạt phim", category: "retro", defaultIntensity: 0.45 },
  { id: "crt", name: "CRT", nameVi: "Màn hình CRT", category: "retro", defaultIntensity: 0.6 },
  { id: "vintage", name: "Vintage", nameVi: "Cổ điển", category: "retro", defaultIntensity: 0.7 },
  { id: "distortion", name: "Distortion", nameVi: "Biến dạng", category: "distortion", defaultIntensity: 0.4 },
  { id: "wave", name: "Wave", nameVi: "Gợn sóng", category: "distortion", defaultIntensity: 0.4 },
  { id: "ripple", name: "Ripple", nameVi: "Sóng lan", category: "distortion", defaultIntensity: 0.45 },
  { id: "fisheye", name: "Fisheye", nameVi: "Mắt cá", category: "distortion", defaultIntensity: 0.5 },
  { id: "rgbSplit", name: "RGB Split", nameVi: "Tách kênh RGB", category: "glitch", defaultIntensity: 0.55 },
  { id: "pixelSort", name: "Pixel Sort", nameVi: "Xếp điểm ảnh", category: "glitch", defaultIntensity: 0.5 },
  { id: "glitch", name: "Digital Glitch", nameVi: "Nhiễu Glitch", category: "glitch", defaultIntensity: 0.6 },
  { id: "glow", name: "Glow", nameVi: "Phát sáng", category: "light", defaultIntensity: 0.5 },
  { id: "bloom", name: "Bloom", nameVi: "Tán sáng", category: "light", defaultIntensity: 0.5 },
  { id: "neon", name: "Neon", nameVi: "Đèn Neon", category: "light", defaultIntensity: 0.6 },
  { id: "lensFlare", name: "Lens Flare", nameVi: "Lóa ống kính", category: "light", defaultIntensity: 0.45 },
  { id: "cameraShake", name: "Camera Shake", nameVi: "Rung máy", category: "motion", defaultIntensity: 0.45 },
  { id: "zoomShake", name: "Zoom Shake", nameVi: "Rung zoom", category: "motion", defaultIntensity: 0.45 },
  { id: "vignette", name: "Vignette", nameVi: "Viền tối", category: "cinematic", defaultIntensity: 0.6 },
  { id: "letterbox", name: "Letterbox", nameVi: "Dải đen điện ảnh", category: "cinematic", defaultIntensity: 0.6 },
  { id: "depthOfField", name: "Depth of Field", nameVi: "Xóa phông", category: "cinematic", defaultIntensity: 0.5 },
  { id: "pixelate", name: "Pixelate", nameVi: "Điểm ảnh", category: "stylized", defaultIntensity: 0.5 },
  { id: "mosaic", name: "Mosaic", nameVi: "Khảm Mosaic", category: "stylized", defaultIntensity: 0.5 },
  { id: "comic", name: "Comic", nameVi: "Truyện tranh", category: "stylized", defaultIntensity: 0.7 },
  { id: "halftone", name: "Halftone", nameVi: "In lưới", category: "stylized", defaultIntensity: 0.55 },
  { id: "snow", name: "Snow", nameVi: "Tuyết rơi", category: "particles", defaultIntensity: 0.45 },
  { id: "rain", name: "Rain", nameVi: "Mưa rơi", category: "particles", defaultIntensity: 0.5 },
  { id: "dust", name: "Dust", nameVi: "Hạt bụi", category: "particles", defaultIntensity: 0.45 },
  { id: "sparks", name: "Sparks", nameVi: "Tia lửa", category: "particles", defaultIntensity: 0.5 },
  { id: "fire", name: "Procedural Fire", nameVi: "Hiệu ứng lửa", category: "particles", defaultIntensity: 0.5 },
];

export interface FilterPreset {
  id: string;
  name: string;
  nameVi: string;
  contrast: number;
  saturation: number;
  temperature: number;
  tint: number;
  brightness: number;
  vignette: number;
}

export const FILTER_PRESETS: FilterPreset[] = [
  { id: "none", name: "Natural", nameVi: "Tự nhiên", contrast: 0, saturation: 1, temperature: 0, tint: 0, brightness: 0, vignette: 0 },
  { id: "warm_film", name: "Warm Film", nameVi: "Phim ấm", contrast: 0.14, saturation: 1.12, temperature: 0.25, tint: 0.04, brightness: 0.02, vignette: 0.25 },
  { id: "cool_cinema", name: "Cool Cinema", nameVi: "Điện ảnh lạnh", contrast: 0.18, saturation: 0.88, temperature: -0.25, tint: -0.05, brightness: -0.02, vignette: 0.35 },
  { id: "washi_soft", name: "Washi Soft", nameVi: "Giấy Washi", contrast: -0.08, saturation: 0.82, temperature: 0.12, tint: 0.02, brightness: 0.06, vignette: 0.1 },
  { id: "mono_ink", name: "Mono Ink", nameVi: "Đen trắng mực", contrast: 0.28, saturation: 0, temperature: 0, tint: 0, brightness: 0.02, vignette: 0.3 },
  { id: "lime_punch", name: "Aura Vivid", nameVi: "Rực rỡ Aura", contrast: 0.22, saturation: 1.38, temperature: 0.06, tint: 0, brightness: 0.04, vignette: 0.12 },
];
