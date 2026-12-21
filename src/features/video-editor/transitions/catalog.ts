export interface TransitionItem {
  id: string;
  name: string;
  nameVi: string;
  category: string;
  defaultDurationUs: number;
}

export const TRANSITIONS: TransitionItem[] = [
  { id: "fade", name: "Fade", nameVi: "Mờ dần", category: "basic", defaultDurationUs: 500_000 },
  { id: "crossDissolve", name: "Cross Dissolve", nameVi: "Hòa tan chéo", category: "basic", defaultDurationUs: 600_000 },
  { id: "slide", name: "Slide", nameVi: "Trượt", category: "motion", defaultDurationUs: 500_000 },
  { id: "zoom", name: "Zoom", nameVi: "Thu phóng", category: "motion", defaultDurationUs: 500_000 },
  { id: "push", name: "Push", nameVi: "Đẩy cảnh", category: "motion", defaultDurationUs: 500_000 },
  { id: "wipe", name: "Wipe", nameVi: "Quét ngang", category: "basic", defaultDurationUs: 500_000 },
  { id: "spin", name: "Spin", nameVi: "Xoay", category: "motion", defaultDurationUs: 500_000 },
  { id: "blur", name: "Blur", nameVi: "Nhòe chuyển", category: "stylized", defaultDurationUs: 500_000 },
  { id: "flash", name: "Flash", nameVi: "Chớp sáng", category: "light", defaultDurationUs: 350_000 },
  { id: "glitch", name: "Glitch", nameVi: "Nhiễu số", category: "stylized", defaultDurationUs: 400_000 },
  { id: "shake", name: "Shake", nameVi: "Rung chuyển", category: "motion", defaultDurationUs: 400_000 },
  { id: "maskReveal", name: "Mask Reveal", nameVi: "Mở mặt nạ", category: "stylized", defaultDurationUs: 600_000 },
  { id: "filmBurn", name: "Film Burn", nameVi: "Cháy phim", category: "light", defaultDurationUs: 650_000 },
  { id: "lightLeak", name: "Light Leak", nameVi: "Lọt sáng", category: "light", defaultDurationUs: 650_000 },
  { id: "flip3d", name: "3D Flip", nameVi: "Lật 3D", category: "motion", defaultDurationUs: 550_000 },
];
