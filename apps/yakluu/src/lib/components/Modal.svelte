<script lang="ts">
  import Icon from "./Icon.svelte";
  import type { Snippet } from "svelte";
  import { onMount } from "svelte";
  import { fade, scale } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import { d } from "../motion.svelte";

  let { title, onclose, width = 560, children }: { title: string; onclose: () => void; width?: number; children: Snippet } = $props();
  const id = `dlg-${Math.random().toString(36).slice(2)}`;
  let box: HTMLDivElement | undefined = $state();

  const FOCUSABLE = 'input:not([hidden]):not([disabled]), textarea, select:not([disabled]), button:not([disabled]), [href], [tabindex]:not([tabindex="-1"])';
  const focusables = () =>
    [...(box?.querySelectorAll<HTMLElement>(FOCUSABLE) ?? [])].filter((el) => el.offsetParent !== null);

  onMount(() => {
    const opener = document.activeElement as HTMLElement | null;
    const el = box!;
    // Start in the first text field, or else the first button.
    const first = box?.querySelector<HTMLElement>("input:not([type=file]):not([hidden]), textarea") ?? focusables()[0];
    first?.focus();
    return () => {
      // Hand focus back to whatever opened the dialog, if it's still there and nothing
      // else (say, a game that just began) took it.
      const now = document.activeElement;
      if (opener && document.contains(opener) && (!now || now === document.body || el.contains(now))) opener.focus();
    };
  });

  function keydown(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.preventDefault();
      onclose();
    } else if (e.key === "Tab") {
      // Keep keyboard focus inside the dialog.
      const els = focusables();
      if (!els.length) return;
      const i = els.indexOf(document.activeElement as HTMLElement);
      const next = e.shiftKey ? (i <= 0 ? els.length - 1 : i - 1) : (i === -1 || i === els.length - 1 ? 0 : i + 1);
      e.preventDefault();
      els[next].focus();
    }
  }
</script>

<svelte:window onkeydown={keydown} />

<div class="scrim" transition:fade={{ duration: d(160) }} onclick={(e) => e.target === e.currentTarget && onclose()} role="presentation">
  <div class="modal" bind:this={box} role="dialog" aria-modal="true" aria-labelledby={id} style:width="{width}px"
    transition:scale={{ start: 0.96, duration: d(180), easing: cubicOut }}>
    <button class="close" aria-label="Close" onclick={onclose}><Icon name="close" size={16} /></button>
    <h2 {id}>{title}</h2>
    {@render children()}
  </div>
</div>

<style>
  .scrim { position: fixed; inset: 0; background: rgba(5, 6, 9, 0.62); display: grid; grid-template-columns: minmax(0, 1fr); place-items: center; z-index: 20; padding: var(--top) 16px var(--bottom);
    --top: max(16px, env(safe-area-inset-top, 0px)); --bottom: max(16px, env(safe-area-inset-bottom, 0px));
    backdrop-filter: blur(2px); }
  .modal { position: relative; max-width: 100%; max-height: calc(100vh - var(--top) - var(--bottom)); overflow: auto; background: var(--panel);
    border: 1px solid var(--line); border-radius: 14px; padding: 22px; box-shadow: 0 20px 60px rgba(0, 0, 0, 0.45); }
  h2 { margin: 0 34px 6px 0; font-size: 20px; }
  .close { position: absolute; top: 14px; right: 14px; width: 28px; height: 28px; border-radius: 8px; border: 0; background: transparent;
    color: var(--muted); transition: background-color 120ms ease, color 120ms ease, transform 160ms ease; }
  .close:hover { background: var(--panel2); color: var(--text); transform: rotate(90deg); }
</style>
