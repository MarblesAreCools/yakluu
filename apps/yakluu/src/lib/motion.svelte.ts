// Every animation in the app goes through `d()`, so reduced motion turns them all off.
const mq =
  typeof matchMedia === "function" ? matchMedia("(prefers-reduced-motion: reduce)") : null;

export const motion = $state({ reduced: mq?.matches ?? false });
mq?.addEventListener("change", (e) => (motion.reduced = e.matches));

/** A duration in ms, or 0 when the user prefers reduced motion. */
export const d = (ms: number) => (motion.reduced ? 0 : ms);
