// What NyX adds to its own world of a Chrome page before `page.js`: the way
// it sends word, and what a view needs to know that a picture does not tell.
// The page's scripts see none of it.
const nyxTells = globalThis.__nyxTells;
delete globalThis.__nyxTells;
const nyxSays = (what) => nyxTells(JSON.stringify(what));
globalThis.webkit = { messageHandlers: { nyx: { postMessage: (text) => nyxSays({ told: String(text) }) } } };

{
  const WEB = new Set(['http:', 'https:', 'about:', 'blob:', 'data:', 'javascript:']);
  const under = (e) => e.composedPath?.()[0] ?? e.target;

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

  // The pointer's shape.
  let shape = 'auto';
  addEventListener('mousemove', (e) => {
    const on = under(e);
    if (!(on instanceof Element)) return;
    let now = getComputedStyle(on).cursor.split(',').pop().trim();
    if (now === 'auto') {
      const field = on instanceof HTMLTextAreaElement || on.isContentEditable
        || (on instanceof HTMLInputElement && !/^(button|submit|reset|checkbox|radio|file|image|range|color)$/.test(on.type));
      const text = document.caretRangeFromPoint?.(e.clientX, e.clientY);
      const onText = text?.startContainer.nodeType === 3 && on.contains(text.startContainer);
      now = on.closest('a[href]') ? 'pointer' : field || onText ? 'text' : 'default';
    }
    if (now !== shape) nyxSays({ shape: (shape = now) });
  }, { capture: true, passive: true });

  // Where text goes, for the window of an input method.
  const caret = () => {
    let on = document.activeElement;
    while (on?.shadowRoot?.activeElement) on = on.shadowRoot.activeElement;
    if (!on || on === document.body) return;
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
      name: (o.label || o.text).slice(0, 200),
      off: o.disabled || Boolean(o.parentElement?.disabled) || o.hidden,
      group: o.parentElement instanceof HTMLOptGroupElement ? o.parentElement.label.slice(0, 200) : '',
    }));
    nyxSays({ list: { at: [box.left, box.bottom], rows, on: select.selectedIndex } });
  }, true);

  const editable = (on) => on instanceof HTMLTextAreaElement || on?.isContentEditable
    || (on instanceof HTMLInputElement && typeof on.selectionStart === 'number');
  const focus = () => {
    let d = document;
    let on = d.activeElement;
    for (;;) {
      if (on?.shadowRoot?.activeElement) on = on.shadowRoot.activeElement;
      else if (on?.contentDocument?.activeElement) { d = on.contentDocument; on = d.activeElement; }
      else return [d, on];
    }
  };
  // The page's own part of copy, cut and paste goes first, as ever.
  const offer = (kind, on, d, text) => {
    const data = new DataTransfer();
    if (text !== undefined) data.setData('text/plain', text);
    const event = new ClipboardEvent(kind, { clipboardData: data, bubbles: true, cancelable: true, composed: true });
    const goes = (on || d.body || d).dispatchEvent(event);
    return [goes, data.getData('text/plain')];
  };
  globalThis.__nyxView = Object.freeze({
    choose: (n) => {
      const select = list;
      list = null;
      if (!select?.isConnected || n < 0 || select.selectedIndex === n) return '';
      select.selectedIndex = n;
      select.dispatchEvent(new Event('input', { bubbles: true, composed: true }));
      select.dispatchEvent(new Event('change', { bubbles: true }));
      return '';
    },
    // What goes to the clipboard: nothing for what a password field has.
    copy: (cut) => {
      const [d, on] = focus();
      if (on instanceof HTMLInputElement && on.type === 'password') return '';
      const [goes, own] = offer(cut ? 'cut' : 'copy', on, d);
      if (!goes) return own;
      const field = on instanceof HTMLTextAreaElement || (on instanceof HTMLInputElement && typeof on.selectionStart === 'number');
      const text = field ? on.value.slice(on.selectionStart, on.selectionEnd) : d.getSelection().toString();
      if (cut && text && editable(on)) d.execCommand('delete');
      return text;
    },
    // Whether `text` is still to be put in.
    paste: (text) => {
      const [d, on] = focus();
      return offer('paste', on, d, text)[0] && editable(on) ? 'yes' : '';
    },
    find: (text, back) => String(find(text, false, back, true, false, true, false)),
  });
}
