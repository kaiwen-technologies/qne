/** Chromium counts a click or key press as recent for 5 s; a little more, to be sure. */
const RECENT_MS = 5200;

// The last two come from scripts that the host runs here, which count as input of the user as well.
const IN_SHELL = [
  "pointerdown",
  "pointerup",
  "mousedown",
  "touchend",
  "keydown",
  "qne:leave",
  "qne:overload",
];
let inShell = Number.NEGATIVE_INFINITY;
for (const type of IN_SHELL) {
  window.addEventListener(type, () => (inShell = performance.now()), true);
}

/**
 * Whether the user has just clicked or typed in the open module. Chromium tells the shell of input
 * in a frame inside it, so a module cannot make this up. It does not tell where the input was, so
 * the answer is no as long as input in the shell itself could be the reason.
 */
export function actedInModule(): boolean {
  return navigator.userActivation.isActive && performance.now() - inShell > RECENT_MS;
}
