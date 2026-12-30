/**
 * Takes the focus when an element appears, from a control that has gone. Use it
 * as `{@attach takeFocus}`.
 */
export function takeFocus(element: HTMLElement): void {
  element.focus();
}
