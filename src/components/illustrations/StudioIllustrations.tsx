import React from "react";

/**
 * Original Japanese Editorial Minimalism + Anime/Manga flat-vector SVG assets.
 * Static, strictly theme-aware via CSS custom properties, each < 1.8 KB.
 * Zero continuous animations, crisp ink-line strokes (1.4–1.6px) & restrained cel fills.
 */

export const BrandStampMark: React.FC<{ size?: number }> = ({ size = 20 }) => (
  <svg
    width={size}
    height={size}
    viewBox="0 0 32 32"
    fill="none"
    aria-hidden="true"
  >
    <rect
      x="2.5"
      y="3.5"
      width="27"
      height="25"
      rx="4.5"
      fill="var(--cel-fill)"
      stroke="var(--ink-stroke)"
      strokeWidth="1.6"
    />
    <path
      d="M7 22C10.5 11.5 21.5 11.5 25 22"
      stroke="var(--cel-accent)"
      strokeWidth="2.3"
      strokeLinecap="round"
    />
    <line
      x1="10.5"
      y1="17"
      x2="10.5"
      y2="24"
      stroke="var(--ink-stroke)"
      strokeWidth="1.5"
      strokeLinecap="round"
    />
    <line
      x1="21.5"
      y1="17"
      x2="21.5"
      y2="24"
      stroke="var(--ink-stroke)"
      strokeWidth="1.5"
      strokeLinecap="round"
    />
    {/* Small hanko seal square */}
    <rect
      x="21.5"
      y="5.5"
      width="5.2"
      height="5.2"
      rx="1"
      fill="var(--cel-stamp)"
    />
  </svg>
);

export const EmptyProjectsIllustration: React.FC = () => (
  <svg
    width="126"
    height="86"
    viewBox="0 0 126 86"
    fill="none"
    aria-hidden="true"
  >
    {/* Subtle offset manga panel shadow */}
    <rect
      x="18"
      y="20"
      width="92"
      height="54"
      rx="5"
      fill="var(--cel-fill)"
      opacity="0.55"
    />
    {/* Clapperboard body */}
    <rect
      x="14"
      y="16"
      width="92"
      height="54"
      rx="5"
      fill="var(--cel-paper)"
      stroke="var(--ink-stroke)"
      strokeWidth="1.5"
    />
    {/* Clapper strip */}
    <path
      d="M14 28H106"
      stroke="var(--ink-stroke)"
      strokeWidth="1.5"
    />
    <path
      d="M22 16L29 28M38 16L45 28M54 16L61 28M70 16L77 28M86 16L93 28"
      stroke="var(--cel-accent)"
      strokeWidth="2.1"
    />
    {/* Frame viewport inside board */}
    <rect
      x="26"
      y="37"
      width="44"
      height="24"
      rx="3"
      fill="var(--cel-fill)"
      stroke="var(--ink-stroke)"
      strokeWidth="1.3"
    />
    <polygon points="44,43 55,49 44,55" fill="var(--cel-accent)" />
    {/* Registration marks + Hanko cut stamp */}
    <rect x="78" y="38" width="18" height="7" rx="1.5" fill="var(--cel-stamp)" />
    <text
      x="87"
      y="43.7"
      textAnchor="middle"
      fontSize="5.2"
      fontWeight="700"
      fill="#FFFFFF"
      fontFamily="monospace"
    >
      CUT 01
    </text>
    <line
      x1="78"
      y1="52"
      x2="96"
      y2="52"
      stroke="var(--ink-stroke)"
      strokeWidth="1.4"
      strokeLinecap="round"
    />
    <line
      x1="78"
      y1="58"
      x2="89"
      y2="58"
      stroke="var(--wisteria)"
      strokeWidth="1.6"
      strokeLinecap="round"
    />
    {/* Anime corner crop ticks */}
    <path
      d="M8 22V10H20M112 64V76H100"
      stroke="var(--ink-stroke)"
      strokeWidth="1.2"
      strokeLinecap="round"
      opacity="0.55"
    />
  </svg>
);

export const EmptyPreviewIllustration: React.FC = () => (
  <svg
    width="156"
    height="98"
    viewBox="0 0 156 98"
    fill="none"
    aria-hidden="true"
  >
    {/* Offset backing sheet (anime cel stack) */}
    <rect
      x="24"
      y="16"
      width="112"
      height="70"
      rx="5"
      fill="var(--cel-fill)"
      stroke="var(--ink-stroke)"
      strokeWidth="1.1"
      opacity="0.5"
    />
    {/* Main animation cel sheet */}
    <rect
      x="18"
      y="11"
      width="112"
      height="70"
      rx="5"
      fill="var(--cel-paper)"
      stroke="var(--ink-stroke)"
      strokeWidth="1.5"
    />
    {/* Registration peg bar holes */}
    <circle cx="56" cy="17.5" r="2.1" fill="var(--ink-stroke)" />
    <rect x="69" y="15.8" width="10" height="3.4" rx="1.7" fill="var(--cel-stamp)" />
    <circle cx="92" cy="17.5" r="2.1" fill="var(--ink-stroke)" />
    {/* Safe-area dashed frame */}
    <rect
      x="32"
      y="26"
      width="84"
      height="44"
      rx="2"
      fill="var(--cel-fill)"
      stroke="var(--cel-accent)"
      strokeWidth="1.2"
      strokeDasharray="4 3"
    />
    {/* Viewfinder corner brackets */}
    <path
      d="M28 28V22H35M120 28V22H113M28 68V74H35M120 68V74H113"
      stroke="var(--ink-stroke)"
      strokeWidth="1.5"
      strokeLinecap="round"
    />
    {/* Play motif */}
    <circle
      cx="74"
      cy="48"
      r="13"
      fill="var(--cel-paper)"
      stroke="var(--ink-stroke)"
      strokeWidth="1.5"
    />
    <polygon points="70,42 81,48 70,54" fill="var(--cel-accent)" />
    {/* Subtle cross hair ticks */}
    <path
      d="M74 28V31M74 65V68M36 48H40M108 48H112"
      stroke="var(--ink-stroke)"
      strokeWidth="1.1"
      opacity="0.45"
    />
  </svg>
);

export const EmptyAgentIllustration: React.FC = () => (
  <svg
    width="126"
    height="84"
    viewBox="0 0 126 84"
    fill="none"
    aria-hidden="true"
  >
    {/* Storyboard dialogue frame */}
    <rect
      x="18"
      y="16"
      width="72"
      height="44"
      rx="6"
      fill="var(--cel-fill)"
      opacity="0.6"
    />
    <rect
      x="14"
      y="12"
      width="72"
      height="44"
      rx="6"
      fill="var(--cel-paper)"
      stroke="var(--ink-stroke)"
      strokeWidth="1.5"
    />
    <path
      d="M30 56L24 66L42 56"
      fill="var(--cel-paper)"
      stroke="var(--ink-stroke)"
      strokeWidth="1.5"
      strokeLinejoin="round"
    />
    {/* Script lines */}
    <line
      x1="25"
      y1="25"
      x2="72"
      y2="25"
      stroke="var(--ink-stroke)"
      strokeWidth="1.7"
      strokeLinecap="round"
    />
    <line
      x1="25"
      y1="34"
      x2="63"
      y2="34"
      stroke="var(--cel-accent)"
      strokeWidth="1.8"
      strokeLinecap="round"
    />
    <line
      x1="25"
      y1="43"
      x2="49"
      y2="43"
      stroke="var(--wisteria)"
      strokeWidth="1.7"
      strokeLinecap="round"
    />
    {/* Manga G-pen nib */}
    <path
      d="M93 58L108 22L115 26L100 62L91 66L93 58Z"
      fill="var(--cel-stamp)"
      stroke="var(--ink-stroke)"
      strokeWidth="1.4"
      strokeLinejoin="round"
    />
    <circle cx="101" cy="44" r="1.8" fill="var(--cel-paper)" />
  </svg>
);

export const EmptyMediaIllustration: React.FC = () => (
  <svg
    width="120"
    height="80"
    viewBox="0 0 120 80"
    fill="none"
    aria-hidden="true"
  >
    {/* Background picture frame */}
    <rect
      x="16"
      y="16"
      width="56"
      height="42"
      rx="5"
      fill="var(--cel-paper)"
      stroke="var(--ink-stroke)"
      strokeWidth="1.5"
    />
    <circle
      cx="33"
      cy="31"
      r="5.5"
      fill="var(--cel-stamp)"
      stroke="var(--ink-stroke)"
      strokeWidth="1.3"
    />
    <path
      d="M21 53L36 39L47 48L57 41L67 53"
      stroke="var(--cel-accent)"
      strokeWidth="1.8"
      strokeLinecap="round"
      strokeLinejoin="round"
    />
    {/* Overlapping audio/film reel card */}
    <rect
      x="62"
      y="24"
      width="40"
      height="42"
      rx="5"
      fill="var(--cel-fill)"
      stroke="var(--ink-stroke)"
      strokeWidth="1.5"
    />
    <circle cx="82" cy="42" r="9" fill="var(--cel-paper)" stroke="var(--wisteria)" strokeWidth="1.6" />
    <circle cx="82" cy="42" r="2.6" fill="var(--ink-stroke)" />
    {/* Mini waveform line */}
    <path
      d="M69 58H73L75 54L78 61L81 56L84 59L87 55L89 58H95"
      stroke="var(--cel-accent)"
      strokeWidth="1.4"
      strokeLinecap="round"
      strokeLinejoin="round"
    />
  </svg>
);
