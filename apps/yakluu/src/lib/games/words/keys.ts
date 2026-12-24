/** The key, if it's meant for the game: not for the message box below it, a dialog or a shortcut. */
export function pressed(e: KeyboardEvent): string | null {
  const el = e.target as HTMLElement;
  if (e.defaultPrevented || e.ctrlKey || e.metaKey || e.altKey || el.closest("input, textarea, [contenteditable]")) return null;
  if (el !== document.body && !el.closest(".view")) return null;
  // On a button these press it.
  if ((e.key === "Enter" || e.key === " ") && el.closest("button")) return null;
  return e.key;
}

/** For buttons that type: a press doesn't take the focus, so Enter on a real keyboard is still Enter. */
export const stay = (e: MouseEvent) => e.preventDefault();
