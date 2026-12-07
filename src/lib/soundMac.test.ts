import { encodeWav, soundRoute } from "./sound";

// Mac support Slice 8 (2026-12-07): WKWebView won't start Web Audio until the window has been
// clicked, so on a Mac a cue is rendered offline and played by the app through macOS.

describe("where a cue plays", () => {
  it("through macOS in the Mac app, through Web Audio on Windows and in a browser preview", () => {
    expect(soundRoute("mac", true)).toBe("native");
    expect(soundRoute("windows", true)).toBe("web");
    expect(soundRoute("mac", false)).toBe("web");
    expect(soundRoute("windows", false)).toBe("web");
  });
});

describe("a rendered cue as a WAV file", () => {
  const text = (b: Uint8Array, at: number, n: number) => String.fromCharCode(...b.slice(at, at + n));
  const view = (b: Uint8Array) => new DataView(b.buffer, b.byteOffset, b.byteLength);

  it("is 16-bit PCM with the channels and rate it was rendered at", () => {
    const left = new Float32Array([0, 0.5, -0.5, 1]);
    const right = new Float32Array([0, 0.25, -0.25, -1]);
    const wav = encodeWav([left, right], 44100);
    const v = view(wav);
    expect(text(wav, 0, 4)).toBe("RIFF");
    expect(v.getUint32(4, true)).toBe(wav.length - 8);
    expect(text(wav, 8, 4)).toBe("WAVE");
    expect(text(wav, 12, 4)).toBe("fmt ");
    expect(v.getUint16(20, true)).toBe(1); // PCM
    expect(v.getUint16(22, true)).toBe(2);
    expect(v.getUint32(24, true)).toBe(44100);
    expect(v.getUint16(34, true)).toBe(16);
    expect(text(wav, 36, 4)).toBe("data");
    expect(v.getUint32(40, true)).toBe(4 * 2 * 2);
    expect(wav.length).toBe(44 + 16);
    // Interleaved: left, right, left, right…
    expect(v.getInt16(44 + 4, true)).toBe(Math.round(0.5 * 32767));
    expect(v.getInt16(44 + 6, true)).toBe(Math.round(0.25 * 32767));
  });

  it("clips samples past full scale instead of wrapping them", () => {
    const wav = encodeWav([new Float32Array([2, -2])], 22050);
    const v = view(wav);
    expect(v.getInt16(44, true)).toBe(32767);
    expect(v.getInt16(46, true)).toBe(-32767);
  });
});
