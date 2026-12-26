// What Pilot finds in a page: the element under the person's pointer, what it
// is, and where it is from then on. It is drawn around in a view of NyX's own
// over the page (see `webview::pilotover`), so nothing here puts anything in
// the page, sends it an event or scrolls it: a page cannot tell that it is
// pointed at. It is given what it needs of `page.js`, which has its calls.
//
// Places are parts of the view, from 0 to 1 from its top left: whoever draws
// them needs no zoom and no scale.
globalThis.__nyxPilot = (page) => {
  'use strict';
  const {
    hit, boxHere, originOf, roomOf, shownPart, cross, uncovered, visible, inPage, isPage, kindOf, roleOf, nameBy, leadsTo, words, secret,
    seenField, opacityOf, styleOf, tidy, childrenOf, parentOf, frameAround, viewOf, isEditor, editable, isHtml, isElement, tag, attr, box,
    localName, nodeType, parentNode, isConnected, ownerDocument, shadowRoot, textIn, createRange, bodyOf, root, SILENT, CONTROLS,
    tellingOf, inRow, summaryOf, following,
  } = page;

  const MOST_SAID = 1000; // Of the words of one element,
  const MOST_LINES = 20;
  const MOST_CHOSEN = 6000; // and of a selection.
  const MOST_ROWS = 60;
  const FAR_UP = 8; // From what is hit to what it is a part of.
  const MOST_KNOWN = 4000; // Letters that an element is known by again,
  const MOST_NODES = 2000; // and what they are looked for in.

  // The roles there are. A page can write there what it likes.
  const KNOWN = new Set(('alert alertdialog application article banner blockquote button caption cell checkbox code columnheader combobox '
    + 'complementary contentinfo definition dialog document feed figure form grid gridcell group heading img image link list listbox listitem '
    + 'log main mark marquee math menu menubar menuitem menuitemcheckbox menuitemradio meter navigation note option paragraph progressbar '
    + 'radio radiogroup region row rowgroup rowheader scrollbar search searchbox separator slider spinbutton status switch tab table tablist '
    + 'tabpanel term textbox time timer toolbar tooltip tree treegrid treeitem').split(' '));
  // What an element is when it does not say so.
  const NATIVE = {
    area: 'link', article: 'article', aside: 'complementary', button: 'button', dialog: 'dialog', details: 'group', fieldset: 'group',
    figure: 'figure', footer: 'footer', form: 'form', h1: 'heading', h2: 'heading', h3: 'heading', h4: 'heading', h5: 'heading',
    h6: 'heading', header: 'header', hr: 'separator', img: 'img', li: 'listitem', main: 'main', meter: 'meter', nav: 'navigation', ol: 'list',
    option: 'option', p: 'paragraph', progress: 'progressbar', table: 'table', td: 'cell', textarea: 'textbox', th: 'columnheader',
    tr: 'row', ul: 'list',
  };
  const INPUTS = {
    button: 'button', submit: 'button', reset: 'button', image: 'button', file: 'button', checkbox: 'checkbox', radio: 'radio',
    range: 'slider', number: 'spinbutton', search: 'searchbox',
  };

  // --- What is there ----------------------------------------------------

  // A person types in more than the browser's own fields. All that is in such a
  // one is theirs, also what the page put there for them, as the name of
  // someone they mention.
  const TYPED = new Set(['textbox', 'searchbox', 'combobox']);
  const saysTyped = (el) => isEditor(el) || TYPED.has(roleOf(el));
  // It can also be one as all of its page is, or by a style, which not every
  // browser counts as that, and not say so.
  const isTyped = (el) => saysTyped(el) || (isHtml(el) && editable(el))
    || !['', 'read-only'].includes(styleOf(el).getPropertyValue('-webkit-user-modify'));
  // The field of that kind that `el` is or is in, or null.
  const fieldOf = (el) => {
    let field = null;
    for (let up = el; up; up = parentOf(up)) {
      if (saysTyped(up)) return up;
      if (isTyped(up)) field = up;
      else if (field) return field;
    }
    return field;
  };

  // Drawn as dots, whatever it is.
  const dotted = (style) => !['', 'none'].includes(style.getPropertyValue('-webkit-text-security'));

  // What is laid out in `el`: of one that is folded only what opens it again.
  const openIn = (el, style) => {
    if (style.contentVisibility === 'hidden') return [];
    if (tag(el) === 'details' && attr(el, 'open') === null) return [summaryOf(el)].filter(Boolean);
    return childrenOf(el);
  };
  // Made so narrow or so low that all in it is cut off, as a part that opens
  // when it is pressed is until then.
  const collapsed = (el, style) => {
    if (['inline', 'contents'].includes(style.display)) return false;
    const { width, height } = box(el);
    return (width <= 1 && style.overflowX !== 'visible') || (height <= 1 && style.overflowY !== 'visible');
  };
  // Whether letters right in `el` show: they have a size, and a colour or
  // something else that brings them out, such as a picture cut to their shape.
  const CLEAR = /^rgba\(.*, 0\)$|\/ 0\)$/;
  const inked = (el, style) => {
    if (parseFloat(style.fontSize) === 0) return false;
    if (!CLEAR.test(style.getPropertyValue('-webkit-text-fill-color') || style.color)) return true;
    if (style.textShadow !== 'none' || parseFloat(style.getPropertyValue('-webkit-text-stroke-width')) > 0) return true;
    for (let up = el; up; up = parentOf(up)) {
      if (styleOf(up).getPropertyValue('-webkit-background-clip').includes('text')) return true;
    }
    return false;
  };
  // Whether `b`, a place in `el`, is off the left or the top edge of the page,
  // where nobody can scroll to. What was scrolled away, in the page or in a box in
  // it, is not. By how far that is, and not by how much there is in it: Chrome
  // counts what is off the left edge in that too.
  const beyond = (el, b) => {
    let [right, bottom] = [b.right, b.bottom];
    if (b.width === 0 || (right > 0 && bottom > 0)) return false;
    const all = root(ownerDocument(el));
    // One that begins at its right or its lower edge counts from there.
    const turned = ({ direction, writingMode, flexDirection }) => direction === 'rtl' || writingMode.endsWith('rl') || flexDirection.endsWith('reverse');
    const over = (of, style) => (turned(style) ? [of.scrollWidth - of.clientWidth, of.scrollHeight - of.clientHeight] : [0, 0]);
    for (let up = el; up && up !== all; up = parentOf(up)) {
      const style = styleOf(up);
      const [x, y] = over(up, style);
      if (style.overflowX !== 'visible') right += up.scrollLeft + x;
      if (style.overflowY !== 'visible') bottom += up.scrollTop + y;
      if (style.position === 'fixed') return right <= 0 || bottom <= 0; // It stays as the page is scrolled.
    }
    const { scrollX, scrollY } = viewOf(el) ?? window;
    const [x] = over(all, styleOf(bodyOf(ownerDocument(el)) ?? all));
    return right + scrollX + x <= 0 || bottom + scrollY <= 0;
  };
  const placeOf = (text) => {
    const all = createRange(ownerDocument(text));
    all.selectNodeContents(text);
    return all.getBoundingClientRect();
  };

  // The words in `outer` that a person sees, line by line: never what a
  // field holds, and nothing when `outer` is in one. `range`: only what is in
  // there; `pieces` has the text that was taken then. `kept`: there was some
  // that the page keeps out of sight.
  const wordsSeen = (outer, most, range = null) => {
    let [out, kept, more] = ['', false, false];
    const pieces = [];
    const walk = (node, shows, lines) => {
      if (more) return;
      if (nodeType(node) === 3) {
        let [from, to] = [0, node.data.length];
        if (range) {
          if (!range.intersectsNode(node)) return;
          if (node === range.startContainer) from = range.startOffset;
          if (node === range.endContainer) to = range.endOffset;
        }
        const said = node.data.slice(from, to);
        if (!shows || said === '') return;
        if (said.trim() !== '') {
          if (beyond(holder(node), placeOf(node))) return;
          if (range) pieces.push([node, from, to]);
        }
        out += lines ? said : said.replace(/\s+/g, ' ');
        more = out.length > 4 * most;
        return;
      }
      if (!isElement(node) || (range && !range.intersectsNode(node))) return;
      const name = tag(node);
      if (SILENT.has(name) || CONTROLS.has(name) || isTyped(node)) return;
      if (node !== outer && attr(node, 'aria-hidden') === 'true') return;
      const style = styleOf(node);
      if (style.display === 'none' || Number(style.opacity) === 0) return;
      if (dotted(style)) {
        kept = kept || textIn(node).trim() !== '';
        return;
      }
      // Folded, or only for who has the page read to them.
      if (collapsed(node, style)) return;
      shows = style.visibility === 'visible';
      if (name === 'img' || localName(node) === 'svg') {
        if (shows && !range) out += ` ${name === 'img' ? attr(node, 'alt') ?? '' : attr(node, 'aria-label') ?? ''} `;
        return;
      }
      const apart = !['inline', 'contents', 'table-cell'].includes(style.display);
      if (apart || name === 'br') out += '\n';
      if (style.display === 'table-cell') out += ' ';
      const reads = shows && inked(node, style);
      for (const child of openIn(node, style)) walk(child, reads, style.whiteSpace.startsWith('pre'));
      if (apart) out += '\n';
    };
    if (!fieldOf(outer)) walk(outer, styleOf(outer).visibility === 'visible', false);
    const lines = out.split('\n').map(tidy).filter(Boolean);
    const text = lines.slice(0, MOST_LINES * (range ? 3 : 1)).join('\n');
    const end = text.length > most ? text.slice(0, most).replace(/[\ud800-\udbff]$/, '') : text;
    return { text: end, cut: more || end.length < lines.join('\n').length, kept, pieces };
  };

  const roleNow = (el) => {
    const said = roleOf(el);
    if (KNOWN.has(said)) return said;
    const name = tag(el);
    if (name === 'a') return kindOf(el) ? 'link' : 'text';
    if (name === 'input') return INPUTS[el.type] ?? 'textbox';
    if (name === 'select') return el.multiple || el.size > 1 ? 'listbox' : 'combobox';
    if (isEditor(el)) return 'textbox';
    if (Object.hasOwn(NATIVE, name)) return NATIVE[name];
    if (localName(el) === 'svg') return 'img';
    return /^[a-z][a-z0-9-]{0,30}$/.test(localName(el)) ? localName(el) : 'element';
  };

  // What it is called. Where a link leads is no name of it, and what is drawn as
  // dots or typed is no part of one, wherever that comes from. Of its own words
  // it is those that are seen; what is pressed or drawn and shows none, as a
  // button with a picture, has those for who has the page read to them.
  const nameNow = (el) => {
    const say = (by, names) => {
      if (fieldOf(by)) return '';
      const seen = names ? '' : wordsSeen(by, MOST_SAID).text;
      if (seen !== '' || !(names || kindOf(by) || localName(by) === 'svg')) return seen;
      const folded = (node, style) => style.contentVisibility === 'hidden' || (tag(node) === 'details' && attr(node, 'open') === null);
      return words(by, names, undefined, (style, node) => dotted(style) || isTyped(node) || (node !== by && folded(node, style)));
    };
    const name = nameBy(el, say, (by) => fieldOf(by) || (by !== el && !visible(by)));
    return kindOf(el) === 'link' && name === leadsTo(el) ? '' : name;
  };

  // What `el` is a part of, to a person: a button for the words and the
  // picture on it, and a link for a word in bold; but a card that is all one
  // link not for its heading.
  const wholeOf = (el) => {
    while (!isHtml(el) && el.ownerSVGElement) el = el.ownerSVGElement;
    const said = words(el);
    let runs = true; // It is in one run of text with all that is around it.
    for (let up = el, n = 0; up && n < FAR_UP && !isPage(up); up = parentOf(up), n++) {
      if (kindOf(up) || ['label', 'summary'].includes(tag(up))) {
        return runs || ['button', 'summary'].includes(roleOf(up) || tag(up)) || said === '' || said === words(up) ? up : el;
      }
      runs = runs && styleOf(up).display === 'inline';
    }
    return el;
  };

  // One that draws what no page can be asked about: its shadow is closed. It
  // has no other sign than that there is nothing in it.
  const closed = (el) =>
    isHtml(el) && localName(el).includes('-') && !shadowRoot(el) && childrenOf(el).every((n) => !isElement(n)) && textIn(el).trim() === '';

  const chosenIn = (view) => {
    const all = view?.getSelection?.();
    return all && all.rangeCount > 0 && !all.isCollapsed ? all.getRangeAt(0) : null;
  };
  // The element that a text is right in, or one itself.
  const holder = (node) => {
    const up = isElement(node) ? node : parentNode(node);
    return up && !isElement(up) && up.host ? up.host : isElement(up) ? up : root(ownerDocument(node) ?? node);
  };

  // Where the pieces of a selection are, in the page that has them.
  const rowsIn = (pieces) => {
    const rows = [];
    for (const [node, from, to] of pieces) {
      const part = createRange(ownerDocument(node));
      part.setStart(node, from);
      part.setEnd(node, to);
      for (const b of part.getClientRects()) {
        if (rows.length >= MOST_ROWS) return rows;
        const last = rows.at(-1);
        // One line of several pieces, as with a word in bold.
        if (last && Math.abs(last.top - b.top) < 2 && Math.abs(last.height - b.height) < 2 && b.left - (last.left + last.width) < 8 && b.left >= last.left) {
          last.width = b.left + b.width - last.left;
        } else if (b.width > 0 && b.height > 0) {
          rows.push({ left: b.left, top: b.top, width: b.width, height: b.height });
        }
      }
    }
    return rows;
  };

  // What there is to point at of a selection: no piece of one in a field.
  const offered = (range) => {
    const outer = holder(range.commonAncestorContainer);
    return { outer, ...wordsSeen(outer, MOST_CHOSEN, range) };
  };

  // The selection of the page that has `at`, when that is in it.
  const chosenAt = (at) => {
    const range = chosenIn(viewOf(at.el));
    if (!range) return null;
    const around = range.getBoundingClientRect();
    const inside = (b) => at.x >= b.left && at.x < b.left + b.width && at.y >= b.top && at.y < b.top + b.height;
    if (!inside(around)) return null;
    const { outer, text, cut, kept, pieces } = offered(range);
    if (pieces.length === 0 || !rowsIn(pieces).some(inside)) return null;
    return { outer, range: range.cloneRange(), text, cut, kept, was: rawOf(pieces) };
  };
  const rawOf = (pieces) => pieces.map(([node, from, to]) => node.data.slice(from, to)).join('\u0000');

  // What is at a point of the view: an element, the selection there, why
  // nothing can be said of it, or null.
  const find = (x, y) => {
    const kind = document.contentType;
    if (kind === 'application/pdf') return { cannot: 'pdf' };
    if (/^(image\/(?!svg)|video|audio)/.test(kind)) return { cannot: 'picture' };
    const part = shownPart();
    const at = hit(part.left + x * part.width, part.top + y * part.height);
    if (!at) return null;
    const chosen = chosenAt(at);
    if (chosen) return chosen;
    if (at.far) return { cannot: 'frame' };
    if (tag(at.el) === 'canvas') return { cannot: 'canvas' };
    if (['embed', 'object'].includes(tag(at.el))) return { cannot: 'plugin' };
    if (closed(at.el)) return { cannot: 'closed' };
    const doc = ownerDocument(at.el);
    // The ground of the page is nothing to point at.
    if (at.el === root(doc) || at.el === bodyOf(doc)) return null;
    return { el: wholeOf(at.el) };
  };

  // --- Whether it is what it was ----------------------------------------

  // A page can have an element stand for something else from one moment to the
  // next, as a list that has rows for what shows of it alone. What was picked is
  // known by what it is, what it says and is called, by its pictures, and by what
  // tells its row from others. All of that is as the page has it and not as it
  // shows: what the pointer brings out in it does not make it another one. It is
  // told nobody, so it has what is drawn as dots too.
  const lettersIn = (el, inner = null) => {
    let [out, left] = ['', MOST_NODES];
    const walk = (node) => {
      if (out.length > MOST_KNOWN || left-- <= 0) return;
      if (nodeType(node) === 3) {
        out += node.data;
        return;
      }
      if (!isElement(node) || SILENT.has(tag(node)) || CONTROLS.has(tag(node))) return;
      if (tag(node) === 'img') out += ` ${attr(node, 'alt') ?? ''} `;
      const shadow = shadowRoot(node);
      if (shadow) inner?.push(shadow);
      for (const child of childrenOf(node)) walk(child);
    };
    walk(el);
    return tidy(out.slice(0, MOST_KNOWN));
  };
  // What has nothing but pictures in it is known by those too: by which elements
  // they are. The address of one says nothing by itself, as it can be another one
  // while the pointer is over it, or once the picture is in view. But a link that
  // leads elsewhere, with another picture, is another one. Where there are words
  // those tell it.
  const picturesIn = (el) => {
    let left = MOST_NODES;
    const all = [];
    const only = (node) => {
      if (nodeType(node) === 3) return node.data.trim() === '';
      if (!isElement(node) || SILENT.has(tag(node)) || left-- <= 0) return true;
      if (tag(node) === 'img') all.push(node);
      return childrenOf(node).every(only);
    };
    return only(el) ? all : [];
  };
  const isIn = (el, node) => {
    while (node && node !== el) node = parentOf(node);
    return Boolean(node);
  };
  const addressesOf = (all) => all.map((img) => `${attr(img, 'src') ?? ''} ${attr(img, 'srcset') ?? ''}`.slice(0, MOST_KNOWN)).join('\n');
  const picturedBy = (el) => {
    const all = picturesIn(el);
    return { all, from: addressesOf(all), to: attr(el, 'href') };
  };
  // One of several can go, as what is there until another is loaded.
  const isPictured = (el, { all, from, to }) => all.length === 0
    || (all.some((img) => isIn(el, img)) && (attr(el, 'href') === to || addressesOf(all) === from));
  // A link by its address alone: `kindOf` also goes by what NyX read before.
  const markOf = (el) => (tag(el) === 'a' ? `${roleOf(el)} ${attr(el, 'href') !== null}` : roleNow(el));
  const knownBy = (el) => ({ mark: markOf(el), name: nameBy(el, (by) => lettersIn(by)), said: lettersIn(el), pictures: picturedBy(el), row: tellingOf(el) });
  const isStill = ({ el, was, inner }) => {
    if (!was) return true;
    inner.length = 0;
    return markOf(el) === was.mark && lettersIn(el, inner) === was.said && nameBy(el, (by) => lettersIn(by)) === was.name
      && isPictured(el, was.pictures) && inRow(el, was.row);
  };

  // --- Where it is ------------------------------------------------------

  // The rows of `spot` as they show in the view: none while it is out of
  // sight, null once it is not in the page any more, or another thing there.
  const rowsOf = (spot) => {
    const part = shownPart();
    const of = (b) => [(b.left - part.left) / part.width, (b.top - part.top) / part.height, b.width / part.width, b.height / part.height];
    if (spot.el) {
      const { el } = spot;
      if (!inPage(el) || !isStill(spot)) return null;
      const b = boxHere(el);
      if (!visible(el) || (spot.seen && opacityOf(el) <= 0.05)) return [];
      const seen = cross(b, roomOf(el));
      return seen.width >= 1 && seen.height >= 1 && uncovered(el, seen) ? [of(seen)] : [];
    }
    const { outer, range } = spot;
    // It closes when its text is put away or written anew.
    if (range.collapsed || !inPage(outer) || !isConnected(range.startContainer) || !isConnected(range.endContainer)) return null;
    const { pieces } = wordsSeen(outer, MOST_CHOSEN, range);
    if (pieces.length > 0 && rawOf(pieces) !== spot.was) return null;
    const room = roomOf(holder(pieces[0]?.[0] ?? outer));
    const here = (b) => {
      for (let frame = frameAround(outer); frame; frame = frameAround(frame)) {
        const { left, top, wide, high } = originOf(frame);
        b = { left: left + b.left * wide, top: top + b.top * high, width: b.width * wide, height: b.height * high };
      }
      return cross(b, room);
    };
    return rowsIn(pieces).map(here).filter((b) => b.width >= 1 && b.height >= 1).map(of);
  };
  const asked = (spot) => rowsOf(spot)?.map((row) => row.map((n) => Math.round(n * 1e5) / 1e5)) ?? null;

  // --- What is followed -------------------------------------------------

  // Another one for each document, and for one that is come back to: what
  // was pointed at before is not found in it.
  const fresh = () => `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 12)}`;
  let doc = fresh();
  let [told, last, at] = [0, 0, null];
  const pins = new Map();

  const isSame = (one, other) => (one.el
    ? one.el === other.el
    : Boolean(other.range) && one.was === other.was && one.range.compareBoundaryPoints(0, other.range) === 0
      && one.range.compareBoundaryPoints(2, other.range) === 0);
  const pinOf = (found) => [...pins].find(([, spot]) => ownerDocument(spot.el ?? spot.outer) === ownerDocument(found.el ?? found.outer) && isSame(spot, found))?.[0] ?? null;

  // What a click would pick, and where all that is pinned is. What has left
  // the page is in it no more, and is never found again.
  let under = null; // What is there, while something is.
  const look = () => {
    const seen = [];
    for (const [n, spot] of pins) {
      const rows = asked(spot);
      if (rows) seen.push([n, rows]);
      else pins.delete(n);
    }
    const found = at && find(...at);
    under = found && !found.cannot ? found : null;
    const over = under && { rows: asked(under) ?? [], pin: pinOf(under) };
    return { over: over && over.rows.length > 0 ? over : null, pins: seen };
  };
  const state = (seen) => ({ doc, seq: ++told, ...seen });

  let said = '';
  const spots = () => [...pins.values(), ...(under ? [under] : [])];
  const follower = following({
    // A selection goes with what it begins and ends in.
    els: () => spots().flatMap(({ el, outer, range }) => (el ? [el] : [outer, holder(range.startContainer), holder(range.endContainer)])).filter(inPage),
    roots: () => spots().flatMap(({ inner }) => inner ?? []),
    look: () => {
      const seen = look();
      const now = JSON.stringify(seen);
      if (!at && pins.size === 0) follower.rest();
      if (now === said) return false;
      said = now;
      webkit.messageHandlers.nyx.postMessage(`pilot ${JSON.stringify(state(seen))}`);
      return true;
    },
  });
  // Nothing is drawn over the page, so that nothing is to be followed.
  let away = false;
  // The page is left, or put away to come back to.
  const leave = (event) => {
    if (!event.isTrusted) return;
    follower.rest();
    [doc, at, under, said] = [fresh(), null, null, ''];
    pins.clear();
  };
  const begin = () => {
    addEventListener('pagehide', leave, true); // Once more changes nothing.
    const seen = look();
    // What is told here is not told again.
    said = JSON.stringify(seen);
    if (away || (!at && pins.size === 0)) follower.rest();
    else follower.go();
    return state(seen);
  };

  // --- What is asked ----------------------------------------------------

  const STYLES = ['padding', 'border', 'border-radius', 'color', 'background', 'font-size', 'font-weight'];
  // A small set, always the same, for telling two elements apart.
  const stylesOf = (el) => {
    const style = styleOf(el);
    const get = (name) => style.getPropertyValue(name).trim();
    const px = (n) => `${Math.round(n * 100) / 100}px`;
    const { width, height } = box(el);
    const value = {
      border: () => {
        const [wide, how, color] = [get('border-width'), get('border-style'), get('border-color')];
        return how === 'none' || wide === '0px' ? 'none' : `${wide} ${how} ${color}`;
      },
      background: () => get('background-color') + (get('background-image') === 'none' ? '' : ' with an image'),
    };
    return [['size', `${px(width)} × ${px(height)}`], ...STYLES.map((name) => [name, (value[name] ?? (() => get(name)))()])];
  };

  // The pointer is at `x`, `y`: what is under it is followed from now on, also
  // while the page scrolls away under it. Null when it is not over the page.
  const over = (x = null, y = null) => {
    [at, away] = [x === null ? null : [x, y], false];
    return begin();
  };

  // Nobody sees the page: what is pinned stays, and is looked for when it is
  // asked for again.
  const rest = () => {
    [at, under, away] = [null, null, true];
    follower.rest();
    return { done: true };
  };

  // Pins what is at `x`, `y`. `bare`: the page is private, and nothing is
  // said of what is there.
  const pick = (x, y, bare) => {
    away = false;
    const found = find(x, y);
    if (!found) return { now: begin() };
    if (found.cannot) {
      const range = bare ? null : chosenIn(window);
      return { now: begin(), cannot: found.cannot, chosen: range !== null && offered(range).pieces.length > 0 };
    }
    let n = pinOf(found);
    // It was another one until now, which nobody saw yet.
    if (n !== null && !asked(pins.get(n))) {
      pins.delete(n);
      n = null;
    }
    if (n === null) {
      n = ++last;
      if (found.el) Object.assign(found, { seen: opacityOf(found.el) > 0.05, was: knownBy(found.el), inner: [] });
      pins.set(n, found);
    }
    if (bare) return { now: begin(), took: { pin: n } };
    const el = found.el ?? found.outer;
    const { origin, location } = viewOf(el) ?? window;
    const took = { pin: n, origin, scheme: location.protocol };
    if (found.range) {
      const kept = found.kept ? 'hidden' : null;
      Object.assign(took, { chosen: true, name: tidy(found.text).slice(0, 80), text: found.text, cut: found.cut, kept });
    } else {
      // Each element in a field that is made of them is a part of it, and only
      // that is said: what it is there, as a heading or a link, was typed too.
      const typed = CONTROLS.has(tag(el)) ? null : fieldOf(el);
      const is = typed ?? el;
      const field = typed !== null || CONTROLS.has(tag(el));
      const seen = field ? null : wordsSeen(el, MOST_SAID);
      // The words on a button that is a field are drawn as dots too.
      let kept = seen?.kept || (field && kindOf(el) === 'button' && dotted(styleOf(el))) ? 'hidden' : null;
      // What is drawn as dots is not said by its name either.
      const name = kept ? tidy(attr(is, 'aria-label') ?? '') : nameNow(is);
      if (field && secret(el)) kept = el.type === 'password' ? 'password' : 'hidden';
      else if (field && (!seenField(is) || (typed && dotted(styleOf(el))))) kept = 'hidden';
      const role = typed && !KNOWN.has(roleOf(typed)) ? 'textbox' : roleNow(is);
      // A button that is a field has its words as its value: they are its name.
      const text = kept ? '' : seen?.text ?? (role === 'button' ? name : '');
      Object.assign(took, { role, name, text, cut: Boolean(seen?.cut), kept, styles: stylesOf(el) });
    }
    return { now: begin(), took };
  };

  // Lets go of the pins up to `last` that are not `kept`: one that was put
  // since is not known there yet.
  const keep = (kept, upto) => {
    for (const n of [...pins.keys()]) if (n <= upto && !kept.includes(n)) pins.delete(n);
    return begin();
  };

  return { over, pick, keep, rest };
};
