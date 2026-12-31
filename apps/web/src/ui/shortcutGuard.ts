const OPEN_LAYER = 'dialog[open], [role="dialog"][aria-modal="true"]';

/** Report whether a shortcut should be ignored: key already handled or repeating, or a modal open. */
export function shortcutBlocked(event: KeyboardEvent): boolean {
  return event.defaultPrevented || event.repeat || document.querySelector(OPEN_LAYER) !== null;
}
