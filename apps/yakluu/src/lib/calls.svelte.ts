// The one call (or none), its sounds, and each chat's call lines.
import { api, errText } from "./api";
import { isWeb } from "./transport";
import type { CallLineView, CallOutcome, CallPhase, CallView, ContactView, UiEvent, VideoKind } from "./types";
import { ShareError, startShare, type Share } from "./video/share";
import { Watch } from "./video/watch.svelte";
import { startCallAudio, type CallAudio } from "./voice/call";
import { loadVoice, voice } from "./voice/settings.svelte";
import { ring, ringback, unlockAudio, type Tone } from "./voice/tones";

const ENDED_MS = 4000;

export const IDLE_CALL: CallView = {
  phase: "idle", peer: null, started_at: null, muted: false, deafened: false,
  peer_muted: false, peer_deafened: false, peer_talking: false, path: "unknown",
  screen: false, camera: false, peer_screen: null, peer_camera: null,
};

export const PTT_PROBLEM = "Push-to-talk isn't working, so you're muted. Check Settings → Voice.";

/** A call line's text, e.g. "📞 Call · 23 min · 9:41 PM". */
export function callLineText(line: CallLineView, name: string, time: string): string {
  switch (line.kind) {
    case "missed":
      return `📞 Missed call from ${name} · ${time}`;
    case "call":
      return `📞 Call · ${Math.max(1, Math.round(line.secs / 60))} min · ${time}`;
    case "no_answer":
      return `📞 No answer · ${time}`;
    case "declined":
      return `📞 ${name} declined · ${time}`;
    case "refused":
      return `📞 Declined call from ${name} · ${time}`;
    case "cancelled":
      return `📞 Cancelled call · ${time}`;
  }
}

/** What the call bar says for a moment after a call ends, if anything. */
function endedText(outcome: CallOutcome, name: string): string | null {
  switch (outcome) {
    case "no_answer":
      return "No answer";
    case "declined":
      return `${name} declined`;
    case "busy":
      return `${name} is in another call`;
    case "lost":
      return "Call lost";
    default:
      return null;
  }
}

class CallState {
  call = $state<CallView>({ ...IDLE_CALL });
  lines = $state<Record<string, CallLineView[]>>({});
  /** Contacts whose app is too old for calls (found out by trying). */
  needsUpdate = $state<Record<string, boolean>>({});
  /** Why the last call ended, shown in its chat for a few seconds. */
  ended = $state<{ contact: string; text: string } | null>(null);
  micError = $state<string | null>(null);
  pttProblem = $state(false);
  /** What we're sending. */
  video = $state<Record<VideoKind, boolean>>({ screen: false, camera: false });
  /** Our camera, for the preview. */
  cameraStream = $state.raw<MediaStream | null>(null);
  videoError = $state<string | null>(null);
  /** The other person's video, during a call. */
  watch = $state.raw<Watch | null>(null);
  private shares: Partial<Record<VideoKind, Share>> = {};
  private starting: Partial<Record<VideoKind, boolean>> = {};
  private tone: Tone | null = null;
  private audio: Promise<CallAudio | null> | null = null;
  private endedTimer: ReturnType<typeof setTimeout> | undefined;

  /** Desktop: picks up a call already ringing or on (e.g. after a reload). */
  async init() {
    if (isWeb) return;
    unlockAudio();
    api.onCallPttProblem(() => {
      if (this.call.phase !== "idle") this.pttProblem = true;
    }).catch(() => {});
    try {
      this.set(await api.callState());
    } catch {
      // No call to pick up.
    }
  }

  async loadLines(contact: string) {
    try {
      this.lines[contact] = await api.callLines(contact);
    } catch {
      this.lines[contact] ??= [];
    }
  }

  /** Handles call events; false if `ev` isn't one. */
  onEvent(ev: UiEvent, nameOf: (key: string) => string): boolean {
    switch (ev.type) {
      case "call":
        if (!isWeb) this.set(ev.call);
        return true;
      case "call_line": {
        const list = (this.lines[ev.line.contact] ??= []);
        if (!list.some((l) => l.id === ev.line.id)) list.push(ev.line);
        return true;
      }
      case "video_keyframe":
        this.shares[ev.kind]?.keyframe();
        return true;
      case "call_ended": {
        if (isWeb) return true;
        const text = endedText(ev.outcome, nameOf(ev.contact));
        if (text) {
          this.ended = { contact: ev.contact, text };
          clearTimeout(this.endedTimer);
          this.endedTimer = setTimeout(() => (this.ended = null), ENDED_MS);
        }
        return true;
      }
      case "connection":
        // Updating restarts their app, so it's worth another try.
        if (ev.state !== "direct" && ev.state !== "relay") delete this.needsUpdate[ev.contact];
        return false;
      default:
        return false;
    }
  }

  private set(v: CallView) {
    const was = this.call;
    this.call = v;
    if (v.phase !== was.phase) this.changed(v.phase);
    if (v.phase === "active" || v.phase === "reconnecting") {
      this.watch ??= new Watch();
      this.watch.setCodec("screen", v.peer_screen);
      this.watch.setCodec("camera", v.peer_camera);
      if (v.path !== was.path && (v.path === "relay" || v.path === "direct"))
        for (const sh of Object.values(this.shares)) sh?.setRelay(v.path === "relay");
    }
  }

  /** Starts or stops sharing our screen (a display or a window) or camera. */
  async toggle(kind: VideoKind) {
    const on = this.shares[kind];
    if (on) {
      on.stop();
      this.stopped(kind);
      return;
    }
    if (this.starting[kind] || (this.call.phase !== "active" && this.call.phase !== "reconnecting")) return;
    this.starting[kind] = true;
    this.videoError = null;
    try {
      // Nothing awaited before the picker opens: it needs the click.
      const sh = await startShare(kind, {
        quality: voice.settings.screen_quality ?? "1080p60",
        relay: this.call.path === "relay",
        os: voice.os,
        onEnded: () => this.stopped(kind),
        onError: (text) => {
          this.videoError = text;
          this.stopped(kind);
        },
      });
      if (!sh) return;
      // The call may have ended while the picker was open.
      if ((this.call.phase as CallPhase) === "idle") {
        sh.stop();
        return;
      }
      this.shares[kind] = sh;
      this.video[kind] = true;
      if (kind === "camera") this.cameraStream = sh.stream;
    } catch (e) {
      this.videoError = e instanceof ShareError ? e.message : errText(e);
    } finally {
      this.starting[kind] = false;
    }
  }

  private stopped(kind: VideoKind) {
    delete this.shares[kind];
    this.video[kind] = false;
    if (kind === "camera") this.cameraStream = null;
  }

  private stopVideo() {
    for (const kind of ["screen", "camera"] as const) {
      this.shares[kind]?.stop();
      this.stopped(kind);
    }
    this.watch?.stop();
    this.watch = null;
    this.videoError = null;
  }

  private changed(now: CallPhase) {
    this.tone?.stop();
    this.tone = now === "incoming" ? ring() : now === "outgoing" ? ringback() : null;
    if (now !== "idle") {
      this.ended = null;
      clearTimeout(this.endedTimer);
    }
    // Quality and which computer this is, ready before a share button is pressed.
    if (now === "active") loadVoice().catch(() => {});
    if (now === "active" && !this.audio) {
      this.micError = null;
      this.audio = startCallAudio((text) => (this.micError = text)).catch((e) => {
        this.micError = errText(e);
        return null;
      });
      // Hung up while the sound was still starting.
      this.audio.then((a) => {
        if (this.call.phase === "idle") a?.stop();
      });
    }
    if (now === "idle") {
      this.audio?.then((a) => a?.stop());
      this.audio = null;
      this.micError = null;
      this.pttProblem = false;
      this.stopVideo();
    }
  }

  /** Why `c` can't be called right now, or null if it can. */
  cantCall(c: ContactView): string | null {
    if (c.state === "offline") return `${c.name} is offline`;
    if (this.needsUpdate[c.key]) return `${c.name} needs to update YaKluu`;
    if (this.call.phase !== "idle") return "You're already in a call.";
    return null;
  }

  async start(contact: string) {
    try {
      await api.callStart(contact);
    } catch (e) {
      if (errText(e).includes("needs to update")) this.needsUpdate[contact] = true;
      throw e;
    }
  }

  /** The call with `contact`, if there is one. */
  with(contact: string): CallView | null {
    return this.call.phase !== "idle" && this.call.peer === contact ? this.call : null;
  }
}

export const calls = new CallState();
