// Safari and WKWebView (Tauri on macOS) leave buttons, links, checkboxes and
// selects out of the Tab order unless the user has turned on "Keyboard
// navigation" in System Settings. An explicit tabindex="0" puts them back,
// which the keyboard-only requirement needs. Other engines are unaffected.

const SELECTOR = 'button, a[href], select, summary, input[type="checkbox"], input[type="radio"]';

function fix(root: ParentNode) {
  for (const el of root.querySelectorAll<HTMLElement>(`:is(${SELECTOR}):not([tabindex])`)) {
    el.setAttribute('tabindex', '0');
  }
}

export function keepControlsTabbable(root: HTMLElement = document.body) {
  fix(root);
  new MutationObserver((records) => {
    for (const r of records) {
      for (const node of r.addedNodes) {
        if (!(node instanceof HTMLElement)) continue;
        if (node.matches(SELECTOR) && !node.hasAttribute('tabindex')) node.setAttribute('tabindex', '0');
        fix(node);
      }
    }
  }).observe(root, { childList: true, subtree: true });
}
