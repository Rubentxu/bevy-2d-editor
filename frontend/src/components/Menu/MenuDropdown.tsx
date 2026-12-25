import {
  Children,
  useEffect,
  useLayoutEffect,
  useRef,
  useCallback,
  type KeyboardEvent,
} from "react";
import { createPortal } from "react-dom";
import type { MenuDropdownProps } from "../../data/menus";
import MenuItem from "./MenuItem";
import MenuSeparator from "./MenuSeparator";

export default function MenuDropdown({
  label,
  items,
  children,
  open,
  onOpen,
  onClose,
  testId,
  anchorRect,
  anyMenuOpen,
  openCause,
  onNavigateMenu,
  unavailable,
  unavailableReason,
  onUnavailableAttempt,
}: MenuDropdownProps) {
  const rootRef = useRef<HTMLDivElement>(null);
  /** Ref to the portaled dropdown container so focus queries work correctly. */
  const portalRef = useRef<HTMLDivElement | null>(null);
  // TASK-443: there is deliberately no hover timer. Hover/click
  // arbitration is synchronous and single-owner: hover only switches
  // an already-open bar to the hovered menu (immediately), click and
  // keyboard open/close. No timer can outlive a close, fire after an
  // activation, or compete with a click (the TASK-118 reopen class).

  /**
   * Move focus into the dropdown when it opens so keyboard navigation starts
   * on the first item rather than staying on the trigger button.
   * TASK-443: layout effect, not requestAnimationFrame — by layout time
   * the portal is mounted, so focus lands in the same commit and a
   * rapid next keypress (e.g. ArrowRight again) cannot be dispatched
   * to a body that has already lost the previous item's focus.
   */
  useLayoutEffect(() => {
    if (!open) return;
    // TASK-443: a hover switch never steals keyboard focus — the mouse
    // user may be hovering across the bar while their focus legitimately
    // sits elsewhere (editor, inspector). The one exception: switching
    // unmounts the previously focused item, which drops focus on
    // <body>; re-place it on this trigger so the menubar position is
    // not lost. Only click/keyboard openings place focus on an item
    // (first, or last for ArrowUp).
    if (openCause === "hover") {
      if (document.activeElement === document.body) {
        rootRef.current
          ?.querySelector<HTMLButtonElement>(".menu-trigger")
          ?.focus();
      }
      return;
    }
    // TASK-118: an opening can land after a modal dialog opened
    // (e.g. Export); never steal its focus. Same guard as the
    // focus-restore backstop in useDialogKeyboard.
    if (document.querySelector('[role="dialog"][aria-modal="true"]')) {
      return;
    }
    const focusableItems = focusItems();
    if (focusableItems.length > 0) {
      focusableItems[
        openCause === "keyboard-last" ? focusableItems.length - 1 : 0
      ].focus();
    } else {
      // TASK-443: a menu whose items are all disabled (e.g. Edit on a
      // fresh scene) has nothing to focus — land on its own trigger
      // instead of dropping focus on <body> when the previous menu's
      // focused item unmounts, so ArrowLeft/Right keep switching.
      rootRef.current
        ?.querySelector<HTMLButtonElement>(".menu-trigger")
        ?.focus();
    }
  }, [open, openCause]);

  /**
   * Outside-click: close when the user clicks anything outside the portaled
   * dropdown AND outside the trigger button. We guard on the trigger element
   * explicitly because the portal renders to document.body, so it is not a
   * descendant of the .menu element in DOM terms.
   */
  useEffect(() => {
    if (!open) return;

    const handlePointerDown = (event: MouseEvent) => {
      // Ignore clicks on any menu trigger button (not just this menu's trigger),
      // so clicking a different menu's trigger opens that menu instead of closing this one.
      if ((event.target as Element)?.closest(".menu-trigger")) return;
      // Clicking inside the portaled dropdown must NOT close the menu.
      if (portalRef.current?.contains(event.target as Node)) return;
      // Any other click outside the menu root closes the menu.
      if (!rootRef.current?.contains(event.target as Node)) onClose();
    };
    const handleEscape = (event: globalThis.KeyboardEvent) => {
      if (event.key === "Escape") {
        onClose();
        // Return focus to the trigger (TASK-42): dropping it on
        // <body> forced keyboard users to restart tabbing from the top.
        rootRef.current
          ?.querySelector<HTMLButtonElement>(".menu-trigger")
          ?.focus();
      }
    };

    document.addEventListener("mousedown", handlePointerDown);
    document.addEventListener("keydown", handleEscape);
    return () => {
      document.removeEventListener("mousedown", handlePointerDown);
      document.removeEventListener("keydown", handleEscape);
    };
  }, [open, onClose]);

  /**
   * Query all keyboard-navigable menu items from the portaled dropdown.
   * Uses the stable data-testid on the portal target rather than DOM hierarchy.
   */
  const focusItems = useCallback((): HTMLButtonElement[] => {
    const portaledDropdown =
      typeof document !== "undefined"
        ? document.body.querySelector<HTMLDivElement>(
            '[data-testid="menu-dropdown"]',
          )
        : null;
    const container =
      portaledDropdown ??
      rootRef.current?.querySelector<HTMLDivElement>(".menu-dropdown");
    if (!container) return [];
    return Array.from(
      container.querySelectorAll<HTMLButtonElement>(
        '[role="menuitem"]:not(:disabled)',
      ) ?? [],
    );
  }, []);

  const handleKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    // TASK-443: ArrowLeft/Right switch between open menus (APG
    // menubar pattern) and land focus on the next menu's first item
    // via the keyboard-cause focus effect.
    if (open && (event.key === "ArrowRight" || event.key === "ArrowLeft")) {
      event.preventDefault();
      onNavigateMenu?.(event.key === "ArrowRight" ? 1 : -1);
      return;
    }
    if (
      !open ||
      !["ArrowDown", "ArrowUp", "Home", "End", "Enter", " "].includes(event.key)
    ) {
      return;
    }
    event.preventDefault();

    const focusable = focusItems();
    if (focusable.length === 0) return;

    const activeIndex = focusable.indexOf(
      document.activeElement as HTMLButtonElement,
    );

    switch (event.key) {
      case "ArrowDown":
        focusable[(activeIndex + 1) % focusable.length]?.focus();
        break;
      case "ArrowUp":
        focusable[
          (activeIndex - 1 + focusable.length) % focusable.length
        ]?.focus();
        break;
      case "Home":
        focusable[0]?.focus();
        break;
      case "End":
        focusable[focusable.length - 1]?.focus();
        break;
      case "Enter":
      case " ":
        // Activate the focused item (click triggers onClick which closes the menu).
        (document.activeElement as HTMLButtonElement | null)?.click();
        break;
    }
  };

  // TASK-443: hover switches only when the bar is already open, and
  // does so immediately in the event — no delay, no timer. From the
  // closed state hover is inert: opening is explicit (click/keyboard),
  // so a stray hover can neither open a menu nor steal focus.
  const handleMouseEnter = () => {
    if (!open && anyMenuOpen && !unavailable) onOpen("hover");
  };

  /** Move DOM focus to the adjacent menu trigger (closed-state
   * ArrowLeft/Right follows the APG menubar pattern without opening). */
  const focusAdjacentTrigger = (direction: 1 | -1) => {
    const bar = rootRef.current?.closest(".menubar");
    if (!bar) return;
    const triggers = Array.from(
      bar.querySelectorAll<HTMLButtonElement>(".menu-trigger"),
    );
    const current = triggers.findIndex((t) => t === document.activeElement);
    if (current < 0 || triggers.length === 0) return;
    const next =
      triggers[(current + direction + triggers.length) % triggers.length];
    next?.focus();
  };

  const handleTriggerKeyDown = (event: KeyboardEvent<HTMLButtonElement>) => {
    if (event.key === "ArrowRight" || event.key === "ArrowLeft") {
      const direction = event.key === "ArrowRight" ? 1 : -1;
      event.preventDefault();
      // Root keydown also handles ArrowLeft/Right while open; stop
      // here so one keypress switches exactly one menu.
      event.stopPropagation();
      // Focus-only when closed (allowed even while unavailable: moving
      // focus loses nothing); menu switch when open.
      if (open) onNavigateMenu?.(direction);
      else focusAdjacentTrigger(direction);
      return;
    }
    if (unavailable) {
      if (["ArrowDown", "ArrowUp", "Enter", " "].includes(event.key)) {
        event.preventDefault();
        onUnavailableAttempt?.();
      }
      return;
    }
    if (!open && event.key === "ArrowDown") {
      event.preventDefault();
      onOpen("keyboard");
    } else if (!open && event.key === "ArrowUp") {
      event.preventDefault();
      onOpen("keyboard-last");
    }
  };

  const handleTriggerClick = () => {
    if (unavailable) {
      onUnavailableAttempt?.();
      return;
    }
    if (open) onClose();
    else onOpen("click");
  };

  const renderChildren = children
    ? Children.map(children, (child) => child)
    : items?.map((item, index) =>
        item.separator ? (
          <MenuSeparator key={`separator-${index}`} />
        ) : (
          <div className="menu-item-container" key={item.label}>
            <MenuItem
              {...item}
              onClick={
                item.submenu
                  ? undefined
                  : () => {
                      item.onClick?.();
                      onClose();
                    }
              }
            />
            {item.submenu && (
              <div
                className="menu-submenu"
                role="menu"
                aria-label={`${item.label} submenu`}
              >
                {item.submenu.map((subItem) => (
                  <MenuItem
                    key={subItem.label}
                    {...subItem}
                    onClick={() => {
                      subItem.onClick?.();
                      onClose();
                    }}
                  />
                ))}
              </div>
            )}
          </div>
        ),
      );

  const trigger = (
    <button
      type="button"
      className="menu-trigger"
      aria-haspopup="menu"
      aria-expanded={open}
      aria-disabled={unavailable || undefined}
      title={
        unavailable
          ? (unavailableReason ?? "Engine is still starting")
          : undefined
      }
      onClick={handleTriggerClick}
      onKeyDown={handleTriggerKeyDown}
    >
      {label}
    </button>
  );

  /**
   * Compute fixed positioning from anchorRect when provided.
   * Falls back to null so the CSS absolute positioning is used when no anchor
   * is passed (e.g. during initial render or server-side).
   */
  const dropdownStyle = anchorRect
    ? {
        position: "fixed" as const,
        top: anchorRect.bottom + 1,
        left: anchorRect.left,
        minWidth: anchorRect.width,
      }
    : undefined;

  const dropdownContent = open ? (
    <div
      ref={portalRef}
      className="menu-dropdown"
      role="menu"
      aria-label={`${label} menu`}
      data-testid="menu-dropdown"
      style={dropdownStyle}
    >
      {renderChildren}
    </div>
  ) : null;

  /**
   * Render the dropdown via createPortal to document.body so it escapes the
   * menubar stacking context (--z-sticky: 200). Keyboard navigation (focus
   * trap, ArrowUp/Down, Home/End, Escape) and outside-click close are
   * preserved — both are wired via document-level event listeners.
   */
  return (
    <div
      ref={rootRef}
      className={`menu${open ? " open" : ""}`}
      data-testid={testId}
      data-menu={label.toLowerCase()}
      onMouseEnter={handleMouseEnter}
      onKeyDown={handleKeyDown}
    >
      {trigger}
      {open &&
        typeof document !== "undefined" &&
        createPortal(dropdownContent, document.body)}
    </div>
  );
}
