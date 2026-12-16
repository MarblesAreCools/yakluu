// Push-to-talk keys as the page sees them, and how to show them.

/** The page's name for a pressed key or mouse button, or null if it can't be push-to-talk. */
export function keyFromEvent(e: KeyboardEvent | MouseEvent): string | null {
  if (e instanceof KeyboardEvent) return e.code || null;
  switch (e.button) {
    case 1:
      return "MouseMiddle";
    case 3:
      return "MouseBack";
    case 4:
      return "MouseForward";
    default:
      return null; // Left and right clicks stay clicks.
  }
}

const NAMES: Record<string, string> = {
  MouseBack: "Mouse back button",
  MouseForward: "Mouse forward button",
  MouseMiddle: "Middle mouse button",
  Backquote: "`",
  Minus: "-",
  Equal: "=",
  BracketLeft: "[",
  BracketRight: "]",
  Backslash: "\\",
  Semicolon: ";",
  Quote: "'",
  Comma: ",",
  Period: ".",
  Slash: "/",
  ArrowUp: "↑",
  ArrowDown: "↓",
  ArrowLeft: "←",
  ArrowRight: "→",
  PageUp: "Page Up",
  PageDown: "Page Down",
};

export function keyLabel(code: string, os: string): string {
  if (NAMES[code]) return NAMES[code];
  let m = /^Key([A-Z])$/.exec(code) ?? /^Digit(\d)$/.exec(code);
  if (m) return m[1];
  m = /^Numpad(.+)$/.exec(code);
  if (m) {
    const ops: Record<string, string> = { Add: "+", Subtract: "-", Multiply: "*", Divide: "/", Decimal: "." };
    return `Numpad ${ops[m[1]] ?? m[1]}`;
  }
  m = /^(Shift|Control|Alt|Meta)(Left|Right)$/.exec(code);
  if (m) {
    const mac = os === "macos";
    const name = { Shift: "Shift", Control: mac ? "Control" : "Ctrl", Alt: mac ? "Option" : "Alt", Meta: mac ? "⌘" : "Windows" }[m[1]];
    return `${m[2]} ${name}`;
  }
  return code;
}
