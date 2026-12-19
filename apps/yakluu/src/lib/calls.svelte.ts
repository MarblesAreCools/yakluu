// The one call (or none), its sounds, and each chat's call lines.
import { api, errText } from "./api";
import { isWeb } from "./transport";
import type { CallLineView, CallOutcome, CallPhase, CallView, ContactView, UiEvent } from "./types";
import { startCallAudio, type CallAudio } from "./voice/call";
import { ring, ringback, unlockAudio, type Tone } from "./voice/tones";

const ENDED_MS = 4000;

export const IDLE_CALL: CallView = {
  phase: "idle", peer: null, started_at: null, muted: false, deafened: false,
  peer_muted: false, peer_deafened: false, peer_talking: false, path: "unknown",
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
      default:
        return false;
    }
  }

  private set(v: CallView) {
    const was = this.call.phase;
    this.call = v;
    if (v.phase !== was) this.changed(v.phase);
  }

  private changed(now: CallPhase) {
    this.tone?.stop();
    this.tone = now === "incoming" ? ring() : now === "outgoing" ? ringback() : null;
    if (now !== "idle") {
      this.ended = null;
      clearTimeout(this.endedTimer);
    }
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
