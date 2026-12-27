// What NyX adds to its own world of a Chrome page, before `page.js`, and of
// each frame in it, whatever its site: the way it sends word, and what a view
// needs to know that a picture does not tell. The page's scripts see none of
// it. Each frame knows of itself alone, and counts places from its own corner.
const nyxTells = globalThis.__nyxTells;
delete globalThis.__nyxTells;
globalThis.__nyxReal = true; // Clicks and keys come as real ones (see `page.js`).
const nyxSays = (what) => nyxTells(JSON.stringify(what));
globalThis.webkit = { messageHandlers: { nyx: { postMessage: (text) => nyxSays({ told: String(text) }) } } };

{
  const WEB = new Set(['http:', 'https:', 'about:', 'blob:', 'data:', 'javascript:']);
  // In parts of a letter no word can be sent.
  const short = (text) => String(text).slice(0, 200).toWellFormed();
  const isFrame = (on) => on instanceof HTMLIFrameElement || on instanceof HTMLFrameElement || on instanceof HTMLObjectElement;
  const under = (e) => e.composedPath?.()[0] ?? e.target;

  const isTyped = (on) => on instanceof HTMLInputElement && !/^(button|submit|reset|checkbox|radio|file|image|range|color)$/.test(on.type);
  // What has the keys in this frame, as deep as it can be seen.
  const focused = () => {
    let on = document.activeElement;
    while (on?.shadowRoot?.activeElement) on = on.shadowRoot.activeElement;
    return on;
  };

  // A link of another app, or to a file: Chrome is not to try it.
  const strays = (e) => {
    const link = e.composedPath?.().find((n) => n instanceof Element && (n.localName === 'a' || n.localName === 'area') && n.href);
    if (!link) return;
    let to;
    try {
      to = new URL(String(link.href.baseVal ?? link.href), document.baseURI);
    } catch {
      return;
    }
    if (WEB.has(to.protocol)) return;
    e.preventDefault();
    e.stopImmediatePropagation();
    nyxSays({ stray: to.href.slice(0, 2048) });
  };
  addEventListener('click', strays, true);
  addEventListener('auxclick', strays, true);

  // The pointer's shape, told when it is another one, or when another frame
  // told of one since.
  let shape = '';
  addEventListener('mousemove', (e) => {
    const on = under(e);
    if (!(on instanceof Element)) return;
    let now = getComputedStyle(on).cursor.split(',').pop().trim();
    if (now === 'auto') {
      const field = on instanceof HTMLTextAreaElement || on.isContentEditable || isTyped(on);
      const text = document.caretRangeFromPoint?.(e.clientX, e.clientY);
      const onText = text?.startContainer.nodeType === 3 && on.contains(text.startContainer);
      now = on.closest('a[href]') ? 'pointer' : field || onText ? 'text' : 'default';
    }
    if (now !== shape) nyxSays({ shape: (shape = now) });
  }, { capture: true, passive: true });

  // Where text goes, for the window of an input method.
  const caret = () => {
    const on = focused();
    if (!on || on === document.body || isFrame(on)) return;
    let box = on.getBoundingClientRect();
    if (on.isContentEditable) {
      const s = getSelection();
      const at = s.rangeCount ? s.getRangeAt(0).getBoundingClientRect() : null;
      if (at && at.height) box = at;
    }
    nyxSays({ caret: [box.left, box.top, box.width, box.height] });
  };
  addEventListener('focusin', caret, true);
  addEventListener('input', caret, true);

  // Chrome says nothing when a script gives the page another title, and some do so
  // all the time.
  if (window === top) {
    let soon = 0;
    const titled = () => {
      soon ||= setTimeout(() => {
        soon = 0;
        nyxSays({ titled: true });
      }, 200);
    };
    addEventListener('DOMContentLoaded', () => {
      if (document.head) new MutationObserver(titled).observe(document.head, { childList: true, characterData: true, subtree: true });
    });
  }

  // A list to choose from: Chrome would show it in a window nobody sees.
  let list = null;
  addEventListener('mousedown', (e) => {
    const on = under(e);
    const select = on instanceof Element ? on.closest('select') : null;
    if (!select || !e.isTrusted || e.button !== 0 || select.multiple || select.size > 1 || select.disabled) return;
    e.preventDefault();
    select.focus();
    list = select;
    const box = select.getBoundingClientRect();
    const rows = Array.from(select.options).slice(0, 2000).map((o) => ({
      name: short(o.label || o.text),
      off: o.disabled || Boolean(o.parentElement?.disabled) || o.hidden,
      group: o.parentElement instanceof HTMLOptGroupElement ? short(o.parentElement.label) : '',
    }));
    nyxSays({ list: { at: [box.left, box.bottom], rows, on: select.selectedIndex } });
  }, true);

  // Not every field tells where its selection is, such as one for a number.
  const editable = (on) => on instanceof HTMLTextAreaElement || isTyped(on) || Boolean(on?.isContentEditable);
  const selected = (on) => (on instanceof HTMLTextAreaElement || isTyped(on)) && typeof on.selectionStart === 'number'
    ? on.value.slice(on.selectionStart, on.selectionEnd) : getSelection().toString();
  // The page's own part of copy, cut and paste goes first, as ever.
  const offer = (kind, on, text) => {
    const data = new DataTransfer();
    if (text !== undefined) data.setData('text/plain', text);
    const event = new ClipboardEvent(kind, { clipboardData: data, bubbles: true, cancelable: true, composed: true });
    const goes = (on || document.body || document).dispatchEvent(event);
    return [goes, data.getData('text/plain')];
  };
  globalThis.__nyxView = Object.freeze({
    shapes: () => {
      shape = '';
    },
    choose: (n) => {
      const select = list;
      list = null;
      if (!select?.isConnected || n < 0 || select.selectedIndex === n) return '';
      select.selectedIndex = n;
      select.dispatchEvent(new Event('input', { bubbles: true, composed: true }));
      select.dispatchEvent(new Event('change', { bubbles: true }));
      return '';
    },
    // The frame in this one that has the keys, if one has.
    inner: () => {
      const on = focused();
      return isFrame(on) ? on : null;
    },
    // What goes to the clipboard, after a "+": nothing for what a password
    // field has.
    copy: (cut) => {
      const on = focused();
      if (isFrame(on)) return 'frame';
      if (on instanceof HTMLInputElement && on.type === 'password') return '+';
      const [goes, own] = offer(cut ? 'cut' : 'copy', on);
      if (!goes) return `+${own}`.toWellFormed();
      const text = selected(on);
      if (cut && text && editable(on)) document.execCommand('delete');
      return `+${text}`.toWellFormed();
    },
    // Put in here and at once: later something else might have the keys.
    paste: (text) => {
      if (isFrame(focused())) return 'frame';
      const goes = offer('paste', focused(), text)[0];
      if (goes && editable(focused())) document.execCommand('insertText', false, text);
      return '';
    },
    find: (text, back) => String(find(text, false, back, true, false, true, false)),
  });
}
