import type { MenuItem as MenuItemData } from "../../data/menus";
import { formatShortcutForPlatform } from "../../utils/platformShortcuts";

export default function MenuItem({
  label,
  shortcut,
  disabled,
  onClick,
  submenu,
  testId,
  title,
  disabledReason,
}: MenuItemData) {
  // TASK-347: a disabled item with a reason shows it at the trailing
  // edge (visible without hovering) and references it via
  // aria-describedby; `title` carries the full sentence.
  const showReason = Boolean(disabled && disabledReason);
  const reasonId = showReason && testId ? `${testId}-reason` : undefined;
  return (
    <button
      type="button"
      className="menu-item"
      role="menuitem"
      disabled={disabled}
      onClick={onClick}
      data-testid={testId}
      title={
        title ??
        (shortcut ? `${label} (${formatShortcutForPlatform(shortcut)})` : label)
      }
      aria-describedby={reasonId}
    >
      <span>{label}</span>
      <span className="menu-item-shortcut" id={reasonId}>
        {submenu
          ? "›"
          : showReason
            ? disabledReason
            : shortcut
              ? formatShortcutForPlatform(shortcut)
              : shortcut}
      </span>
    </button>
  );
}
