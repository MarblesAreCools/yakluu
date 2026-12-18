// Audio worklets for Settings → Voice (and, later, calls).
// yk-capture: cuts the mic into 20 ms frames (960 samples at 48 kHz) of
// 16-bit PCM and posts each one with its loudness.
// yk-playback: plays queued 16-bit frames; silence when there are none.
const FRAME = 960;

class Capture extends AudioWorkletProcessor {
  constructor() {
    super();
    this.buf = new Int16Array(FRAME);
    this.n = 0;
    this.sum = 0;
  }
  process(inputs) {
    const ch = inputs[0] && inputs[0][0];
    if (!ch) return true;
    for (let i = 0; i < ch.length; i++) {
      const v = Math.max(-1, Math.min(1, ch[i]));
      this.sum += v * v;
      this.buf[this.n++] = v < 0 ? v * 0x8000 : v * 0x7fff;
      if (this.n === FRAME) {
        const frame = this.buf;
        this.port.postMessage({ frame, rms: Math.sqrt(this.sum / FRAME) }, [frame.buffer]);
        this.buf = new Int16Array(FRAME);
        this.n = 0;
        this.sum = 0;
      }
    }
    return true;
  }
}

class Playback extends AudioWorkletProcessor {
  constructor() {
    super();
    this.queue = [];
    this.pos = 0;
    this.port.onmessage = (e) => this.queue.push(e.data);
  }
  process(_inputs, outputs) {
    const out = outputs[0][0];
    for (let i = 0; i < out.length; i++) {
      const cur = this.queue[0];
      if (!cur) {
        out[i] = 0;
        continue;
      }
      out[i] = cur[this.pos++] / 0x8000;
      if (this.pos >= cur.length) {
        this.queue.shift();
        this.pos = 0;
      }
    }
    for (let c = 1; c < outputs[0].length; c++) outputs[0][c].set(out);
    return true;
  }
}

registerProcessor("yk-capture", Capture);
registerProcessor("yk-playback", Playback);
