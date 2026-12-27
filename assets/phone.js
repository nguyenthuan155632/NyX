// What the person does in a page from a phone, which shows them a picture of it:
// they tap a place, scroll, and type into what has the keys. `page.js`, which
// comes right after this, takes it with what it needs of it, and does the acting
// as for an agent. But this is the person: nobody is asked, a password field
// takes what they type, and what an agent was told of the page stays as it is.
globalThis.__nyxPhone = (page) => {
  'use strict';
  const {
    real, handed, atEnd, send, command, numbers, byNumber, tellings, described, tellOne, landing, click, describeKey, pressKey, hit, kindOf, parentOf,
    shownPart, styleOf, focused, isPage, isFrame, isEditor, takesText, isConnected, carets, putCaret, keepCaret, keyFor, madeKey, root,
  } = page;

  // No number of an agent's. Rust says "it" for it (see `pagescript/phone.rs`).
  const LENT = -1;
  // Does `step` with a number for `el`. The element has it no longer than that,
  // and is told of as before then: an agent that never heard of a change is not
  // to be taken for one that did.
  const lent = (el, step) => {
    const [told, had] = [tellings.get(el), numbers.has(el)];
    const end = () => {
      if (!had) {
        numbers.delete(el);
        byNumber.delete(LENT);
      }
      if (told) tellings.set(el, told);
      else tellings.delete(el);
      described.delete(el);
    };
    return atEnd(() => {
      tellings.delete(el);
      if (!had) {
        numbers.set(el, LENT);
        byNumber.set(LENT, new WeakRef(el));
      }
      tellOne(el);
      return step(numbers.get(el));
    }, end);
  };

  // `x`, `y`: parts of what shows of the page, from 0 to 1.
  const tap = (x, y) => {
    const part = shownPart();
    const [left, top] = [Math.min(x * part.width, part.width - 1), Math.min(y * part.height, part.height - 1)];
    const at = hit(part.left + left, part.top + top);
    if (!at) throw new Error('there is nothing at that place');
    if (at.far) throw new Error('that is a page of another site inside this one, which NyX cannot reach');
    let owner = at.el;
    while (owner && !kindOf(owner)) owner = parentOf(owner);
    owner ??= at.el;
    const was = focused();
    const done = () => {
      // A field that WebKit gave the keys to has its caret at the start.
      const now = focused();
      if (real || now === was || !takesText(now)) return;
      carets.delete(now);
      putCaret(now);
    };
    return atEnd(() => lent(owner, (id) => {
      landing(owner, at.el);
      return click(id, left, top);
    }), done);
  };

  // `dx`, `dy`: parts of what shows. What is in the middle scrolls, as far as
  // it goes that way, else what it is in.
  const scroll = (dx, dy) => {
    const part = shownPart();
    const by = { left: dx * part.width, top: dy * part.height, behavior: 'instant' };
    const room = (now, size, view) => (from) => (from < 0 ? now > 0 : from > 0 && now < size - view - 1);
    const can = (el) => {
      const style = styleOf(el);
      const goes = (way) => /auto|scroll/.test(way);
      return (goes(style.overflowX) && room(el.scrollLeft, el.scrollWidth, el.clientWidth)(dx))
        || (goes(style.overflowY) && room(el.scrollTop, el.scrollHeight, el.clientHeight)(dy));
    };
    let el = hit(part.left + part.width / 2, part.top + part.height / 2)?.el;
    while (el && (isPage(el) || !can(el))) el = parentOf(el);
    (el ?? document.scrollingElement ?? root(document)).scrollBy(by);
    return { done: true };
  };

  // Puts `text` in at the caret of what has the keys.
  const type = (text) => {
    const el = focused();
    if (isFrame(el)) throw new Error('a page inside this one has the keys, which NyX cannot reach');
    if (isPage(el) || !takesText(el)) throw new Error('no text field has the keys: tap one first');
    if (el.readOnly) throw new Error('this field cannot be changed');
    const key = keyFor(text);
    if (real) {
      const lines = isEditor(el) ? text.split(/\r\n?|\n/) : [text];
      const hand = lines.flatMap((line, i) => [...(i > 0 ? [['line']] : []), ...(line ? [['text', line]] : [])]);
      if (key) hand.unshift(['down', key.key, key.code, key.n]);
      if (key) hand.push(['up', key.key, key.code, key.n]);
      return handed(hand, () => ({ done: true }));
    }
    if (getSelection().rangeCount === 0) putCaret(el);
    if (key) send(el, madeKey('keydown', key));
    if (focused() !== el) throw new Error('the page gave the keys to something else just then, so nothing was typed');
    if (!command(document, 'insertText', false, text)) throw new Error('this field did not take the text');
    if (key) send(isConnected(el) ? el : focused(), madeKey('keyup', key));
    if (takesText(focused())) keepCaret(focused());
    return { done: true };
  };

  // `key`: as `KEYS` of `page.js` calls it.
  const press = (key) => {
    const el = focused();
    if (isFrame(el)) throw new Error('a page inside this one has the keys, which NyX cannot reach');
    if (isPage(el)) {
      described.delete(el);
      return pressKey(null, key, true, true);
    }
    return lent(el, (id) => {
      describeKey(id, key, 0);
      return pressKey(id, key, true, true);
    });
  };

  return { tap, scroll, type, press };
};
