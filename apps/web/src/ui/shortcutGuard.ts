const OPEN_LAYER = 'dialog[open], [role="dialog"][aria-modal="true"]';

export function shortcutBlocked(event: KeyboardEvent): boolean {
  return event.defaultPrevented || event.repeat || document.querySelector(OPEN_LAYER) !== null;
}
