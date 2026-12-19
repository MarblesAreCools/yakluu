// "Check for updates" state, kept for as long as the app runs so closing and
// reopening Settings mid-download shows the download (and can't start another).
import { api, errText } from "./api";

/** The computer found a release whose files are still being built. */
export const PREPARING = "An update is being prepared. Try again in a few minutes.";

export type Step = "idle" | "checking" | "latest" | "ready" | "installing" | "checkFailed" | "installFailed" | "preparing";

export const upd = $state({ step: "idle" as Step, next: "", pct: 0 });

let listening = false;

/** Starts following download progress (once), and notices an install already running. */
export async function follow() {
  if (!listening) {
    listening = true;
    await api.onUpdateProgress(({ done, total }) => {
      upd.pct = total ? Math.min(100, Math.floor((done * 100) / total)) : 0;
    });
  }
  if (upd.step !== "installing" && (await api.updateInstalling().catch(() => false))) upd.step = "installing";
}

export async function check() {
  if (upd.step === "checking" || upd.step === "installing") return;
  upd.step = "checking";
  try {
    const v = await api.checkUpdate();
    if (v) {
      upd.next = v;
      upd.step = "ready";
    } else upd.step = "latest";
  } catch (e) {
    upd.step = errText(e) === PREPARING ? "preparing" : "checkFailed";
  }
}

export async function install() {
  if (upd.step === "installing") return;
  upd.step = "installing";
  upd.pct = 0;
  try {
    await api.installUpdate(); // The app restarts when it's done.
  } catch {
    upd.step = "installFailed";
  }
}
