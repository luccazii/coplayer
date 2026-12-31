export type ResponseSoundKind = "success" | "error";

interface AudioContextHost {
  AudioContext?: typeof AudioContext;
  webkitAudioContext?: typeof AudioContext;
}

interface ToneSpec {
  freq: number;
  endFreq: number;
  dur: number;
  gain: number;
  attack: number;
}

const DEFAULT_VOLUME = 0.55;

// "Gota" (soft waterdrop): subtle ascending sine for success, muted descending sine for error.
const RESPONSE_TONES: Record<ResponseSoundKind, ToneSpec> = {
  success: { freq: 500, endFreq: 760, dur: 0.11, gain: 0.25, attack: 0.01 },
  error: { freq: 250, endFreq: 165, dur: 0.14, gain: 0.3, attack: 0.01 },
};

let sharedContext: AudioContext | null = null;

function resolveAudioContext(): AudioContext | null {
  if (sharedContext) return sharedContext;

  const host = globalThis as AudioContextHost;
  const AudioCtx = host.AudioContext ?? host.webkitAudioContext;
  if (!AudioCtx) return null;

  sharedContext = new AudioCtx();

  return sharedContext;
}

export function primeResponseSound(): void {
  try {
    const ctx = resolveAudioContext();
    if (!ctx) return;

    if (ctx.state === "suspended") {
      void ctx.resume();
    }
  } catch {
    // Ignore audio initialization failures in headless or restricted WebViews.
  }
}

export function playResponseSound(kind: ResponseSoundKind): void {
  try {
    const ctx = resolveAudioContext();
    if (!ctx) return;

    if (ctx.state === "suspended") {
      void ctx.resume();
    }

    const spec = RESPONSE_TONES[kind];
    const start = ctx.currentTime;
    const osc = ctx.createOscillator();
    const env = ctx.createGain();

    osc.type = "sine";
    osc.frequency.setValueAtTime(spec.freq, start);
    osc.frequency.exponentialRampToValueAtTime(spec.endFreq, start + spec.dur);

    env.gain.setValueAtTime(0.0001, start);
    env.gain.linearRampToValueAtTime(spec.gain * DEFAULT_VOLUME, start + spec.attack);
    env.gain.exponentialRampToValueAtTime(0.0001, start + spec.dur);

    osc.connect(env);
    env.connect(ctx.destination);
    osc.start(start);
    osc.stop(start + spec.dur + 0.02);
  } catch {
    // Never let audio playback errors disrupt chat state updates.
  }
}
