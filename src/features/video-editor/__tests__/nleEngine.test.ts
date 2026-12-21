import { describe, expect, it } from "vitest";
import { parseCubeLut, sampleCubeLut } from "../color/lutParser";
import { NLE_TRANSLATIONS } from "../i18n/nleTranslations";
import { applyEasing, evaluateKeyframeTrack, timelineUsToSourceUs } from "../keyframes/interpolation";
import { exportSrtClient, exportVttClient, parseSrtClient } from "../subtitles/parser";
import {
  createDefaultClip,
  deleteClips,
  formatTimecode,
  snapTimeUs,
  splitClipAt,
} from "../timeline/timelineMath";
import { TRANSITIONS } from "../transitions/catalog";
import { EFFECTS } from "../effects/catalog";
import { ORIGINAL_GRAPHICS } from "../graphics/catalog";
import type { NleTimeline } from "../types";

function makeTimeline(): NleTimeline {
  return {
    schemaVersion: 1,
    width: 1920,
    height: 1080,
    fps: { num: 30, den: 1 },
    aspectPreset: "16:9",
    backgroundColor: "#111111",
    durationUs: 6_000_000,
    tracks: [
      {
        id: "t-vid",
        name: "Video 1",
        kind: "video",
        order: 0,
        locked: false,
        visible: true,
        muted: false,
        solo: false,
        volume: 1,
        pan: 0,
        clips: [createDefaultClip("video", "Clip 1", 0, 4_000_000, "a1")],
      },
    ],
    markers: [],
    groups: [],
    compoundSequences: [],
  };
}

describe("NLE timeline math", () => {
  it("formats timecode accurately without floating drift", () => {
    expect(formatTimecode(65_500_000, { num: 30, den: 1 })).toBe("00:01:05:15");
    expect(formatTimecode(300_000_000, { num: 30, den: 1 })).toBe("00:05:00:00");
  });

  it("splits, snaps, and ripple-deletes clips", () => {
    const tl = makeTimeline();
    const cid = tl.tracks[0].clips[0].id;
    const split = splitClipAt(tl, cid, 2_000_000);
    expect(split.tracks[0].clips).toHaveLength(2);
    expect(snapTimeUs(split, 2_040_000, 100_000, 0)).toBe(2_000_000);

    const afterRipple = deleteClips(split, new Set([split.tracks[0].clips[0].id]), true);
    expect(afterRipple.tracks[0].clips).toHaveLength(1);
    expect(afterRipple.tracks[0].clips[0].startUs).toBe(0);
  });
});

describe("NLE keyframes and speed ramps", () => {
  it("evaluates all easing curves and loops", () => {
    expect(applyEasing(0.5, "linear", null)).toBeCloseTo(0.5, 4);
    expect(applyEasing(0.9, "hold", null)).toBe(0);
    expect(applyEasing(1.0, "hold", null)).toBe(1);
    expect(applyEasing(0.5, "easeIn", null)).toBeLessThan(0.25);
    expect(applyEasing(0.5, "easeOut", null)).toBeGreaterThan(0.75);
    expect(applyEasing(0.5, "easeInOut", null)).toBeCloseTo(0.5, 4);
    expect(applyEasing(0.5, "bezier", [0.42, 0, 0.58, 1])).toBeCloseTo(0.5, 1);

    const val = evaluateKeyframeTrack(
      {
        property: "opacity",
        loopMode: "pingPong",
        keyframes: [
          { id: "1", timeUs: 0, value: 0, easing: "linear", bezier: null },
          { id: "2", timeUs: 1_000_000, value: 1, easing: "linear", bezier: null },
        ],
      },
      1_250_000,
      0
    );
    expect(val).toBeCloseTo(0.75, 4);
  });

  it("integrates a narrow off-grid ramp without skipping its control points", () => {
    expect(timelineUsToSourceUs(10_000_000, 10_000_000, [
      { position: 0, speed: 1 },
      { position: 0.124, speed: 1 },
      { position: 0.125, speed: 9 },
      { position: 0.126, speed: 1 },
      { position: 1, speed: 1 },
    ], 1)).toBe(10_080_000);
  });

  it("integrates speed ramp curves", () => {
    const mapped = timelineUsToSourceUs(
      2_000_000,
      2_000_000,
      [
        { position: 0, speed: 1 },
        { position: 1, speed: 3 },
      ],
      1
    );
    expect(Math.abs(mapped - 4_000_000)).toBeLessThan(20_000);
  });
});

describe("NLE subtitles, LUTs, catalogs, and translations", () => {
  it("round-trips Vietnamese SRT and VTT subtitles", () => {
    const srt = "1\n00:00:01,000 --> 00:00:03,500\nXin chào Việt Nam — Dấu tiếng Việt!\n\n";
    const cues = parseSrtClient(srt);
    expect(cues).toHaveLength(1);
    expect(cues[0].text).toContain("Việt Nam");
    expect(exportSrtClient(cues)).toContain("00:00:01,000 --> 00:00:03,500");
    expect(exportVttClient(cues)).toContain("WEBVTT");
  });

  it("parses and samples .cube 3D LUTs", () => {
    let raw = 'TITLE "Id"\nLUT_3D_SIZE 2\n';
    for (const b of [0, 1]) {
      for (const g of [0, 1]) {
        for (const r of [0, 1]) {
          raw += `${r}.0 ${g}.0 ${b}.0\n`;
        }
      }
    }
    const lut = parseCubeLut(raw);
    expect(lut.size).toBe(2);
    expect(sampleCubeLut(lut, 1, 0, 1)).toEqual([1, 0, 1]);
  });

  it("ships complete EN/VI translation parity and full catalogs", () => {
    expect(Object.keys(NLE_TRANSLATIONS.vi).sort()).toEqual(
      Object.keys(NLE_TRANSLATIONS.en).sort()
    );
    expect(TRANSITIONS.length).toBe(15);
    expect(EFFECTS.length).toBe(33);
    expect(ORIGINAL_GRAPHICS.length).toBeGreaterThanOrEqual(7);
  });
});
