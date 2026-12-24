/**
 * TASK-365 — platform-correct modifier labels for shortcut display.
 *
 * The catalogs (`data/menus.ts`, `commands/editorCommands.ts`, the
 * palette list in `useAppCommandPalette`) store shortcuts in one
 * canonical display form using `Ctrl` (e.g. "Ctrl+Shift+Z"). The
 * keyboard handler (`useKeyboardShortcuts`) accepts Ctrl *or* Cmd
 * (meta) on every platform, so only the visible label changes:
 * macOS shows `Cmd`, Linux/Windows show `Ctrl`. Every surface that
 * renders a shortcut string projects it through
 * `formatShortcutForPlatform` instead of hard-coding a modifier —
 * the menubar palette button used to hard-code "Cmd+K" on Linux
 * while its own title said "Ctrl+K".
 */

export function isMacPlatform(): boolean {
  if (typeof navigator === "undefined") return false;
  const uaData = (
    navigator as Navigator & {
      userAgentData?: { platform?: string };
    }
  ).userAgentData?.platform;
  const platform = uaData || navigator.platform || "";
  if (/mac/i.test(platform)) return true;
  return /macintosh|mac os x/i.test(navigator.userAgent || "");
}

/** Visible primary-modifier label: "Cmd" on macOS, "Ctrl" elsewhere. */
export function primaryModifierLabel(): "Cmd" | "Ctrl" {
  return isMacPlatform() ? "Cmd" : "Ctrl";
}

/**
 * Project a canonical shortcut display string ("Ctrl+Shift+Z", or
 * alternates joined with " / ") onto the current platform. On
 * Linux/Windows this is the identity; on macOS each `Ctrl` token
 * becomes `Cmd`. Bare keys (F6, Del, ?, Shift+F8) pass through.
 */
export function formatShortcutForPlatform(shortcut: string): string {
  if (!isMacPlatform()) return shortcut;
  return shortcut
    .split(" / ")
    .map((part) =>
      part
        .split("+")
        .map((token) => (token.trim() === "Ctrl" ? "Cmd" : token))
        .join("+"),
    )
    .join(" / ");
}

/** Platform-projected shortcut split into individual kbd tokens. */
export function splitShortcutForPlatform(shortcut: string): string[] {
  return formatShortcutForPlatform(shortcut).split("+");
}
