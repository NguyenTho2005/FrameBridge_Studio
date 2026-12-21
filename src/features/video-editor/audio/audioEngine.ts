import type { AudioSettings } from "../types";

interface TrackNodeSet {
  source: MediaElementAudioSourceNode;
  eqLow: BiquadFilterNode;
  eqMid: BiquadFilterNode;
  eqHigh: BiquadFilterNode;
  comp: DynamicsCompressorNode;
  pan: StereoPannerNode;
  gain: GainNode;
}

/**
 * Isolated Web Audio API mixer for the NLE preview stage.
 * Cleanly disposed when leaving the Video Editor workspace so zero AudioContexts leak.
 */
export class NleAudioEngine {
  private ctx: AudioContext | null = null;
  private masterGain: GainNode | null = null;
  private analyser: AnalyserNode | null = null;
  private nodes = new Map<HTMLMediaElement, TrackNodeSet>();
  private levelBuf = new Uint8Array(64);

  private ensureContext(): AudioContext | null {
    if (typeof window === "undefined") return null;
    if (!this.ctx) {
      const AC = window.AudioContext || (window as unknown as { webkitAudioContext: typeof AudioContext }).webkitAudioContext;
      if (!AC) return null;
      this.ctx = new AC();
      this.masterGain = this.ctx.createGain();
      this.analyser = this.ctx.createAnalyser();
      this.analyser.fftSize = 128;
      this.masterGain.connect(this.analyser);
      this.analyser.connect(this.ctx.destination);
    }
    if (this.ctx.state === "suspended") {
      void this.ctx.resume().catch(() => {});
    }
    return this.ctx;
  }

  public setMasterVolume(vol: number): void {
    if (this.masterGain) {
      this.masterGain.gain.value = Math.max(0, Math.min(2, vol));
    }
  }

  public syncElement(
    el: HTMLMediaElement,
    settings: AudioSettings,
    trackVolume: number,
    trackPan: number,
    audible: boolean,
    fadeMultiplier: number
  ): void {
    const ctx = this.ensureContext();
    if (!ctx || !this.masterGain) return;
    let set = this.nodes.get(el);
    if (!set) {
      try {
        const source = ctx.createMediaElementSource(el);
        const eqLow = ctx.createBiquadFilter();
        eqLow.type = "lowshelf";
        eqLow.frequency.value = 120;
        const eqMid = ctx.createBiquadFilter();
        eqMid.type = "peaking";
        eqMid.frequency.value = 1200;
        const eqHigh = ctx.createBiquadFilter();
        eqHigh.type = "highshelf";
        eqHigh.frequency.value = 6500;
        const comp = ctx.createDynamicsCompressor();
        const pan = ctx.createStereoPanner();
        const gain = ctx.createGain();
        source.connect(eqLow);
        eqLow.connect(eqMid);
        eqMid.connect(eqHigh);
        eqHigh.connect(comp);
        comp.connect(pan);
        pan.connect(gain);
        gain.connect(this.masterGain);
        set = { source, eqLow, eqMid, eqHigh, comp, pan, gain };
        this.nodes.set(el, set);
      } catch {
        // Fallback: direct HTMLMediaElement volume
        el.volume = audible ? Math.max(0, Math.min(1, settings.volume * trackVolume * fadeMultiplier)) : 0;
        return;
      }
    }
    set.eqLow.gain.value = settings.eqLowDb;
    set.eqMid.gain.value = settings.eqMidDb;
    set.eqHigh.gain.value = settings.eqHighDb;
    set.comp.ratio.value = settings.compressorEnabled ? 4 : 1;
    set.pan.pan.value = Math.max(-1, Math.min(1, settings.pan + trackPan));
    set.gain.gain.value =
      audible && !settings.muted
        ? Math.max(0, Math.min(4, settings.volume * trackVolume * fadeMultiplier))
        : 0;
  }

  public sampleMasterLevel(): number {
    if (!this.analyser) return 0;
    this.analyser.getByteTimeDomainData(this.levelBuf);
    let peak = 0;
    for (let i = 0; i < this.levelBuf.length; i++) {
      const v = Math.abs(this.levelBuf[i] - 128) / 128;
      if (v > peak) peak = v;
    }
    return peak;
  }

  public dispose(): void {
    for (const set of this.nodes.values()) {
      try {
        set.source.disconnect();
        set.gain.disconnect();
      } catch {
        // ignore
      }
    }
    this.nodes.clear();
    if (this.ctx) {
      void this.ctx.close().catch(() => {});
      this.ctx = null;
    }
    this.masterGain = null;
    this.analyser = null;
  }
}
