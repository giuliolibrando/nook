/** How far behind the sound may start, so that a late piece does not leave a gap. */
const LEAD = 0.08;
/** Sound that waits longer than this is dropped: it would be heard too late. */
const MAX_WAIT = 0.6;

/** Turns interleaved 16-bit samples into one list per channel, from -1 to 1. */
export function splitChannels(samples: Int16Array, channels: number): Float32Array<ArrayBuffer>[] {
  const frames = Math.floor(samples.length / channels);
  return Array.from({ length: channels }, (_, channel) => {
    const out = new Float32Array(frames);
    for (let i = 0; i < frames; i++) out[i] = samples[i * channels + channel] / 32768;
    return out;
  });
}

/** When to start the next piece: right after the last one, or `null` to drop it. */
export function nextStart(now: number, queuedUntil: number): number | null {
  if (queuedUntil < now) return now + LEAD;
  return queuedUntil - now > MAX_WAIT ? null : queuedUntil;
}

/** Plays the sound of a remote desktop as it comes. */
export class RemoteAudio {
  #context: AudioContext | null = null;
  #gain: GainNode | null = null;
  #queuedUntil = 0;
  #volume = 1;
  #muted = false;

  /** `packet` holds the channels at byte 1, the rate at byte 4 and the samples from byte 8. */
  play(packet: ArrayBuffer): void {
    const view = new DataView(packet);
    const channels = view.getUint8(1);
    const rate = view.getUint32(4, true);
    const count = Math.floor((packet.byteLength - 8) / 2);
    if (channels === 0 || rate === 0 || count < channels) return;

    const context = this.#open();
    if (!context || !this.#gain || context.state !== "running") return;
    const start = nextStart(context.currentTime, this.#queuedUntil);
    if (start === null) return;

    const parts = splitChannels(new Int16Array(packet, 8, count), channels);
    const buffer = context.createBuffer(channels, parts[0].length, rate);
    parts.forEach((part, channel) => buffer.copyToChannel(part, channel));
    const source = context.createBufferSource();
    source.buffer = buffer;
    source.connect(this.#gain);
    source.start(start);
    this.#queuedUntil = start + buffer.duration;
  }

  /** Web views start silent until the user clicks or types. */
  resume(): void {
    if (this.#context?.state === "suspended") void this.#context.resume().catch(() => {});
  }

  /** From 0 to 1. */
  setVolume(volume: number): void {
    this.#volume = volume;
    this.#applyVolume();
  }

  setMuted(muted: boolean): void {
    this.#muted = muted;
    this.#applyVolume();
  }

  close(): void {
    void this.#context?.close().catch(() => {});
    this.#context = null;
    this.#gain = null;
    this.#queuedUntil = 0;
  }

  #open(): AudioContext | null {
    if (!this.#context && typeof AudioContext !== "undefined") {
      this.#context = new AudioContext();
      this.#gain = this.#context.createGain();
      this.#gain.connect(this.#context.destination);
      this.#applyVolume();
      this.resume();
    }
    return this.#context;
  }

  #applyVolume(): void {
    if (this.#gain) this.#gain.gain.value = this.#muted ? 0 : this.#volume;
  }
}
