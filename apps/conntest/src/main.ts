import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

type PathKind = "direct" | "relay" | "mixed" | "unknown";
interface MyInfo { code: string; warning: string | null }
interface PairInfo { safety_number: string }
interface TestReport {
  path: PathKind; rtt_ms_median: number; upload_mbps: number; download_mbps: number; verdict: string;
}

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const show = (el: HTMLElement, on: boolean) => el.classList.toggle("hidden", !on);
const LABEL: Record<PathKind, string> = { direct: "DIRECT", relay: "RELAY", mixed: "MIXED", unknown: "…" };

function setBadge(el: HTMLElement, path: PathKind, big = false) {
  el.className = `badge ${path}${big ? " big" : ""}`;
  el.textContent = LABEL[path];
}

function message(err: unknown): string {
  return typeof err === "string" ? err : "Something went wrong. Try again.";
}

async function loadCode() {
  try {
    const info = await invoke<MyInfo>("get_my_code");
    $("my-code").textContent = info.code;
    if (info.warning) {
      $("warning").textContent = info.warning;
      show($("warning"), true);
    }
  } catch (e) {
    $("my-code").textContent = message(e);
  }
}

$("copy").addEventListener("click", async () => {
  await navigator.clipboard.writeText($("my-code").textContent ?? "");
  $("copied").textContent = "Copied";
  setTimeout(() => ($("copied").textContent = ""), 1500);
});

$("pair").addEventListener("click", async () => {
  const btn = $<HTMLButtonElement>("pair");
  btn.disabled = true;
  show($("pair-error"), false);
  try {
    const info = await invoke<PairInfo>("pair", { code: $<HTMLTextAreaElement>("their-code").value });
    $("safety-number").textContent = info.safety_number;
    show($("safety"), true);
    $<HTMLButtonElement>("start").disabled = false;
  } catch (e) {
    $("pair-error").textContent = message(e);
    show($("pair-error"), true);
    show($("safety"), false);
  } finally {
    btn.disabled = false;
  }
});

$("start").addEventListener("click", async () => {
  const btn = $<HTMLButtonElement>("start");
  btn.disabled = true;
  show($("running"), true);
  show($("test-error"), false);
  show($("result"), false);
  try {
    const r = await invoke<TestReport>("run_test");
    setBadge($("result-badge"), r.path, true);
    $("verdict").textContent = r.verdict;
    $("rtt").textContent = `${Math.round(r.rtt_ms_median)} ms`;
    $("up").textContent = `${r.upload_mbps.toFixed(1)} Mbps`;
    $("down").textContent = `${r.download_mbps.toFixed(1)} Mbps`;
    show($("result"), true);
  } catch (e) {
    $("test-error").textContent = message(e);
    show($("test-error"), true);
  } finally {
    show($("running"), false);
    btn.disabled = false;
  }
});

listen<PathKind>("path-changed", (ev) => {
  const el = $("live-path");
  setBadge(el, ev.payload);
  show(el, ev.payload !== "unknown");
});

loadCode();
