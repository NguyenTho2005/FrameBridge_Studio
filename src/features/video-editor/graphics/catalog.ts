export interface OriginalGraphicItem {
  id: string;
  label: string;
  labelVi: string;
  kind: "sticker" | "shape" | "lowerThird" | "progressBar" | "countdown" | "logo";
  color: string;
  svgMarkup: string;
}

/** 100% original FrameBridge vector graphics & stickers (zero third-party copied packs). */
export const ORIGINAL_GRAPHICS: OriginalGraphicItem[] = [
  {
    id: "badge-spark",
    label: "Aura Star",
    labelVi: "Ngôi sao Aura",
    kind: "sticker",
    color: "#D5F68A",
    svgMarkup:
      '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 120 120"><path d="M60 10 L74 46 L110 60 L74 74 L60 110 L46 74 L10 60 L46 46 Z" fill="#D5F68A" stroke="#171717" stroke-width="5" stroke-linejoin="round"/></svg>',
  },
  {
    id: "badge-live",
    label: "LIVE Pill",
    labelVi: "Nhãn TRỰC TIẾP",
    kind: "sticker",
    color: "#F7AFD3",
    svgMarkup:
      '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 160 64"><rect x="6" y="6" width="148" height="52" rx="26" fill="#F7AFD3" stroke="#171717" stroke-width="5"/><circle cx="38" cy="32" r="9" fill="#FFFCF7"/><text x="92" y="40" font-family="Noto Sans, sans-serif" font-weight="800" font-size="24" text-anchor="middle" fill="#171717">LIVE</text></svg>',
  },
  {
    id: "shape-frame",
    label: "Manga Bubble",
    labelVi: "Bong bóng Manga",
    kind: "shape",
    color: "#FFFCF7",
    svgMarkup:
      '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 220 120"><path d="M18 14 H202 A10 10 0 0 1 212 24 V80 A10 10 0 0 1 202 90 H78 L46 112 L54 90 H18 A10 10 0 0 1 8 80 V24 A10 10 0 0 1 18 14 Z" fill="#FFFCF7" stroke="#171717" stroke-width="5" stroke-linejoin="round"/></svg>',
  },
  {
    id: "lower-third-ed",
    label: "Editorial Lower Third",
    labelVi: "Chú thích tên góc dưới",
    kind: "lowerThird",
    color: "#B4A0FF",
    svgMarkup:
      '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 420 86"><rect x="10" y="10" width="400" height="66" rx="10" fill="#171717"/><rect x="4" y="4" width="400" height="66" rx="10" fill="#FFFCF7" stroke="#171717" stroke-width="4"/><rect x="4" y="4" width="16" height="66" rx="6" fill="#D5F68A" stroke="#171717" stroke-width="4"/><text x="34" y="34" font-family="Noto Sans, sans-serif" font-weight="800" font-size="22" fill="#171717">FrameBridge Host</text><text x="34" y="57" font-family="Noto Sans, sans-serif" font-size="14" fill="#666159">Creative Director</text></svg>',
  },
  {
    id: "progress-bar",
    label: "Progress Bar",
    labelVi: "Thanh tiến độ",
    kind: "progressBar",
    color: "#D5F68A",
    svgMarkup:
      '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 360 28"><rect x="4" y="6" width="352" height="16" rx="8" fill="#171717" stroke="#FFFCF7" stroke-width="2"/><rect x="6" y="8" width="210" height="12" rx="6" fill="#D5F68A"/></svg>',
  },
  {
    id: "countdown-3",
    label: "Countdown Ring",
    labelVi: "Vòng đếm ngược",
    kind: "countdown",
    color: "#A4D8C0",
    svgMarkup:
      '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 120 120"><circle cx="60" cy="60" r="48" fill="#26262F" stroke="#171717" stroke-width="6"/><circle cx="60" cy="60" r="42" fill="none" stroke="#D5F68A" stroke-width="8" stroke-dasharray="200 70" stroke-linecap="round"/><text x="60" y="74" font-family="Noto Sans Mono, monospace" font-weight="800" font-size="44" text-anchor="middle" fill="#FFFCF7">3</text></svg>',
  },
  {
    id: "logo-stamp",
    label: "FB Stamp",
    labelVi: "Con dấu FB",
    kind: "logo",
    color: "#C84435",
    svgMarkup:
      '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 120 120"><rect x="10" y="10" width="100" height="100" rx="18" fill="#C84435" stroke="#171717" stroke-width="5"/><text x="60" y="73" font-family="Noto Sans Display, sans-serif" font-weight="900" font-size="44" text-anchor="middle" fill="#FFFCF7">FB</text></svg>',
  },
];
