// What NyX runs in a browsed page: it reads the page as text with numbered
// elements (`e14`) and acts on them. It lives in a content world of its own,
// so the page's scripts cannot reach it, but the document is the page's, and
// nothing found in it is trusted. Every function answers with a JSON string:
// what it is asked for, `{"error": "..."}`, `{"stale": true}` when an element
// has left the page, or `{"became": "..."}` when it is not what NyX told of it
// any more. `src/pagescript.rs` builds the calls and reads
// the answers. What the mouse does beside a click is in `mouse.js`, what Pilot
// finds in a page in `pilot.js`, when it looks again in `follow.js`, and what the
// person does from a phone in `phone.js`.
(() => {
  'use strict';
  const mouseWith = globalThis.__nyxMouse;
  delete globalThis.__nyxMouse;
  const pilotWith = globalThis.__nyxPilot;
  delete globalThis.__nyxPilot;
  const followWith = globalThis.__nyxFollow;
  delete globalThis.__nyxFollow;
  const phoneWith = globalThis.__nyxPhone;
  delete globalThis.__nyxPhone;
  if (typeof globalThis.__nyx?.snapshot === 'function') return;

  const MOST_ELEMENTS = 400; // Listed: the text numbers all of them.
  const MOST_TEXT = 60000; // Of one element.
  const MOST_PAGE = 3000000; // Of the page, which NyX hands out in parts.
  const MOST_NAME = 80;
  const MOST_PLACE = 50; // Of an address that stands in for a name.
  const MOST_CARD = 300; // Of an element whose words are all in its mark.
  const MOST_VALUE = 300;
  const XHTML = 'http://www.w3.org/1999/xhtml';

  // A form answers `form.action` with its field named "action", and a
  // document does the same with some of its elements. Reading through the
  // prototypes gets past such names.
  const method = (type, name) => {
    const f = type.prototype[name];
    return (node, ...args) => f.apply(node, args);
  };
  const getter = (type, name) => {
    const { get } = Object.getOwnPropertyDescriptor(type.prototype, name);
    return (node) => get.call(node);
  };
  const setter = (type, name) => {
    const { set } = Object.getOwnPropertyDescriptor(type.prototype, name);
    return (node, value) => set.call(node, value);
  };

  const nodeType = getter(Node, 'nodeType');
  const childNodes = getter(Node, 'childNodes');
  const parentNode = getter(Node, 'parentNode');
  const before = getter(Node, 'previousSibling');
  const isConnected = getter(Node, 'isConnected');
  const ownerDocument = getter(Node, 'ownerDocument');
  const baseUrl = getter(Node, 'baseURI');
  const appendChild = method(Node, 'appendChild');
  const rootOf = method(Node, 'getRootNode');
  const position = method(Node, 'compareDocumentPosition');
  const localName = getter(Element, 'localName');
  const namespace = getter(Element, 'namespaceURI');
  const shadowRoot = getter(Element, 'shadowRoot');
  const assignedSlot = getter(Element, 'assignedSlot');
  const attr = method(Element, 'getAttribute');
  const hasAttr = method(Element, 'hasAttribute');
  const matches = method(Element, 'matches');
  const findAll = method(Element, 'querySelectorAll');
  const findFirst = method(Element, 'querySelector');
  const clientRects = method(Element, 'getClientRects');
  const box = method(Element, 'getBoundingClientRect');
  const scrollTo = method(Element, 'scrollIntoView');
  const innerText = getter(HTMLElement, 'innerText');
  const editable = getter(HTMLElement, 'isContentEditable');
  const outerHtml = getter(Element, 'outerHTML');
  const focus = method(HTMLElement, 'focus');
  const blur = method(HTMLElement, 'blur');
  const press = method(HTMLElement, 'click');
  const send = method(EventTarget, 'dispatchEvent');
  const formElements = getter(HTMLFormElement, 'elements');
  const formMethod = getter(HTMLFormElement, 'method');
  const byId = method(Document, 'getElementById');
  const createRange = method(Document, 'createRange');
  const command = method(Document, 'execCommand');
  const create = method(Document, 'createElementNS');
  const findInPage = method(Document, 'querySelectorAll');
  const walkerOf = method(Document, 'createTreeWalker');
  const findInShadow = method(DocumentFragment, 'querySelectorAll');
  const bodyOf = getter(Document, 'body');
  const activeIn = getter(Document, 'activeElement');
  const root = getter(Document, 'documentElement');
  const title = getter(Document, 'title');
  const textIn = getter(Node, 'textContent');
  const setInputValue = setter(HTMLInputElement, 'value');
  const setAreaValue = setter(HTMLTextAreaElement, 'value');

  // --- Text -------------------------------------------------------------

  // Control characters, which a terminal would obey, and the marks that
  // make text read in another order than it is written.
  const UNSAFE = /[\u0000-\u0008\u000b-\u001f\u007f-\u009f\u202a-\u202e\u2066-\u2069]/g;

  // The start of a mark, also with characters in it that show nothing.
  const MARK = /\[(?=[\s\p{DI}]*e\p{DI}*\d)/gu;
  // What a mark may still come of, and what makes it one.
  const OPEN = /\[[\s\p{DI}]*(?:e\p{DI}*)?$/u;
  const OPENED = /^\[[\s\p{DI}]*e\p{DI}*\d/u;

  // Characters that show nothing. Some pages put them between the letters of a
  // word so that no program finds it.
  const UNSEEN = /[\p{DI}\ufff9-\ufffb]/u;
  // Scripts whose letters a joiner, or its opposite, shapes.
  const JOINED = ['Arabic', 'Syriac', 'Nko', 'Mongolian', 'Phags_Pa', 'Devanagari', 'Bengali', 'Gurmukhi',
    'Gujarati', 'Oriya', 'Tamil', 'Telugu', 'Kannada', 'Malayalam', 'Sinhala', 'Khmer', 'Myanmar', 'Tibetan',
    'Balinese', 'Javanese'].map((script) => `\\p{scx=${script}}`).join('');
  const SHAPED = new RegExp(`[${JOINED}]$`, 'u');
  // They stay where they change what is seen: which form of a sign, a letter
  // or an emoji it is, or that several are one. Anywhere else they go, so a
  // joiner between Latin letters. Decided run by run, as WebKit gets one
  // pattern for all of it wrong.
  const kept = (run, at, all) => {
    const before = all.slice(Math.max(at - 2, 0), at);
    const after = all.slice(at + run.length, at + run.length + 2);
    if (/[\p{ExtPict}\p{EMod}]$/u.test(before)) {
      const flag = /\u{1f3f4}$/u.test(before) && /^[\u{e0020}-\u{e007e}]{2,6}\u{e007f}/u.exec(run)?.[0];
      if (flag) return flag; // Of a part of a country.
      const drawn = /^[\ufe0e\ufe0f]/.exec(run)?.[0] ?? '';
      return drawn + (run[drawn.length] === '\u200d' && /^\p{ExtPict}/u.test(after) ? '\u200d' : '');
    }
    if (/[0-9#*]$/.test(before)) return run[0] === '\ufe0f' && after[0] === '\u20e3' ? '\ufe0f' : '';
    if (/^[\u200c\u200d]/.test(run)) return SHAPED.test(before) ? run[0] : '';
    if (/^[\u180b-\u180f]/.test(run)) return /\p{sc=Mongolian}$/u.test(before) ? run[0] : '';
    const form = /^[\ufe00-\ufe0f\u{e0100}-\u{e01ef}]/u.exec(run)?.[0];
    if (form) return /[\p{Sm}\p{scx=Han}\p{sc=Myanmar}\p{sc=Phags_Pa}]$/u.test(before) ? form : '';
    // Half a Korean syllable.
    const half = run === '\u115f' ? /^[\u1161-\u11a7]/.test(after) : run === '\u1160' && /[\u1100-\u115e]$/.test(before);
    return half ? run : '';
  };
  const UNSEENS = /[\p{DI}\ufff9-\ufffb]+/gu;
  const seenOf = (s) => (UNSEEN.test(s) ? s.replace(UNSEENS, kept) : s);

  const composed = (s) => s.normalize('NFC');
  const safe = (s) => String(s).replace(/\r\n?/g, '\n').replace(UNSAFE, '');
  // The page's own text must not pass for one of the marks below.
  const plain = (s) => safe(s).replace(MARK, '[ ');
  // The same for what is only read, not for what a field holds. A letter is one
  // with its accents here, however the page has it.
  const legible = (s) => composed(seenOf(safe(s))).replace(MARK, '[ ');
  const tidy = (s) => legible(s).replace(/\s+/g, ' ').trim();
  // A form's value as the person is shown it: what cannot be seen is made visible.
  const shown = (s) => String(s).replace(/\r\n?/g, '\n').replace(UNSAFE, '\ufffd');
  const cut = (s, most) =>
    s.length > most ? s.slice(0, most - 1).replace(/[\ud800-\udbff]$/, '') + '…' : s;

  // --- Elements ---------------------------------------------------------

  const isElement = (node) => nodeType(node) === 1;
  const isHtml = (el) => namespace(el) === XHTML;
  const tag = (el) => (isHtml(el) ? localName(el) : '');
  const styleOf = (el) => getComputedStyle(el);

  // The parent as the page is laid out: through slots and shadow roots.
  const parentOf = (node) => {
    const parent = assignedSlot(node) ?? parentNode(node);
    if (parent === null) return null;
    if (nodeType(parent) === 11) return parent.host ?? null;
    return isElement(parent) ? parent : null;
  };
  const childrenOf = (el) => {
    if (tag(el) === 'slot') {
      const given = el.assignedNodes({ flatten: true });
      if (given.length > 0) return given;
    }
    return [...childNodes(shadowRoot(el) ?? el)];
  };

  const roleOf = (el) => (attr(el, 'role') ?? '').trim().toLowerCase().split(/\s+/)[0];
  const typeOf = (input) => input.type;
  const isEditor = (el) => {
    const value = attr(el, 'contenteditable');
    return isHtml(el) && value !== null && value.toLowerCase() !== 'false';
  };
  const summaryOf = (details) =>
    [...childNodes(details)].find((n) => isElement(n) && tag(n) === 'summary');

  const ROLES = {
    button: 'button', link: 'link', checkbox: 'check', switch: 'check', radio: 'radio',
    textbox: 'field', combobox: 'other', tab: 'other', menuitem: 'other',
    menuitemcheckbox: 'check', menuitemradio: 'radio', option: 'other',
    treeitem: 'other', searchbox: 'field', slider: 'other', spinbutton: 'other',
  };
  const roleKind = (el) => {
    const role = roleOf(el);
    return Object.hasOwn(ROLES, role) ? ROLES[role] : null;
  };

  // The box, the round button or the file that `label` is all a person sees of,
  // when the page draws it itself and has laid out nothing for the real one.
  const STANDS = { checkbox: 'check', radio: 'radio', file: 'button' };
  const standsFor = (label) => {
    const control = tag(label) === 'label' ? label.control : null;
    return control && tag(control) === 'input' && Object.hasOwn(STANDS, typeOf(control)) && !visible(control) ? control : null;
  };

  // What an element is to someone using the page; null when it is only content.
  const kindOf = (el) => {
    switch (tag(el)) {
      case 'label': {
        const control = standsFor(el);
        if (control) return STANDS[typeOf(control)];
        break;
      }
      case 'a':
      case 'area':
        if (hasAttr(el, 'href')) return 'link';
        break;
      case 'button': {
        const kind = roleKind(el);
        return kind === 'check' || kind === 'radio' ? kind : 'button';
      }
      case 'input':
        switch (typeOf(el)) {
          case 'hidden': return null;
          case 'button': case 'submit': case 'reset': case 'image': return 'button';
          case 'checkbox': return 'check';
          case 'radio': return 'radio';
          default: return 'field';
        }
      case 'textarea': return 'area';
      case 'select': return 'select';
      case 'summary': {
        const parent = parentNode(el);
        if (parent && isElement(parent) && tag(parent) === 'details' && summaryOf(parent) === el) {
          return 'other';
        }
        break;
      }
    }
    if (isEditor(el)) return 'area';
    return roleKind(el) ?? (pressables.has(el) || isCard(el) ? 'other' : null);
  };
  // What the page says can be dragged, as a card on a board. There may be other
  // things to press in it.
  const isCard = (el) => attr(el, 'draggable') === 'true' && isHtml(el) && !HOLDERS.has(tag(el)) && PLAIN.has(roleOf(el));

  // What a person sees they can press though it does not say what it is: it has
  // the hand for a pointer, or the keyboard stops at it. `render` finds them.
  const pressables = new WeakSet();
  let looked = []; // The same as a list, of weak references.
  // These stand for something else, or hold what can be pressed.
  const HOLDERS = new Set([
    'html', 'body', 'main', 'section', 'nav', 'form', 'table', 'thead', 'tbody', 'tfoot', 'tr', 'ul', 'ol', 'dl', 'pre', 'code',
    'label', 'iframe', 'object', 'video', 'audio', 'details', 'fieldset',
  ]);
  // Roles that say where something stands, and not that it can be pressed.
  const PLAIN = new Set([
    '', 'presentation', 'none', 'generic', 'img', 'gridcell', 'cell', 'row', 'listitem', 'article', 'group', 'region', 'heading',
  ]);
  const isIcon = (el) => {
    const { width, height } = box(el);
    return Math.min(width, height) >= 8 && Math.max(width, height) <= 80;
  };
  const tabbed = (el) => /^\s*\d+\s*$/.test(attr(el, 'tabindex') ?? '');
  const pressable = (el) => {
    if (!isHtml(el) || HOLDERS.has(tag(el)) || !PLAIN.has(roleOf(el))) return false;
    const style = styleOf(el);
    const inner = shadowRoot(el);
    if ([...findAll(el, CANDIDATES), ...(inner ? findInShadow(inner, CANDIDATES) : [])].some((n) => kindOf(n))) return false;
    const said = words(el, false, MOST_CARD) || attr(el, 'aria-label') || attr(el, 'title') || '';
    if (said.length > MOST_CARD) return false;
    // Without a word it is a picture to press, as an arrow or a cross is.
    if (!/[\p{L}\p{N}]/u.test(said)) return style.cursor === 'pointer' && isIcon(el);
    // One that scrolls has the keyboard for that.
    return style.cursor === 'pointer' || !/auto|scroll/.test(style.overflowX + style.overflowY);
  };
  const isPressable = (el) => {
    if (!pressables.has(el)) looked.push(new WeakRef(el));
    pressables.add(el);
  };
  // `el` is the outermost with the hand. When there are other elements to
  // press in it, as in a line of a list of mails, the first words beside them
  // stand for it.
  const findPressable = (el) => {
    if (pressable(el)) return isPressable(el);
    if (tag(el) === 'label' || isPage(el)) return;
    const all = walkerOf(document, el, 1, (n) => {
      if (pressables.has(n) && visible(n)) return 1; // Found before: no other one then.
      if (kindOf(n) || SILENT.has(tag(n)) || tag(n) === 'label' || attr(n, 'aria-hidden') === 'true') return 2; // Nor what is in it.
      return pressable(n) && visible(n) && styleOf(n).cursor === 'pointer' ? 1 : 3;
    });
    const first = all.nextNode();
    if (first) isPressable(first);
  };

  const disabled = (el) => matches(standsFor(el) ?? el, ':disabled') || attr(el, 'aria-disabled') === 'true';

  // Whether the element is laid out where a person can see it.
  const visible = (el) => {
    const style = styleOf(el);
    if (style.visibility !== 'visible') return false;
    if (style.display !== 'contents' && clientRects(el).length === 0) return false;
    for (let child = el, up = parentOf(el); up; child = up, up = parentOf(up)) {
      if (tag(up) === 'details' && !hasAttr(up, 'open') && summaryOf(up) !== child) return false;
      const over = styleOf(up);
      if (over.display === 'none' || over.contentVisibility === 'hidden') return false;
    }
    return true;
  };

  // Fields that held a password once stay secret, also after a "show
  // password" button turned them into plain text fields.
  const secrets = new WeakSet();
  const TOGGLES = new Set([
    'button', 'checkbox', 'color', 'file', 'hidden', 'image', 'radio', 'range', 'reset', 'submit',
  ]);
  // A text field drawn as dots is a password's to whoever looks at it.
  const dotted = (el) => !(tag(el) === 'input' && TOGGLES.has(typeOf(el)))
    && !['', 'none'].includes(styleOf(el).getPropertyValue('-webkit-text-security'));
  const secret = (el) => {
    if (tag(el) !== 'input' && tag(el) !== 'textarea') return false;
    if (typeOf(el) === 'password' || dotted(el)
      || (tag(el) === 'input' && /\b(current|new)-password\b/i.test(attr(el, 'autocomplete') ?? ''))) {
      secrets.add(el);
    }
    return secrets.has(el);
  };

  // `by`: what names the address, which may be in a page inside this one.
  const absolute = (url, by = document) => {
    try {
      return new URL(url, baseUrl(by)).href;
    } catch {
      return plain(url).trim();
    }
  };

  // --- Numbers ----------------------------------------------------------

  const byNumber = new Map();
  const numbers = new WeakMap();
  let unused = 0; // The next number, once a snapshot has said where to start.

  const number = (el) => {
    let id = numbers.get(el);
    if (id === undefined) {
      id = unused++;
      numbers.set(el, id);
      byNumber.set(id, new WeakRef(el));
    }
    return id;
  };

  // What each submit button was last said to send, so that it cannot send
  // something else once the person has agreed. An element last said to
  // submit nothing has no entry here, and none outlives a press.
  const described = new WeakMap();

  const STALE = Symbol('stale');
  const element = (id) => {
    const el = byNumber.get(id)?.deref();
    if (!el || !inPage(el)) {
      byNumber.delete(id);
      if (el) {
        numbers.delete(el);
        described.delete(el);
      }
      throw STALE;
    }
    return el;
  };

  // --- Names and values -------------------------------------------------

  const SILENT = new Set(['script', 'style', 'noscript', 'template', 'head', 'datalist']);
  const CONTROLS = new Set(['input', 'select', 'textarea']);

  // The words written in a drawing, such as a chart.
  const MOST_DRAWN = 600;
  const drawnIn = (svg) => {
    const texts = [...findAll(svg, 'text')].slice(0, 200)
      .filter((el) => localName(el) === 'text' && styleOf(el).display !== 'none' && styleOf(el).visibility === 'visible')
      .map((el) => tidy(textIn(el)));
    return cut(texts.filter(Boolean).join(' '), MOST_DRAWN);
  };

  // The words an element shows, without the values of fields inside it.
  // `names`: it is there to name another, which it does hidden as well.
  // `most`: about how many characters are enough. `leaves`: what has such a style
  // or is such an element is left out, with all in it.
  const words = (el, names = false, most = 4 * MOST_NAME, leaves = null) => {
    let out = '';
    const all = names && styleOf(el).visibility !== 'visible';
    // `shows`: whether text right here is visible.
    const walk = (node, shows) => {
      if (out.length > most) return;
      if (nodeType(node) === 3) {
        if (shows) out += seenOf(node.data);
        return;
      }
      if (!isElement(node)) return;
      const name = tag(node);
      if (SILENT.has(name) || CONTROLS.has(name)) return;
      if (node !== el && (isEditor(node) || attr(node, 'aria-hidden') === 'true')) return;
      const style = styleOf(node);
      if (leaves?.(style, node) || (style.display === 'none' && !(names && node === el))) return;
      shows = all || style.visibility === 'visible';
      if (name === 'img') {
        if (shows) out += ` ${attr(node, 'alt') ?? ''} `;
        return;
      }
      if (localName(node) === 'svg') {
        const label = attr(node, 'aria-label') ?? findAll(node, 'title')[0]?.textContent ?? '';
        if (shows) out += ` ${label} `;
        return;
      }
      const apart = style.display !== 'inline' && style.display !== 'contents';
      if (apart || name === 'br') out += ' ';
      if (name === 'sup' && /\d$/.test(out) && /^\s*\d/.test(textIn(node))) out += '^';
      const from = out.length;
      for (const child of childrenOf(node)) walk(child, shows);
      if (['s', 'del', 'strike'].includes(name) && out.slice(from).trim()) out = `${out.slice(0, from)}~~${out.slice(from).trim()}~~`;
      if (apart) out += ' ';
    };
    walk(el, true);
    return tidy(out);
  };

  // Where a link without a name leads, short: what a query says is for the
  // site. Nothing for one that leads nowhere by itself.
  const leadsTo = (el) => {
    const href = (attr(el, 'href') ?? '').trim();
    if (href === '' || href === '#') return '';
    if (href.startsWith('#')) return `link to ${cut(tidy(href), MOST_PLACE)}`;
    let url;
    try {
      url = new URL(href, baseUrl(el));
    } catch {
      return `link to ${cut(tidy(href), MOST_PLACE)}`;
    }
    if (['javascript:', 'data:', 'blob:'].includes(url.protocol)) return '';
    let path = url.pathname;
    try {
      path = decodeURI(path);
    } catch {
      // It stays as it is written.
    }
    const web = ['http:', 'https:'].includes(url.protocol);
    const place = tidy(web ? url.host + (path === '/' ? '' : path) : url.protocol + path);
    return `link to ${cut(url.search ? `${place}…` : place, MOST_PLACE).replace(/…+$/, '…')}`;
  };

  const nameOf = (el) => nameBy(el, words);
  // The same with what `say` makes of an element, as `words` does. `typed`: whether
  // one is a field or in one, whatever that is made of: nothing in it is a name.
  const nameBy = (el, say, typed = null) => {
    const name = tag(el);
    const kind = kindOf(el);
    const tries = [
      () => attr(el, 'aria-label'),
      () => (attr(el, 'aria-labelledby') ?? '').split(/\s+/).filter(Boolean).slice(0, 8)
        .map((id) => byId(ownerDocument(el), id)).filter(Boolean).map((by) => say(by, true)).join(' '),
      () => (CONTROLS.has(name) || typed?.(el) ? [...(el.labels ?? [])].map((by) => say(by, true)).join(' ') : ''),
      () => {
        if (name === 'input' && kind === 'button') {
          const type = typeOf(el);
          if (type === 'image') return attr(el, 'alt');
          return el.value || { submit: 'Submit', reset: 'Reset' }[type];
        }
        return CONTROLS.has(name) || isEditor(el) || roleOf(el) === 'textbox' ? '' : say(el);
      },
      () => attr(el, 'placeholder') ?? attr(el, 'aria-placeholder'),
      () => attr(el, 'title'),
      () => attr(standsFor(el) ?? el, 'aria-label'),
      () => (CONTROLS.has(name) ? attr(el, 'name') : ''),
      // A picture to press often has its name only in what draws it.
      () => (CONTROLS.has(name) || isEditor(el) ? '' : [...findAll(el, '[aria-label],[title]')].slice(0, 8)
        .filter((by) => attr(by, 'aria-hidden') !== 'true' && !kindOf(by) && !typed?.(by)).map((by) => attr(by, 'aria-label') ?? attr(by, 'title')).find((said) => tidy(said)) ?? ''),
      () => (kind === 'link' ? leadsTo(el) : ''),
    ];
    for (const attempt of tries) {
      const found = tidy(attempt() ?? '');
      if (found) return cut(found, MOST_NAME);
    }
    return '';
  };

  // What the page itself calls the picture of something without a name. Only
  // words that say what it is for: nobody sees these, and most say how it looks.
  const ICONS = new Set(('account add attach avatar back bell bookmark calendar camera cart chat clear close code collapse copy delete '
    + 'dismiss download drive dropbox edit ellipsis expand facebook filter forward fullscreen github google hamburger heart help home info '
    + 'information instagram language like line link linkedin location lock login logout mail map menu mic minus moon more next notification '
    + 'pause pencil phone pin play plus prev previous print profile question redo refresh reload remove reply rotate save search send '
    + 'settings share sort star sun theme trash twitter undo upload user video volume wishlist world youtube zoom').split(' '));
  const iconOf = (el) => {
    for (const by of [el, ...findAll(el, 'i,svg,use,img,span')].slice(0, 6)) {
      const said = ['class', 'id', 'data-icon', 'data-testid', 'href'].map((name) => (name === 'href' && tag(by) !== '' ? '' : attr(by, name) ?? ''));
      const found = said.join(' ').slice(0, 400).replace(/([a-z])([A-Z])/g, '$1 $2').toLowerCase().split(/[^a-z]+/).filter((word) => ICONS.has(word));
      if (found.length > 0) return [...new Set(found)].slice(0, 2).join(' ');
    }
    return '';
  };

  const checked = (el) => {
    const by = standsFor(el) ?? el;
    return tag(by) === 'input' ? by.checked : attr(by, 'aria-checked') === 'true';
  };

  // What a field holds, as plain text; null for what holds nothing, and
  // for a password.
  const valueOf = (el) => {
    if (secret(el)) return null;
    switch (kindOf(el)) {
      case 'check':
      case 'radio': return String(checked(el));
      case 'select':
        return [...el.selectedOptions].map((o) => tidy(o.text)).join(', ');
      case 'field':
      case 'area':
        if (tag(el) === 'input' && typeOf(el) === 'file') {
          return [...el.files].map((f) => plain(f.name)).join(', ');
        }
        if (CONTROLS.has(tag(el))) return plain(el.value);
        // Some editors hold the place of a text with what shows nothing.
        return legible(innerText(el)).trim();
      default: {
        if (!['slider', 'spinbutton'].includes(roleOf(el))) return null;
        const now = attr(el, 'aria-valuetext') ?? attr(el, 'aria-valuenow');
        return now === null ? null : plain(now);
      }
    }
  };
  const holdsSecret = (el) => secret(el) && el.value !== '';

  const says = (el, name) => (attr(el, name) ?? '').trim().toLowerCase();
  // What a person sees an element be that no word of it tells, only when it is
  // so. `src/webfind.rs` knows these words too.
  const chosenOf = (el) => [
    says(el, 'aria-selected') === 'true' && 'selected',
    !['', 'false'].includes(says(el, 'aria-current')) && 'current',
  ].filter(Boolean);
  const refused = (el) => {
    if (!['', 'false'].includes(says(el, 'aria-invalid'))) return true;
    if (!CONTROLS.has(tag(el))) return false;
    try {
      return matches(el, ':user-invalid'); // Not before the person or an agent was in it.
    } catch {
      return false;
    }
  };
  const statesOf = (el) => {
    const parent = tag(el) === 'summary' ? parentNode(el) : null;
    const open = parent && isElement(parent) && tag(parent) === 'details'
      ? String(hasAttr(parent, 'open')) : says(el, 'aria-expanded');
    const pressed = says(el, 'aria-pressed');
    return [
      open === 'true' ? 'expanded' : open === 'false' && 'collapsed',
      pressed === 'true' ? 'pressed' : pressed === 'mixed' && 'partly pressed',
      refused(el) && 'invalid',
      ...chosenOf(el),
    ].filter(Boolean);
  };
  const inBrackets = (states) => (states.length > 0 ? ` (${states.join(', ')})` : '');

  // --- The page as text -------------------------------------------------

  // Collects text with its line breaks; breaks and spaces wait until there
  // is something to put after them.
  class Writer {
    constructor(most) {
      this.most = most;
      this.parts = [];
      this.length = 0;
      this.gap = 0;
      this.space = false;
      this.lead = ''; // `- ` or `## `, written with the first words after it.
      this.full = false;
      this.open = ''; // What it ends with, when that may become a mark.
    }
    raw(s) {
      if (this.full) return;
      if (this.length + s.length > this.most) {
        s = s.slice(0, this.most - this.length).replace(/[\ud800-\udbff]$/, '');
        this.full = true;
      }
      this.parts.push(s);
      this.length += s.length;
      this.open = OPEN.exec(this.open + s)?.[0] ?? '';
    }
    lines(n) {
      if (!this.lead) this.gap = Math.max(this.gap, n);
    }
    put(s) {
      if (this.length > 0) {
        if (this.gap > 0) this.raw('\n'.repeat(this.gap));
        else if (this.space) this.raw(' ');
      }
      if (this.lead) this.raw(this.lead);
      this.gap = 0;
      this.space = false;
      this.lead = '';
      this.raw(s);
    }
    text(s) {
      const body = legible(s).replace(/\s+/g, ' ');
      if (body.startsWith(' ')) this.space = true;
      let inner = body.trim();
      if (!inner) return;
      // Nor may a mark come together from pieces of text.
      const flat = this.gap === 0 && !this.space && !this.lead;
      if (flat && this.open && OPENED.test(this.open + inner)) inner = ` ${inner}`;
      this.put(inner);
      this.space = body.endsWith(' ');
    }
    // Writes `mark` and what `inside` does; `short` in its place when what
    // follows starts by saying all of `name` again.
    marked(mark, short, name, inside) {
      this.put(mark);
      const at = this.parts.length;
      const cutOff = this.full;
      this.space = true;
      inside();
      if (cutOff || !name) return;
      let after = '';
      for (let i = at; i < this.parts.length && after.length < 4 * MOST_CARD; i++) after += this.parts[i];
      const bare = (s) => s.replace(/\[e\d+|\(image:|[^\p{L}\p{N}]/gu, '');
      if (bare(name) === '' || !bare(after).startsWith(bare(name))) return;
      this.parts[at - 1] = short;
      this.length += short.length - mark.length;
    }
    // Runs `inside` with `lead` before its first words; without words it leaves nothing.
    led(lead, inside) {
      const before = this.lead;
      const length = this.length;
      this.lead += lead;
      inside();
      if (this.length === length) this.lead = before;
    }
    done() {
      return this.parts.join('');
    }
  }

  const bare = (s) => s.toLowerCase().replace(/[^\p{L}\p{N}]/gu, '');
  const FAR = new Set(['p', 'ul', 'ol', 'dl', 'table', 'blockquote', 'figure', 'form', 'hr']);
  const CANDIDATES = 'a[href],button,input,textarea,select,summary,label,[contenteditable],[role],[draggable=true]';

  // Walks what a person can see below `start`. `numbering`: elements
  // without a number get one. `turns`: the elements at which what `read --main`
  // gives begins (true) or stops (false), until their end (see `mainTurns`).
  const render = (start, numbering, most, turns = null) => {
    const seen = {
      elements: [], more: 0, fresh: [], tables: 0, code_blocks: 0, forms: 0, over: false, noted: [], retold: [],
    };
    const whole = new Writer(most);
    // A piece put together apart and too long for the page: that is seen
    // once it is put in.
    const piece = () => new Writer(most + 1);
    // The parts of `whole` that are the main content, from and to.
    const taken = [];
    const reached = new Set();
    let taking = false;
    let since = 0;
    // Whether what is around has the hand for a pointer, or can be pressed.
    const around = start && parentOf(start);
    let pointed = Boolean(around) && styleOf(around).cursor === 'pointer';
    const turnTo = (to) => {
      if (to === taking) return;
      const at = whole.parts.length;
      if (to) since = at;
      else if (at > since) taken.push([since, at]);
      taking = to;
    };

    // The mark of an element, with `card` for its name when that says more.
    const note = (el, kind, card = '') => {
      let id = numbers.get(el);
      if (id === undefined && numbering) {
        id = number(el);
        seen.fresh.push(id);
      }
      const name = nameOf(el);
      if (numbering) seen.noted.push({ el, kind, name });
      const value = valueOf(el);
      if (seen.elements.length >= MOST_ELEMENTS) seen.more++;
      else seen.elements.push({
        id: id ?? 0,
        kind,
        name,
        value: value === null ? null : cut(value, MOST_VALUE),
        href: kind === 'link' && hasAttr(el, 'href') ? absolute(attr(el, 'href')) : null,
        password: secret(el),
      });
      const word = { field: 'field', area: 'field', select: 'select', check: 'check', radio: 'radio' }[kind];
      const held = value === null ? (holdsSecret(el) ? '(not shown)' : '') : cut(tidy(value), MOST_VALUE);
      const state = inBrackets(statesOf(el));
      const marked = (as) => {
        const label = [id === undefined ? '' : `e${id}`, word ?? '', as].filter(Boolean).join(' ');
        return `[${label}${held ? `: ${held}` : ''}${state}]`;
      };
      const icon = card || name ? '' : iconOf(el);
      return { mark: marked(card || name || (icon && `(icon: ${icon})`)), short: marked('…'), name };
    };

    const code = (el, out) => {
      seen.code_blocks++;
      const body = legible(isHtml(el) ? innerText(el) : el.textContent).replace(/^\n+|\s+$/g, '');
      // Marks would break the code, so what can be pressed in it comes after it.
      const marks = [];
      const aside = new Writer(0);
      for (const child of childrenOf(el)) walk(child, aside, true, 0, marks);
      if (body) {
        let fence = '```';
        while (body.includes(fence)) fence += '`';
        out.lines(2);
        out.put(`${fence}\n${body}\n${fence}`);
        out.lines(2);
      }
      if (marks.length > 0) {
        out.lines(1);
        out.put(marks.join(' '));
        out.lines(2);
      }
    };

    const row = (el, out, depth, marks) => {
      const cells = childrenOf(el)
        .filter((c) => isElement(c) && ['td', 'th'].includes(tag(c)))
        .filter((c) => styleOf(c).display !== 'none' && attr(c, 'aria-hidden') !== 'true')
        .map((c) => {
          const cell = piece();
          walk(c, cell, true, depth, marks);
          return cell.done().replace(/\s+/g, ' ');
        });
      if (cells.some(Boolean)) {
        out.lines(1);
        out.put(cells.join(' | ') + inBrackets(chosenOf(el)));
        out.lines(1);
      }
    };

    // `shows`: whether text right here is visible. `depth`: lists around
    // this. `marks`: also collects the marks of elements.
    const walk = (node, out, shows, depth, marks) => {
      if (whole.full) return;
      const to = out === whole ? turns?.get(node) : undefined;
      if (to === undefined) {
        step(node, out, shows, depth, marks);
        return;
      }
      const was = taking;
      reached.add(node);
      turnTo(to);
      step(node, out, shows, depth, marks);
      turnTo(was);
    };
    const step = (node, out, shows, depth, marks) => {
      if (nodeType(node) === 3) {
        if (shows) out.text(node.data);
        return;
      }
      if (!isElement(node) || node === mark?.host) return;
      const name = tag(node);
      if (SILENT.has(name)) return;
      if (attr(node, 'aria-hidden') === 'true' || hasAttr(node, 'inert')) return;
      const style = styleOf(node);
      if (style.display === 'none') return;
      shows = style.visibility === 'visible';
      const inline = style.display === 'contents' || style.display === 'inline';
      const laidOut = style.display === 'contents' || clientRects(node).length > 0;

      let kind = kindOf(node);
      const hand = style.cursor === 'pointer';
      const card = kind === 'other' && isCard(node);
      if ((kind === null || card) && !pointed && shows && laidOut && (hand || tabbed(node))) {
        if (hand) findPressable(node);
        else if (pressable(node)) isPressable(node);
        kind = kindOf(node);
      } else if (!hand && pressables.has(node) && !tabbed(node)) {
        pressables.delete(node); // It is only text now.
        kind = kindOf(node);
      }
      // What keeps the focus in a dialog is there for nobody to see.
      if (kind && !CONTROLS.has(name) && nameOf(node) === '' && laidOut) {
        const { width, height } = box(node);
        if (width <= 1 && height <= 1 && childrenOf(node).length === 0) return;
      }
      const was = pointed;
      pointed = hand || (kind !== null && !(card && !pressables.has(node)));
      put(node, out, shows, depth, marks, { name, style, inline, laidOut, kind });
      pointed = was;
    };
    const put = (node, out, shows, depth, marks, { name, style, inline, laidOut, kind }) => {
      const count = () => {
        if (name === 'table') seen.tables++;
        else if (name === 'form') seen.forms++;
      };
      const apart = () => {
        if (FAR.has(name)) out.lines(2);
        else if (name === 'br') out.lines(1);
        else if (!inline) {
          if (style.display.startsWith('inline')) out.space = true;
          else out.lines(1);
        }
      };

      if (kind && shows && laidOut) {
        if (!disabled(node)) {
          const content = !CONTROLS.has(name) && !isEditor(node);
          const own = standsFor(node);
          const nested = content
            && ([...findAll(node, CANDIDATES)].some((n) => n !== own && kindOf(n)) || shadowRoot(node) !== null);
          const all = content ? words(node, false, 4 * MOST_CARD) : '';
          // The words of a card are its name, and are told once: in the mark
          // when they fit there, else after it.
          const card = !nested && all.length > MOST_NAME && all.length <= MOST_CARD
            && nameOf(node) === cut(all, MOST_NAME);
          const made = note(node, kind, card ? all : '');
          apart();
          marks?.push(made.mark);
          // Some are called something else than what they show.
          const more = nested || (all.length > MOST_NAME && !card)
            || (content && !card && bare(all) !== '' && !bare(made.name).includes(bare(all)));
          const level = /^h([1-6])$/.exec(name)?.[1] ?? (roleOf(node) === 'heading' ? /^\s*([1-6])/.exec(attr(node, 'aria-level') ?? '')?.[1] ?? '2' : null);
          if (level) out.lines(2);
          out.led(level ? `${'#'.repeat(level)} ` : name === 'li' && pressables.has(node) ? '- ' : '', () => {
            if (!more) return out.put(made.mark);
            out.marked(made.mark, made.short, made.name, () => {
              for (const child of childrenOf(node)) walk(child, out, shows, depth, marks);
            });
          });
          if (level) out.lines(2);
          apart();
          return;
        }
        if (CONTROLS.has(name)) {
          // Not one the agent can use, but a person reads it too.
          const value = valueOf(node);
          apart();
          out.text([nameOf(node), value ?? ''].filter(Boolean).join(': '));
          out.space = true;
          out.put('(disabled)');
          apart();
          return;
        }
      }
      if (CONTROLS.has(name)) return;

      count();
      if (style.contentVisibility === 'hidden') return;
      const inside = (deeper = depth) => {
        const before = out.length;
        for (const child of childrenOf(node)) walk(child, out, shows, deeper, marks);
        if (!shows || !laidOut) return;
        // One that has a kind got here because it is disabled.
        const states = kind ? ['disabled', ...statesOf(node)] : chosenOf(node);
        if (states.length === 0) return;
        if (kind && out.length === before) out.text(nameOf(node));
        if (out.length === before) return;
        out.gap = 0;
        out.space = true;
        out.put(inBrackets(states).trim());
        out.space = true;
      };

      if (localName(node) === 'svg') {
        if (!shows) return;
        const said = tidy(attr(node, 'aria-label') ?? '');
        out.text(said);
        const drawn = drawnIn(node);
        if (drawn && !said.includes(drawn)) {
          out.space = true;
          out.text(drawn);
          out.space = true;
        }
        return;
      }
      switch (name) {
        case 'sup':
          // Not the next digit of the number before it.
          if (shows && !out.space && out.gap === 0 && /\d$/.test(out.parts.at(-1) ?? '') && /^\s*\d/.test(textIn(node))) out.text('^');
          break;
        case 's': case 'del': case 'strike': {
          const line = piece();
          for (const child of childrenOf(node)) walk(child, line, shows, depth, marks);
          const gone = line.done().replace(/\s+/g, ' ');
          if (gone) out.put(`~~${gone}~~`);
          return;
        }
        case 'img': {
          const alt = tidy(attr(node, 'alt') ?? '');
          if (alt && shows && laidOut) out.put(`(image: ${cut(alt, 200)})`);
          return;
        }
        case 'iframe':
        case 'frame': {
          const size = box(node);
          if (shows && size.width >= 50 && size.height >= 50) {
            out.lines(1);
            // One that is written out in this page has no address.
            const src = hasAttr(node, 'srcdoc') ? '' : (attr(node, 'src') ?? '').trim();
            out.put(`(a page inside this one, not read${src ? `: ${cut(plain(absolute(src)), 200)}` : ''})`);
            out.lines(1);
          }
          return;
        }
        case 'canvas': case 'video': case 'audio': case 'embed':
          return;
        case 'object':
          // What stands in it shows only when what it names does not. Some
          // pages put a link in a link that way.
          if (![...childNodes(node)].some((n) => isElement(n) && clientRects(n).length > 0)) return;
          break;
        case 'pre':
          if (shows) code(node, out);
          return;
        case 'details':
          if (!hasAttr(node, 'open')) {
            const summary = summaryOf(node);
            out.lines(1);
            if (summary) walk(summary, out, shows, depth, marks);
            out.lines(1);
            return;
          }
          break;
        case 'tr':
          // Tables that only lay the page out hold other tables: those read as blocks.
          if (findAll(node, 'table').length === 0) {
            row(node, out, depth, marks);
            return;
          }
          break;
        case 'li':
          out.lines(1);
          out.led(`${'  '.repeat(Math.min(Math.max(depth - 1, 0), 8))}- `, () => inside());
          out.lines(1);
          return;
        case 'ul':
        case 'ol':
          out.lines(depth > 0 ? 1 : 2);
          inside(depth + 1);
          out.lines(depth > 0 ? 1 : 2);
          return;
      }
      const heading = /^h([1-6])$/.exec(name)?.[1]
        ?? (roleOf(node) === 'heading' ? attr(node, 'aria-level') ?? '2' : null);
      if (heading !== null) {
        const level = Math.min(Math.max(parseInt(heading, 10) || 2, 1), 6);
        // One line, whatever is laid out inside.
        const line = piece();
        for (const child of childrenOf(node)) walk(child, line, shows, depth, marks);
        const words = line.done().replace(/\s+/g, ' ');
        if (words) {
          out.lines(2);
          out.led(`${'#'.repeat(level)} `, () => out.put(words));
          out.lines(2);
        }
        return;
      }
      apart();
      inside();
      apart();
    };

    if (start) walk(start, whole, true, 0, null);
    seen.over = whole.full;
    seen.text = whole.done();
    if (numbering) seen.retold = tellAll(seen.noted);
    if (turns) {
      // One that is not in the text on its own, as within a row of a table:
      // where it stands is not known.
      const lost = [...turns].some(([el, to]) => to && !reached.has(el) && visible(el));
      let [at, length] = [0, 0];
      const lengthTo = (part) => {
        for (; at < part; at++) length += whole.parts[at].length;
        return length;
      };
      seen.main = lost || whole.full ? null : taken.map(([from, to]) => [lengthTo(from), lengthTo(to)]);
    }
    return seen;
  };

  // --- The main content --------------------------------------------------

  const MENUS = 'nav,[role="navigation"]';
  const SIDES = 'aside,[role="complementary"],footer,[role="contentinfo"]';
  const DIALOGS = 'dialog[open],[role="dialog"],[role="alertdialog"],[aria-modal="true"],[role="alert"]';

  // Where the main content begins and stops, for `render`: the page's one
  // `main`, else its one `article`, without the menus, and the side columns and
  // footers in which nothing can be filled in or pressed, and with all that
  // lies over it. Null for a page that does not tell.
  const mainTurns = () => {
    const outermost = (selector) => {
      // In the order of the page: what one is in comes before it.
      let last = null;
      return [...findInPage(document, selector)].filter(visible).filter((el) => {
        if (last && within(el, last)) return false;
        last = el;
        return true;
      });
    };
    let mains = outermost('main,[role="main"]');
    if (mains.length === 0) mains = outermost('article,[role="article"]');
    if (mains.length !== 1) return null;
    const [main] = mains;
    const turns = new Map([[main, true]]);
    for (const el of findAll(main, MENUS)) turns.set(el, false);
    for (const el of findAll(main, SIDES)) {
      if (![...findAll(el, CANDIDATES)].some((n) => !['link', null].includes(kindOf(n)))) turns.set(el, false);
    }
    for (const el of findInPage(document, DIALOGS)) if (visible(el)) turns.set(el, true);
    // Many dialogs do not say that they are one: whatever is laid over the page.
    const { left, top, width, height } = shownPart();
    const area = box(main);
    for (const [x, y] of [[0.5, 0.5], [0.5, 0.25], [0.5, 0.75], [0.25, 0.5], [0.75, 0.5]]) {
      const at = [left + width * x, top + height * y];
      // Only over the main content itself: a column beside it lies over nothing.
      if (at[0] < area.left || at[0] > area.right || at[1] < area.top || at[1] > area.bottom) continue;
      const first = hit(...at)?.el;
      if (!first || within(first, main)) continue;
      let over = null;
      for (let el = first; el && !within(main, el); el = parentOf(el)) {
        if (ownerDocument(el) === document && ['fixed', 'absolute'].includes(styleOf(el).position)) over = el;
      }
      if (over) turns.set(over, true);
    }
    return turns;
  };
  const textBelow = (node) => {
    const { text, over } = render(node, false, MOST_TEXT);
    return over ? `${text}\n\n(cut here: it has more than ${MOST_TEXT} characters)` : text;
  };

  // --- Forms ------------------------------------------------------------

  // The element that acts when `el` is clicked: a click on something inside
  // a button, a link or a label is a click on that.
  const acting = (el) => {
    for (let node = el; node; node = parentOf(node)) {
      const name = tag(node);
      if (name === 'button' || name === 'input') return node;
      if ((name === 'a' || name === 'area') && hasAttr(node, 'href')) return node;
      if (name === 'label' && node.control) return node.control;
    }
    return el;
  };

  // How much of an element shows through: its own and what it is in.
  const opacityOf = (el) => {
    let seen = 1;
    for (let up = el; up; up = parentOf(up)) seen *= Number(styleOf(up).opacity);
    return seen;
  };

  // Whether a person looking at the page could see this field.
  const seenField = (el) => {
    if (!visible(el)) return false;
    if (['checkbox', 'radio', 'file'].includes(typeOf(el))) return true; // Often drawn by the page instead.
    const { width, height, right, bottom } = box(el);
    const { scrollX, scrollY } = viewOf(el) ?? window;
    return width > 2 && height > 2 && right + scrollX > 0 && bottom + scrollY > 0
      && opacityOf(el) > 0.05;
  };

  const submits = (el) =>
    ['button', 'input'].includes(tag(el)) && ['submit', 'image'].includes(typeOf(el)) && Boolean(el.form);

  // Where `form` goes when `button` sends it, or none does.
  const goesTo = (form, button) => {
    // An empty one of the button counts too: the form goes to the page itself.
    const action = ((button && attr(button, 'formaction')) ?? attr(form, 'action') ?? '').trim();
    return {
      action: action ? absolute(action, form) : (viewOf(form) ?? window).location.href,
      method: button && hasAttr(button, 'formmethod') ? button.formMethod : formMethod(form),
    };
  };

  // What pressing `button` sends, or null when it submits nothing.
  const submission = (button) => (submits(button) ? sending(button.form, button) : null);

  // What `form` sends, by `button` or, when that is null, by none.
  const sending = (form, button) => {
    const fields = [];
    const add = (el, sent, value) => {
      const hidden = !seenField(el);
      const password = secret(el);
      // The page chose the label: the name it is sent under is told as well.
      const label = hidden ? '' : nameOf(el);
      const under = tidy(sent);
      const both = label && under && label.toLowerCase() !== under.toLowerCase();
      fields.push({
        id: numbers.get(el) ?? null,
        name: (both ? `${label} (${under})` : label || under) || '(no name)',
        value: password ? '' : shown(value),
        hidden,
        password,
      });
    };
    const all = [...formElements(form)];
    // The browser sends an image button too, though the form does not list it.
    if (button && !all.includes(button)) all.push(button);
    for (const el of all) {
      const kind = tag(el);
      const sent = attr(el, 'name') ?? '';
      if (['fieldset', 'output', 'object'].includes(kind) || matches(el, ':disabled')) continue;
      if (matches(el, 'datalist *')) continue;
      const type = CONTROLS.has(kind) || kind === 'button' ? typeOf(el) : '';
      if (['submit', 'image', 'button', 'reset'].includes(type)) {
        if (el !== button) continue;
        if (type === 'image') {
          add(el, sent ? `${sent}.x, ${sent}.y` : 'x, y', 'where it is pressed');
        } else if (sent) {
          add(el, sent, el.value);
        }
        continue;
      }
      if (type === 'checkbox' || type === 'radio') {
        if (el.checked && sent) add(el, sent, el.value);
      } else if (kind === 'select') {
        for (const option of el.selectedOptions) {
          if (sent && !matches(option, ':disabled')) add(el, sent, option.value);
        }
      } else if (type === 'file') {
        if (sent) add(el, sent, [...el.files].map((f) => f.name).join(', '));
      } else if (kind === 'input' || kind === 'textarea') {
        // Without a name the browser leaves it out, but the page's script may send it.
        if (sent || el.value !== '') add(el, sent, el.value);
        const direction = attr(el, 'dirname');
        if (sent && direction) {
          fields.push({
            id: null, name: tidy(direction), value: styleOf(el).direction, hidden: true, password: false,
          });
        }
      } else {
        add(el, sent, '(a value only the page can read)');
      }
    }
    return { ...goesTo(form, button), fields };
  };

  // The first button of `form` that submits it, also one that is hidden or
  // cannot be pressed: Return in a field of the form presses that one.
  const firstButton = (form) => {
    const top = rootOf(form);
    // The form does not list its image buttons.
    const images = nodeType(top) === 9 ? findInPage(top, 'input') : nodeType(top) === 11 ? findInShadow(top, 'input') : [];
    return [...new Set([...formElements(form), ...images])]
      .filter((el) => submits(el) && el.form === form)
      .sort((a, b) => (position(a, b) & Node.DOCUMENT_POSITION_FOLLOWING ? -1 : 1))[0] ?? null;
  };

  // Whether what a press turns on and off is on; null for anything else.
  const isOn = (el) => {
    if (['check', 'radio'].includes(kindOf(el))) return checked(el);
    if (tag(el) === 'summary' && kindOf(el)) return hasAttr(parentNode(el), 'open');
    const pressed = says(el, 'aria-pressed');
    return pressed === 'true' ? true : pressed === 'false' ? false : null;
  };

  const targetOf = (el) => {
    const actor = acting(el);
    const isLink = ['a', 'area'].includes(tag(actor)) && hasAttr(actor, 'href');
    return {
      kind: kindOf(el) ?? 'other',
      name: nameOf(el),
      href: isLink ? absolute(attr(actor, 'href'), actor) : null,
      password: secret(el),
      submit: submission(actor),
      held: submits(actor) && heldBack(actor.form, actor),
      on: isOn(el),
    };
  };

  // --- What tells an element again -----------------------------------------

  // `src/webfit.rs` decides by this which element a step of a flow means.
  const MOST_SAME = 60; // Of one kind and name.
  const MOST_NEAR = 12;
  const MOST_ROW = 8; // Texts of a row.
  const contains = method(Node, 'contains');

  // An attribute the page's author gave, as far as one can see: none that a
  // program made up, which is another one the next time.
  const MADE = [
    /\d{3,}|[:«»]/, /^(?:ember|radix|react|mui|headlessui|yui|ext-gen|gwt|downshift|rc_|__)/i,
    /(?=[0-9a-f]*\d)(?=[0-9a-f]*[a-f])[0-9a-f]{6,}/i, /(?=[A-Za-z]*\d)(?=[a-z\d]*[A-Z])(?=[A-Z\d]*[a-z])[A-Za-z\d]{6,}/,
  ];
  const lasting = (value) => {
    const all = (value ?? '').trim();
    return all && all.length <= 60 && !MADE.some((made) => made.test(all)) ? tidy(all) : null;
  };

  const labelOf = (el) => cut(tidy(attr(el, 'aria-label')
    ?? (attr(el, 'aria-labelledby') ?? '').split(/\s+/).filter(Boolean).slice(0, 4)
      .map((id) => byId(ownerDocument(el), id)).filter(Boolean).map((by) => words(by, true)).join(' ')), MOST_NAME);

  const PLACES = {
    nav: 'navigation', main: 'main', aside: 'complementary', dialog: 'dialog', search: 'search',
    header: 'banner', footer: 'contentinfo', section: 'region',
  };
  const LANDMARKS = new Set([...Object.values(PLACES), 'alertdialog']);
  const landmarkOf = (el) => {
    for (let up = parentOf(el); up; up = parentOf(up)) {
      const role = roleOf(up) || (Object.hasOwn(PLACES, tag(up)) ? PLACES[tag(up)] : '');
      if (!LANDMARKS.has(role)) continue;
      const label = labelOf(up);
      if (label) return `${role} ${label}`;
      if (role !== 'region') return role;
    }
    return null;
  };

  // The group of fields it is in, else its form, as far as they are called
  // something.
  const formOf = (el) => {
    for (let up = parentOf(el); up; up = parentOf(up)) {
      const name = tag(up);
      const legend = name === 'fieldset' && [...childNodes(up)].find((n) => isElement(n) && tag(n) === 'legend');
      const called = legend ? cut(words(legend), MOST_NAME)
        : name === 'form' || ['form', 'group', 'radiogroup'].includes(roleOf(up)) ? labelOf(up) : '';
      if (called) return called;
      if (name === 'form') return lasting(attr(up, 'name')) ?? lasting(attr(up, 'id'));
    }
    return null;
  };

  // The last heading before it.
  const headingOf = (el, headings) => {
    for (let i = headings.length - 1; i >= 0; i--) {
      const at = position(headings[i], el);
      if (at & Node.DOCUMENT_POSITION_FOLLOWING && !(at & Node.DOCUMENT_POSITION_DISCONNECTED) && visible(headings[i])) {
        return cut(words(headings[i]), MOST_NAME) || null;
      }
    }
    return null;
  };

  // The texts in `block` but those of `el`, of fields and of buttons, one for
  // each line or cell.
  const textsIn = (block, el) => {
    const found = [];
    let [line, before] = ['', true];
    const end = () => {
      const text = cut(tidy(line), MOST_NAME);
      line = '';
      if (text) found.push({ text, column: null, before });
    };
    const walk = (node) => {
      if (found.length >= MOST_ROW) return;
      if (nodeType(node) === 3) {
        line += seenOf(node.data);
        return;
      }
      if (!isElement(node)) return;
      if (node === el) {
        end();
        before = false;
        return;
      }
      const name = tag(node);
      if (SILENT.has(name) || CONTROLS.has(name) || attr(node, 'aria-hidden') === 'true') return;
      const style = styleOf(node);
      if (style.display === 'none' || style.visibility !== 'visible') return;
      const kind = kindOf(node);
      if (kind && kind !== 'link' && !contains(node, el)) return;
      const apart = !['inline', 'contents'].includes(style.display) || name === 'br';
      if (apart) end();
      for (const child of childrenOf(node)) walk(child);
      if (apart) end();
    };
    for (const child of childrenOf(block)) walk(child);
    end();
    return found;
  };

  const isRow = (el) => ['tr', 'li', 'article'].includes(tag(el)) || ['row', 'listitem', 'article'].includes(roleOf(el));
  // What stands above the column of a cell.
  const columnOf = (cell) => {
    let table = parentOf(cell);
    while (table && tag(table) !== 'table') table = parentOf(table);
    const first = table && findFirst(table, 'tr');
    const above = first && !contains(first, cell) ? [...first.children][cell.cellIndex] : null;
    return above && tag(above) === 'th' ? cut(words(above), MOST_NAME) || null : null;
  };

  // Elements that are called the same: tells which part of the page has others
  // than `el` in it, without a look at each of them, which can be thousands.
  const crowdOf = (same) => {
    const held = new Map();
    for (const el of same) {
      for (let up = el; up; up = parentNode(up)) held.set(up, (held.get(up) ?? 0) + 1);
    }
    return { alone: same.length < 2, othersIn: (part, el) => (held.get(part) ?? 0) > (contains(part, el) ? 1 : 0) };
  };

  // The texts that tell the row or the card of `el` from those of the `crowd`:
  // a row of a table or a list, else the largest part of the page with none of
  // the others in it. With no others, just the nearest that has a text, and that
  // only for a button or a link with no field beside it: in a form the words
  // around are those of its fields, and a field has a label of its own.
  const rowsOf = (el, name, crowd) => {
    let row = null;
    for (let up = parentOf(el); up && !['nav', 'main', 'body'].includes(tag(up)); up = parentOf(up)) {
      if (isRow(up)) {
        row = up;
        break;
      }
    }
    const other = ({ text }) => text !== name;
    if (row && !crowd.othersIn(row, el)) {
      if (tag(row) !== 'tr') return textsIn(row, el).filter(other);
      let after = false;
      const cells = [...row.children].map((cell) => {
        const texts = textsIn(cell, el);
        const before = !after && (texts[0]?.before ?? true);
        after ||= contains(cell, el);
        return { text: cut(texts.map((t) => t.text).join(' '), MOST_NAME), column: columnOf(cell), before };
      });
      return cells.filter((t) => t.text && other(t)).slice(0, MOST_ROW);
    }
    const fields = 'input:not([type="hidden"]),select,textarea';
    if (crowd.alone && !['button', 'link'].includes(kindOf(el))) return [];
    let block = null;
    for (let up = parentOf(el); up && !isPage(up); up = parentOf(up)) {
      if (crowd.othersIn(up, el)) break;
      if (crowd.alone && [...findAll(up, fields)].some((field) => field !== el)) break;
      block = up;
      if (crowd.alone && textsIn(up, el).some(other)) return textsIn(up, el).filter(other);
    }
    return block && !crowd.alone ? textsIn(block, el).filter(other) : [];
  };

  // The words right before a field, which often are its label though nothing
  // says so.
  const wordsBefore = (el) => {
    for (let [node, n] = [el, 0]; node && n < 3; node = parentOf(node), n++) {
      for (let next = before(node); next; next = before(next)) {
        const text = nodeType(next) === 3 ? tidy(next.data) : isElement(next) && !SILENT.has(tag(next)) ? words(next) : '';
        if (text) return cut(text, MOST_NAME);
        if (isElement(next) && kindOf(next)) return null;
      }
    }
    return null;
  };

  const siteOf = (url) => {
    try {
      const { protocol, origin } = new URL(url);
      return ['http:', 'https:'].includes(protocol) ? origin : '';
    } catch {
      return '';
    }
  };
  // Where the form of a field or a button goes; null for what sends none.
  const sendsTo = (el) => {
    if (!CONTROLS.has(tag(el)) && tag(el) !== 'button') return null;
    if (!el.form || (kindOf(el) === 'button' && !submits(el))) return null;
    const { action, method: how } = goesTo(el.form, submits(el) ? el : null);
    return { to: siteOf(action), method: String(how) };
  };

  const headingsHere = () => [...findInPage(document, 'h1,h2,h3,h4,h5,h6,[role="heading"]')];
  const traitsOf = (el, crowd, headings) => {
    const kind = kindOf(el);
    const name = nameOf(el);
    const actor = acting(el);
    const isLink = ['a', 'area'].includes(tag(actor)) && hasAttr(actor, 'href');
    return {
      ref: numbers.get(el) ?? null,
      kind,
      name,
      secret: secret(el),
      file: typeIn(standsFor(el) ?? el) === 'file',
      near: name === '' || !['button', 'link', 'other'].includes(kind) ? wordsBefore(el) : null,
      rows: rowsOf(el, name, crowd),
      heading: headingOf(el, headings),
      form: formOf(el),
      landmark: landmarkOf(el),
      id: lasting(attr(el, 'id')),
      field: lasting(attr(el, 'name')),
      sends: sendsTo(el),
      link: isLink ? siteOf(absolute(attr(actor, 'href'), actor)) : null,
    };
  };

  // All that can be acted on, also what is in a shadow root.
  const everyone = () => {
    const all = [];
    eachRoot(document, findInPage, (top) => {
      all.push(...(nodeType(top) === 9 ? findInPage(top, CANDIDATES) : findInShadow(top, CANDIDATES)));
    });
    looked = looked.filter((ref) => ref.deref() && isConnected(ref.deref()) && pressables.has(ref.deref()));
    return [...new Set([...all, ...looked.map((ref) => ref.deref())])];
  };
  // In the order of the page, where those that were found by their looks are last.
  const inOrder = (els) => (els.some((el) => pressables.has(el))
    ? els.sort((a, b) => (position(a, b) & Node.DOCUMENT_POSITION_FOLLOWING ? -1 : 1)) : els);

  // What is to be kept of `el`, with those that are called the same; null for
  // what is no element of this page one can act on.
  const seenAs = (el) => {
    const kind = kindOf(el);
    if (!kind || ownerDocument(el) !== document) return null;
    const name = nameOf(el);
    const same = inOrder(everyone().filter((o) => o === el || (kindOf(o) === kind && nameOf(o) === name && visible(o))));
    const others = same.filter((o) => o !== el);
    const [crowd, headings] = [crowdOf(same), headingsHere()];
    return {
      ...traitsOf(el, crowd, headings),
      others: others.slice(0, MOST_SAME).map((o) => traitsOf(o, crowd, headings)),
      place: [same.indexOf(el) + 1, same.length],
    };
  };

  // --- What a number was told to be --------------------------------------

  // Some pages use the elements of a list again for what comes to stand there:
  // the number of one stays, and it is another thing. What was told of each is
  // kept: its name, and of its row the first text that no other row had. That
  // is what has to be so when it is pressed. A count, a price or a clock beside
  // it may change, and `Follow` may be `Following`.
  const tellings = new WeakMap();
  // What was told before the last snapshot, by number, where that is another.
  let earlier = new Map();
  const MOST_PIECES = 12;
  const MOST_NODES = 80;
  const INLINE = new Set(['b', 'strong', 'i', 'em', 'mark', 'u', 'bdi', 'bdo', 'sup', 'sub', 'code', 'font', 'wbr']);

  const NUMBER = /\d[\d.,:]*/g;
  const stem = (word) => {
    const short = word.replace(/(?:ing|ed|e|s)$/, '');
    return short.length >= 3 ? short : word;
  };
  // A name without its numbers and endings.
  const gist = (name) => (GOES_ON.test(name) ? name.replace(SIGN, '$1').replace(TIME, '#') : name).toLowerCase().replace(NUMBER, '#').replace(/[\s.…!]+$/, '').split(' ').map(stem).join(' ');
  const numbersIn = (name) => (name.match(NUMBER) ?? []).join(' ');
  const SIGN = /(^|\s)[+\-\u2212](?=[$€£¥₫]?\d)/g;
  // `2h 13m 10s`, `in 5 min`, `45s`, `3 min ago`, `12:00:01`.
  const UNIT = '(?:d|h|m|s|days?|hrs?|hours?|mins?|minutes?|secs?|seconds?)';
  const TIME = new RegExp(`(?:\\bin\\s)?\\b\\d+\\s?${UNIT}(?:[\\s,]+\\d+\\s?${UNIT})+\\b|\\bin\\s\\d+\\s?${UNIT}\\b`
    + `|\\b\\d+\\s?\\p{L}+\\s(?:ago|left|remaining)\\b|\\b\\d+\\s?(?:mins?|minutes?|secs?|seconds?)\\b|\\b\\d\\d\\s?s\\b|\\d+(?::\\d\\d)+`, 'giu');
  // `Inbox (3)`; not `report (3).pdf`, and no year.
  const COUNT = /\(\s*(?!(?:19|20)\d\d\))\d[\d.,]*[^()\d]*\)(?=[^\p{L}\p{N}.]*$)/gu;
  // Prices and rates, and how many look on. `1.2` alone is as likely a version.
  const AMOUNT = /[$€£¥₫]\s?\d[\d.,]*|\d[\d.,]*\s?(?:[$€£¥₫%]|(?:USD[TC]?|EUR|GBP|JPY|VND|BTC|ETH|watching|viewers?|views?|listening|online)\b)|\d{1,3}(?:,\d{3})+(?:\.\d+)?|\d{2,}[.,]\d+|\b0[.,]\d+|\d[.,]\d{3,}/giu;
  // Where a number tells which one it is.
  const WHICH = /#\s?\d|\d\.\d{1,2}\.\d|\b(?:v|ver|version|release|build|section|chapter|order|invoice|ticket|issue|episode|lesson|page|step|question)\.?\s?\d/iu;
  // Whether there can be any of that in a text: there are thousands of them.
  const GOES_ON = /\d\s?[\p{L}.,:$€£¥₫%)]|[($€£¥₫+\-\u2212]\s?\d/u;
  // A text without what goes on in it.
  const steady = (text) => {
    if (!GOES_ON.test(text)) return text;
    const still = text.replace(SIGN, '$1').replace(COUNT, '(#)').replace(TIME, '#');
    return WHICH.test(text) ? still : still.replace(AMOUNT, '#');
  };
  // Whether the only one of its name says the same though a number in it is
  // another.
  const countsOn = (name, was) => numbersIn(steady(name)) === numbersIn(steady(was))
    || (!WHICH.test(name) && (/^[^\p{L}]*\d/u.test(name) || /^\p{L}+[^\p{L}]*\d[^\p{L}]*$/u.test(name)));
  // A text that is likely another one soon.
  const passing = (text) => !/\p{L}/u.test(text) || (/\d/.test(text)
    && (/^[^\p{L}\d#]{0,3}\d[\d.,:]*\s?[\p{L}%]+(?:\s+ago)?$/u.test(text) || text.replace(TIME, '') !== text)) || /\bago\b/.test(text);
  // What it is about: `report` of `report (1)`.
  const base = (text) => /^[^(·•|,:–—]*/.exec(steady(text))[0].trimEnd() || text;

  // The texts of `row` but those of `el`, of fields and of buttons. Without a
  // look at styles: there can be thousands of rows.
  const piecesOf = (row, el) => {
    const all = [];
    let [line, left] = ['', MOST_NODES];
    const end = () => {
      const text = cut(tidy(line), MOST_NAME);
      line = '';
      if (/[\p{L}\p{N}]/u.test(text)) all.push(text);
    };
    const walk = (node) => {
      if (all.length >= MOST_PIECES || left-- <= 0) return;
      if (nodeType(node) === 3) {
        line += node.data.slice(0, 4 * MOST_NAME);
        return;
      }
      if (!isElement(node) || !isHtml(node)) return;
      if (node === el) return end();
      const name = tag(node);
      if (SILENT.has(name) || CONTROLS.has(name) || isEditor(node) || attr(node, 'aria-hidden') === 'true') return;
      if ((name === 'button' || !['link', null].includes(roleKind(node))) && !within(el, node)) return;
      const apart = !INLINE.has(name);
      if (apart) end();
      for (const child of childrenOf(node)) walk(child);
      if (apart) end();
    };
    for (const child of childrenOf(row)) walk(child);
    end();
    return all;
  };

  // Keeps what is told now of `all`, in the order of the page. Answers with the
  // numbers of those that were told to be something else before, and what tells
  // each now.
  const tellAll = (all) => {
    const groups = new Map();
    for (const one of all) {
      const key = `${one.kind} ${gist(one.name)}`;
      if (!groups.has(key)) groups.set(key, []);
      groups.get(key).push(one);
    }
    earlier = new Map();
    for (const group of groups.values()) tellGroup(group);
    return [...earlier.keys()].map((id) => {
      const { key, name } = tellings.get(byNumber.get(id).deref());
      return [id, key ?? name];
    });
  };
  // Those of one kind that are called alike. The row of one is the nearest row
  // or card around it, else what holds none of the others and stands beside
  // one that is built the same. `all`: there are no others. `into`: where that
  // is kept.
  const tellGroup = (group, all = true, into = tellings) => {
    const wayTo = (el) => {
      const way = [];
      for (let up = el; up; up = parentOf(up)) way.push(up);
      return way.reverse();
    };
    // How many of what both are in they share.
    const shared = (a, b) => {
      let n = 0;
      while (n < a.length && n < b.length && a[n] === b[n]) n++;
      return n;
    };
    const rowIn = (way, from) => {
      for (let i = way.length - 2; i >= from; i--) {
        if (isRow(way[i])) return i;
      }
      return -1;
    };
    let [last, way, before] = [null, wayTo(group[0].el), 0];
    const rows = group.map(({ el }, i) => {
      const next = i + 1 < group.length ? wayTo(group[i + 1].el) : null;
      const after = next ? shared(way, next) : 0;
      const from = Math.max(before, after);
      const beside = before > after ? last : next;
      let at = rowIn(way, from);
      if (at < 0 && beside && from < way.length - 1 && beside.length === way.length && tag(beside[from]) === tag(way[from])) at = from;
      if (at < 0) at = rowIn(way, 0);
      const row = at < 0 ? null : way[at];
      const found = { row, up: way.length - 1 - at, pieces: row ? piecesOf(row, el) : [] };
      [last, way, before] = [way, next, after];
      return found;
    });
    // In how many rows each text is.
    const held = new Map();
    for (const { row, pieces } of rows) {
      for (const piece of new Set(pieces)) {
        const one = held.get(piece);
        if (!one) held.set(piece, { row, n: 1 });
        else if (one.row !== row) [one.row, one.n] = [row, one.n + 1];
      }
    }
    // The same for what each is about: where several are alike in that, a
    // number is what tells them apart.
    const about = new Map();
    for (const [piece, { row, n }] of held) {
      const key = base(piece);
      const one = about.get(key);
      if (!one) about.set(key, { row, n });
      else if (one.row !== row) one.n++;
    }
    const alone = group.length === 1;
    group.forEach(({ el, name }, i) => {
      const { row, up, pieces } = rows[i];
      const own = (piece) => held.get(piece).n === 1;
      const lasts = (piece) => own(piece) && !passing(piece);
      let at = pieces.findIndex((piece) => lasts(piece) && steady(piece) === piece.replace(COUNT, '(#)'));
      if (at < 0) at = pieces.findIndex(lasts);
      if (at < 0 && !alone) at = pieces.findIndex((piece) => own(piece) && !/\d:\d\d:\d\d|\d\s?m[a-z]*[\s,]+\d+\s?s/i.test(piece));
      const exact = !all || (at >= 0 && about.get(base(pieces[at])).n > 1);
      const telling = { name, alone: alone && all, exact, row: at < 0 ? null : new WeakRef(row), up, key: at < 0 ? null : pieces[at], at };
      const was = into.get(el);
      if (was && (was.name !== name || was.key !== telling.key)) earlier.set(numbers.get(el), was);
      into.set(el, telling);
    });
  };
  // Of the last snapshot these were not given to anybody.
  const untold = (ids) => {
    for (const id of ids) {
      const el = byNumber.get(id)?.deref();
      if (el && earlier.has(id)) tellings.set(el, earlier.get(id));
    }
    return { done: true };
  };
  const tellOne = (el) => {
    const was = tellings.get(el);
    if (was && !becameOther(el, was)) return;
    tellGroup([{ el, kind: kindOf(el), name: nameOf(el) }], false);
  };
  // What was told of `el`, else what there is to tell of it now.
  const toldOf = (el) => {
    if (!tellings.has(el)) tellOne(el);
    return tellings.get(el);
  };

  // What there is to tell of it now, for one that NyX tells nobody of.
  const tellingOf = (el) => {
    const own = new WeakMap();
    tellGroup([{ el, kind: kindOf(el), name: nameOf(el) }], false, own);
    return own.get(el);
  };

  // The texts in the row of `el`, and whether what was `told` of that is there.
  const rowNow = (el, told) => {
    let row = null;
    if (told.key !== null) {
      row = told.row.deref();
      if (!row || !isConnected(row) || !within(el, row)) {
        row = el;
        for (let n = told.up; n > 0 && row; n--) row = parentOf(row);
      }
    }
    const pieces = row ? piecesOf(row, el) : [];
    const isKey = (piece) => piece === told.key
      || (!told.exact && steady(piece) === steady(told.key))
      || (!told.exact && piece.startsWith(told.key) && /^\s*[(·•|,:–—]/.test(piece.slice(told.key.length)));
    return { pieces, inRow: told.key === null || pieces.some(isKey) };
  };

  // What `el` is now when that is another thing than `told`; null when it is not.
  const becameOther = (el, told) => {
    const name = nameOf(el);
    const { pieces, inRow } = rowNow(el, told);
    const named = () => {
      if (name === told.name || name === '' || told.name === '') return true;
      // What was chosen in it is its name, and a hint in a field is often another.
      if (roleOf(el) === 'combobox' || says(el, 'aria-haspopup') === 'listbox') return true;
      if (CONTROLS.has(tag(el)) && name === cut(tidy(attr(el, 'placeholder') ?? ''), MOST_NAME)) return true;
      const [is, was] = [gist(name), gist(told.name)];
      if (CONTROLS.has(tag(el)) || isEditor(el)) {
        // A label often has what is wrong in it, or how many letters there are.
        const goesOn = (long, short) => long.startsWith(`${short} `) && !/^\W*#/.test(long.slice(short.length));
        if (goesOn(is, was) || goesOn(was, is) || (is === was && told.alone)) return true;
      }
      if (is !== was) return false;
      if (numbersIn(name) === numbersIn(told.name)) return true;
      // Beside a name a number counts; beside other numbers, as in a month, it
      // is what tells.
      if (told.key !== null && !passing(told.key) && !WHICH.test(name)) return true;
      return (told.alone && countsOn(name, told.name));
    };
    if (inRow && named()) return null;
    return { name, place: inRow ? told.key : pieces[told.at] ?? pieces[0] ?? '' };
  };
  // Stops a step for `el` that is another thing than `told`.
  class Other extends Error {}
  const isStill = (id, el, told) => {
    const now = becameOther(el, told);
    if (!now) return;
    const says = (name, place) => `${name ? `“${name}”` : 'without a name'}${place ? ` in “${place}”` : ''}`;
    const is = now.name === told.name && !now.place ? 'is elsewhere now' : `is ${says(now.name, now.place)} now`;
    throw new Other(`e${id} was ${says(told.name, told.key)} and ${is}`);
  };

  // The same for a step that is no less right when that cannot be told.
  const keptOf = (el) => {
    try {
      return seenAs(el);
    } catch {
      return null;
    }
  };

  // The elements that may be `want`, numbered from `next` on, and when that is
  // not one alone those that have something of it.
  const seek = (next, want) => {
    unused = Math.max(unused, next, 1);
    want = { ...want, name: tidy(want.name), row: want.row && { ...want.row, text: tidy(want.row.text) } };
    if (want.kind === 'other') render(root(document), false, MOST_PAGE); // It finds what only looks pressable.
    const all = everyone().filter((el) => kindOf(el)).map((el) => ({ el, name: nameOf(el) }));
    const same = inOrder(all.filter(({ el, name }) => name === want.name && kindOf(el) === want.kind && visible(el)).map(({ el }) => el));
    const [crowd, headings] = [crowdOf(same), headingsHere()];
    // One of another name is told with the rest beside it, as ever.
    const traits = (el) => traitsOf(el, same.includes(el) ? crowd : crowdOf([...same, el]), headings);
    const inRow = (el) => !want.row || rowsOf(el, want.name, crowd).some((t) => t.text === want.row.text);
    const fits = same.filter(inRow);
    const found = fits.slice(0, MOST_SAME).map(traits);
    const given = (list, els) => list.map((t, i) => ({ ...t, ref: number(els[i]) }));
    let near = [];
    if (found.length !== 1) {
      const parts = (name) => name.toLowerCase().split(/[^\p{L}\p{N}]+/u).filter((w) => w.length > 2);
      const wanted = new Set(parts(want.name));
      const ranks = [
        ({ el, name }) => name !== '' && name === want.name && !fits.includes(el),
        ({ el }) => want.id && lasting(attr(el, 'id')) === want.id,
        ({ el }) => want.field && lasting(attr(el, 'name')) === want.field,
        ({ name }) => parts(name).some((w) => wanted.has(w)),
      ];
      const picked = new Set();
      for (const rank of ranks) {
        for (const one of all) {
          if (picked.size >= MOST_NEAR) break;
          if (rank(one) && !fits.includes(one.el) && visible(one.el)) picked.add(one.el);
        }
      }
      near = [...picked];
    }
    // That is told of them by number.
    const known = (els) => els.map((el) => ({ el, kind: kindOf(el), name: nameOf(el) }));
    const old = same.filter((el) => !fits.includes(el)).map((el) => [el, tellings.get(el)]);
    if (same.length > 0) tellGroup(known(same));
    for (const [el, was] of old) if (was) tellings.set(el, was); // Those are told nobody.
    for (const one of known(near)) if (!same.includes(one.el)) tellOne(one.el);
    return {
      found: given(found, fits),
      over: fits.length > MOST_SAME,
      near: given(near.map(traits), near),
      next: unused,
    };
  };

  const digest = (submit) =>
    JSON.stringify([submit.action, submit.method, submit.fields.map((f) => [f.name, f.value, f.password])]);
  const unchanged = (el, told) => {
    const { submit } = targetOf(el);
    if (submit && told !== digest(submit)) {
      throw new Error('what the form sends has changed, so it was not pressed');
    }
  };

  // --- Steps in parts ---------------------------------------------------

  // A view nobody sees takes no real mouse and no real key in WebKit, so there
  // they are made here. Chrome takes them from NyX: a function answers with
  // what is to be done in `hand`, in order, and goes on once it is.
  //   ['move', x, y]  ['press', x, y, keys, count]  ['key', name]
  //   ['down' or 'up', name]  ['text', words]
  //   ['frame'], a moment in which the page draws
  //   ['grab', x, y]  ['drag', x, y]  ['lifted']  ['drop', x, y]  ['off'], of
  //   a drag: that the browser has one of its own now, and that it is called off
  // WebKit is only asked for the last.
  const real = globalThis.__nyxReal === true;
  delete globalThis.__nyxReal;

  let parts = 0;
  let later = null; // The rest of the step under way.
  // `undo`: has the page be as if the part under way had not begun.
  const handed = (hand, then, undo) => {
    // One before that never went on, as when the person holds the mouse.
    const left = later;
    later = { n: ++parts, then, undo };
    left?.undo?.();
    return { hand, n: parts };
  };
  // Does `step`, and `end` once all its parts are done, or are not to be.
  const atEnd = (step, end) => {
    let answer;
    try {
      answer = step();
    } catch (e) {
      end();
      throw e;
    }
    if (!answer.hand || later?.n !== answer.n) {
      end();
      return answer;
    }
    const { then, undo } = later;
    later.then = () => atEnd(then, end);
    later.undo = () => {
      undo?.();
      end();
    };
    return answer;
  };
  // A part is done once, and by nobody else than who was told its number.
  // `did`: what was asked is done, and the rest only looks what became of it.
  const nextPart = (n, did) => {
    if (later?.n !== n && did) return { done: true };
    if (later?.n !== n) throw new Error('the page went on to something else meanwhile; read it again');
    const { then } = later;
    later = null;
    return then();
  };
  // The person has the page now: the rest is not done.
  const halt = () => {
    const undo = later?.undo;
    later = null;
    undo?.();
    return { done: true };
  };

  // Listens on `views` to what comes of a step, before the page does.
  const hearing = (views, types, hear) => {
    const all = [...new Set([window, ...views])];
    for (const view of all) for (const type of types) view.addEventListener(type, hear, true);
    return () => {
      for (const view of all) for (const type of types) view.removeEventListener(type, hear, true);
    };
  };
  const under = (event) => event.composedPath()[0];
  const swallow = (event) => {
    event.preventDefault();
    event.stopImmediatePropagation();
  };

  // --- Acting -----------------------------------------------------------

  const reveal = (el) => {
    const { top, bottom, left, right } = boxHere(el);
    if (top < 0 || left < 0 || bottom > innerHeight || right > innerWidth) {
      scrollTo(el, { block: 'center', inline: 'nearest', behavior: 'instant' });
    }
  };

  // `told`: what it is to be still.
  const usable = (id, told = null) => {
    const el = element(id);
    isStill(id, el, told ?? toldOf(el));
    if (disabled(el)) throw new Error(`e${id} is disabled`);
    if (!visible(el)) throw new Error(`e${id} is hidden now`);
    return el;
  };

  // The middle of `el`, or of its first line when it goes over several: what
  // is between two pieces of a link is not the link.
  const middleOf = (el) => {
    const { left, top, width, height } = [...clientRects(el)].find((b) => b.width > 0 && b.height > 0) ?? box(el);
    return { x: left + width / 2, y: top + height / 2 };
  };

  // Watches a form that is sent, `form` by `button` (null: by none), until the
  // function it gives is called, which tells what there is to note. Listeners
  // of the page run before the form is sent, and may change it: it is compared
  // once more when the submit begins. What a listener changes after that, or
  // sends by itself with fetch, is not seen. A browser that finds a field not
  // filled in as it has to be sends nothing, and says so to nobody.
  const watchSend = (form, button, told) => {
    let [changed, sent] = [false, false];
    const lacks = [];
    const check = (event) => {
      if (!form || event.target !== form) return;
      sent = true;
      if (told === undefined) return;
      const by = event.submitter ?? button;
      if ((by === null || submits(by)) && told === digest(sending(form, by))) return;
      changed = true;
      swallow(event);
    };
    const lacking = (event) => {
      if (event.target.form === form && !lacks.includes(event.target)) lacks.push(event.target);
    };
    // The one of a page inside this one is heard only there.
    const views = form ? [viewOf(form)].filter(Boolean) : [];
    const ends = [hearing(views, ['submit'], check), form ? hearing(views, ['invalid'], lacking) : () => {}];
    return () => {
      for (const end of ends) end();
      if (changed) throw new Error('what the form sends has changed, so it was not sent');
      return sent || lacks.length === 0 || !validated(form, button) ? null : lacksOf(lacks);
    };
  };
  const validated = (form, button) => !hasAttr(form, 'novalidate') && !(button && hasAttr(button, 'formnovalidate'));
  const MOST_LACKS = 6;
  const lacksOf = (fields) => {
    const said = fields.slice(0, MOST_LACKS).map((el) => {
      const id = numbers.get(el);
      const why = cut(tidy(el.validationMessage ?? ''), MOST_VALUE);
      return `${id === undefined ? '' : `e${id} `}“${cut(nameOf(el), MOST_PLACE)}”${why ? ` (${why})` : ''}`;
    });
    return `the browser did not send the form, for ${said.join(', ')}${fields.length > MOST_LACKS ? ' and more' : ''}`;
  };
  // The fields for which the browser would not send what `button` sends. Asked
  // without a word to the page, unlike `checkValidity`.
  const heldBack = (form, button) => validated(form, button)
    && [...formElements(form)].some((el) => el.willValidate && !el.validity.valid);

  // Where the middle of `el` is in the page NyX shows, which is not where it is
  // in the frame it may be in.
  const pointOf = (el) => {
    const { x, y } = middleOf(el);
    const [here, own] = [boxHere(el), box(el)];
    const wide = own.width > 0 ? here.width / own.width : 1;
    const high = own.height > 0 ? here.height / own.height : 1;
    return { x: here.left + (x - own.left) * wide, y: here.top + (y - own.top) * high };
  };

  // Whether a press on `on` is one on `el`.
  const lands = (on, el) => within(on, el) || acting(on) === acting(el);

  // Where a real mouse presses `el`; null for what only a script presses: a box
  // that is not drawn itself, or what opens a panel of the system.
  const spotOf = (el, point) => {
    if (!real || hasPanel(el) && (isMenu(el) || typeIn(el) === 'color')) return null;
    const part = shownPart();
    const at = point ? { x: part.left + point.x, y: part.top + point.y } : pointOf(el);
    const on = hit(at.x, at.y);
    return on && !on.far && lands(on.el, el) ? at : null;
  };

  // The mouse goes to `el`, for a page that is told of it by made events.
  let over = null;
  // `quiet`: as a pointer alone, once the page wants no events of a mouse.
  const point = (el, at, quiet = false) => {
    const pointer = { ...at, pointerId: 1, pointerType: 'mouse', isPrimary: true };
    const still = { ...at, detail: 0 };
    const up = (node) => {
      const all = [];
      for (let n = node; n; n = parentOf(n)) all.push(n);
      return all;
    };
    const was = over && isConnected(over) ? over : null;
    over = el;
    const [from, to] = [up(was), up(el)];
    const alone = { bubbles: false, cancelable: false };
    const tell = (node, event) => quiet || send(node, event);
    if (was !== el) {
      if (was) {
        send(was, new PointerEvent('pointerout', { ...pointer, relatedTarget: el }));
        for (const n of from) if (!to.includes(n)) send(n, new PointerEvent('pointerleave', { ...pointer, ...alone, relatedTarget: el }));
        tell(was, new MouseEvent('mouseout', { ...still, relatedTarget: el }));
        for (const n of from) if (!to.includes(n)) tell(n, new MouseEvent('mouseleave', { ...still, ...alone, relatedTarget: el }));
      }
      const entered = to.filter((n) => !from.includes(n)).reverse();
      send(el, new PointerEvent('pointerover', { ...pointer, relatedTarget: was }));
      for (const n of entered) send(n, new PointerEvent('pointerenter', { ...pointer, ...alone, relatedTarget: was }));
      tell(el, new MouseEvent('mouseover', { ...still, relatedTarget: was }));
      for (const n of entered) tell(n, new MouseEvent('mouseenter', { ...still, ...alone, relatedTarget: was }));
    }
    send(el, new PointerEvent('pointermove', { ...pointer, button: -1 }));
    tell(el, new MouseEvent('mousemove', still));
  };

  // The mouse is pressed on `el`: the focus goes to the nearest around it that
  // takes it, or away from where it is.
  const focusAt = (el) => {
    for (let up = el; up && !isPage(up); up = parentOf(up)) {
      if (!isHtml(up) || matches(up, ':disabled')) continue;
      if (!hasAttr(up, 'tabindex') && !isEditor(up) && up.tabIndex < 0) continue;
      focus(up, { preventScroll: true });
      return;
    }
    const had = focused();
    if (!isPage(had) && isHtml(had)) blur(had);
  };

  // `x`, `y`: where on the page as it shows, for a click at a point; without
  // them it goes to the middle of the element. The mouse is there a moment
  // before it presses, as every mouse is: some pages know only then what is
  // pressed. `how`: `{ double, right, keys }`, for more than a plain click.
  const click = (id, x = null, y = null, how = PLAINLY) => {
    const owner = usable(id);
    const known = toldOf(owner);
    const told = described.get(owner);
    described.delete(owner); // One answer from the person is for one press.
    const placed = x === null ? null : pointIn(owner, x, y);
    const el = placed ? placed.el : owner;
    unchanged(el, told);
    if (styleOf(el).pointerEvents === 'none' && acting(el) === el && !CONTROLS.has(tag(el))) {
      throw new Error(`e${id} takes no clicks now`);
    }
    // With keys a browser opens another window, or saves the page.
    if (how.keys.length > 0 && !how.right && (targetOf(el).href || targetOf(el).submit)) {
      throw new Error(`e${id} is a link or sends a form, which is clicked without keys`);
    }
    watchStir(el);
    if (!placed) reveal(el);
    const given = placed && { x, y };
    const spot = spotOf(el, given);
    // Some pages draw a thing anew when the mouse comes to it: what is called
    // the same in the same place is it then.
    const was = { at: pointOf(el), kind: kindOf(el), name: nameOf(el) };
    let pressed = owner;
    const same = () => isStill(id, pressed, known);
    const still = () => {
      if (isConnected(owner)) return usable(id, known) && el;
      let now = placed ? null : hit(was.at.x, was.at.y)?.el;
      while (now && !kindOf(now)) now = parentOf(now);
      if (!now || disabled(now) || kindOf(now) !== was.kind || nameOf(now) !== was.name) throw STALE;
      pressed = now;
      same();
      return now;
    };
    if (spot) return handed([['move', spot.x, spot.y], ['frame']], () => pressReal(id, still(), told, given, spot, same, how));
    point(el, mouseAt(el, placed));
    return handed([['frame']], () => pressMade(still(), told, placed, how));
  };
  const PLAINLY = { double: false, right: false, keys: [] };

  const mouseAt = (el, placed) => {
    const middle = placed ?? middleOf(el);
    return {
      bubbles: true, cancelable: true, composed: true, view: window, detail: 1, button: 0,
      clientX: middle.x, clientY: middle.y,
    };
  };

  // Why a double click is only one, of which `clicked` was the first; null when
  // it goes on. A form is sent once, as the person was asked.
  const onlyOnce = (el, clicked) => {
    const { submit, href } = isConnected(el) ? targetOf(el) : {};
    if (submit) return 'it sends a form, so it was clicked once';
    if (!isConnected(el)) return 'it left the page at the first click, so there was no second';
    const here = (url) => url.split('#')[0] === location.href.split('#')[0] || /^javascript:/i.test(url);
    return href && !here(href) && !clicked?.defaultPrevented ? 'it is a link, which the first click followed' : null;
  };

  const pressMade = (el, told, placed, how) => {
    if (!isConnected(el)) throw STALE;
    if (how.right) return mouse.pressRight(el, placed, how.keys);
    let clicked = null;
    const heard = how.double ? hearing([viewOf(el)], ['click'], (event) => { clicked = event; }) : () => {};
    stir.begin();
    try {
      const first = pressOnce(el, told, placed, how.keys, 1);
      if (!how.double) return first;
      const why = onlyOnce(el, clicked);
      if (why) return { ...first, note: first.note ?? why };
      const second = pressOnce(el, told, placed, how.keys, 2);
      if (isConnected(el)) send(el, new MouseEvent('dblclick', { ...mouseAt(el, placed), ...mouse.heldIn(how.keys), detail: 2 }));
      return second;
    } finally {
      heard();
    }
  };
  // `count`: which click of a double one it is.
  const pressOnce = (el, told, placed, keys, count) => {
    unchanged(el, told);
    const at = { ...mouseAt(el, placed), ...mouse.heldIn(keys), detail: count };
    const pointer = { ...at, pointerId: 1, pointerType: 'mouse', isPrimary: true };
    send(el, new PointerEvent('pointerdown', { ...pointer, buttons: 1 }));
    if (send(el, new MouseEvent('mousedown', { ...at, buttons: 1 })) && isConnected(el)) focusAt(el);
    send(el, new PointerEvent('pointerup', pointer));
    send(el, new MouseEvent('mouseup', at));
    unchanged(el, told); // The page has just had a chance to change it.
    const button = acting(el);
    const sent = watchSend(button.form ?? null, button, told);
    let note = null;
    try {
      // A button, a link and a field are pressed as ever. Not so what is no
      // HTML element, such as an icon in a button, nor what asks where it was
      // clicked.
      const plainly = keys.length === 0 && (count === 1 || NATIVE.has(tag(button)));
      if (isHtml(el) && plainly && !(placed && button === el && !NATIVE.has(tag(el)))) press(el);
      else send(el, new MouseEvent('click', at));
    } finally {
      note = sent();
    }
    return { done: true, note, on: isConnected(el) ? isOn(el) : null };
  };

  // How often the mouse follows what moves when it comes near.
  const FOLLOWS = 5;
  const MOUSE = ['pointerdown', 'mousedown', 'pointerup', 'mouseup', 'click', 'dblclick'];
  // `from`: where the mouse is.
  // `same`: throws once `el` is another thing than was told.
  // `count`: which click of a double one it is.
  const pressReal = (id, el, told, given, from, same, how, times = 0, count = 1) => {
    if (!isConnected(el)) throw STALE;
    same();
    unchanged(el, told);
    const spot = spotOf(el, given);
    if (!spot) throw new Error(`something came over e${id} when the mouse did, so it was not clicked; read the page again`);
    if (times < FOLLOWS && Math.hypot(spot.x - from.x, spot.y - from.y) > 1) {
      return handed([['move', spot.x, spot.y], ['frame']], () => pressReal(id, el, told, given, spot, same, how, times + 1));
    }
    // Real ones could open a menu of the browser: on a Mac a click with
    // control is one with the right button.
    if (how.right || how.keys.includes('control')) return pressMade(el, told, given && pointIn(el, given.x, given.y), how);
    let [came, wrong, down, halted, clicked] = [false, null, false, false, null];
    const heard = hearing([viewOf(el)], MOUSE, (event) => {
      if (!event.isTrusted) return;
      down = event.type.endsWith('down');
      if (halted) {
        if (event.type.endsWith('click')) swallow(event);
        else if (event.type === 'mouseup') setTimeout(heard); // The click comes before that.
        return;
      }
      if (!came && !lands(under(event), el)) wrong = `something else was at that place just then, so e${id} was not clicked; read the page again`;
      if (!came && !wrong && isConnected(el)) {
        try {
          same();
        } catch (e) {
          wrong = e;
        }
      }
      came = true;
      if (event.type === 'click') clicked = event;
      if (!wrong && event.type === 'click') {
        try {
          unchanged(el, told); // The page has just had a chance to change it.
        } catch (e) {
          wrong = e.message;
        }
      }
      if (wrong) swallow(event);
    });
    const button = acting(el);
    const sent = watchSend(button.form ?? null, button, told);
    if (count === 1) stir.begin();
    return handed([['press', spot.x, spot.y, mouse.bitsOf(how.keys), count]], () => {
      heard();
      let note = sent();
      if (wrong) throw typeof wrong === 'string' ? new Error(wrong) : wrong;
      if (!came) throw new Error(`the click did not reach e${id}; read the page again`);
      if (how.double && count === 1) {
        const over = isConnected(el) && !spotOf(el, given) ? 'something came over it at the first click, so there was no second' : null;
        const why = onlyOnce(el, clicked) ?? over;
        if (!why) return pressReal(id, el, told, given, spot, same, how, FOLLOWS, 2);
        note ??= why;
      }
      return { done: true, note, on: isConnected(el) ? isOn(el) : null };
    }, () => {
      // What is down is let go, and that is to be no click.
      if (down) halted = true;
      else heard();
      sent();
    });
  };

  const announce = (el, type = 'insertReplacementText') => {
    send(el, new InputEvent('input', { bubbles: true, composed: true, inputType: type }));
    changed(el);
  };
  // Chrome tells of a change once more when the field that it was typed in
  // loses the focus, though it was told of already.
  const announced = new WeakMap();
  const changed = (el) => {
    if (real) announced.set(el, el.value);
    send(el, new Event('change', { bubbles: true }));
  };
  if (real) {
    addEventListener('change', (event) => {
      const el = under(event);
      if (!event.isTrusted || !announced.has(el)) return;
      if (announced.get(el) === el.value) event.stopImmediatePropagation();
      announced.delete(el);
    }, true);
  }

  // In a list that takes several, `text` may be some of them with commas
  // between.
  const choose = (el, text) => {
    const options = [...el.options].filter((o) => !matches(o, ':disabled'));
    const find = (words) => {
      const want = tidy(words);
      return options.find((o) => tidy(o.text) === want)
        ?? options.find((o) => o.value === words)
        ?? options.find((o) => tidy(o.text).toLowerCase() === want.toLowerCase());
    };
    // An option can have commas of its own: the longest that is one is meant.
    const parts = text.split(/([,\n])/);
    const all = [];
    for (let at = 0; el.multiple && !find(text) && at < parts.length;) {
      let end = Math.min(parts.length, at + 40);
      while (end > at + 1 && !find(parts.slice(at, end).join(''))) end--;
      const part = parts.slice(at, end).join('');
      if (tidy(part) && !/^[,\n]$/.test(part)) all.push(part);
      at = end;
    }
    if (all.length === 0) all.push(text);
    const chosen = all.map(find);
    const lost = chosen.findIndex((option) => !option);
    if (lost >= 0 || chosen.length === 0) {
      const some = options.slice(0, 20).map((o) => tidy(o.text)).join(', ');
      throw new Error(`no option “${cut(tidy(all[lost] ?? text), MOST_NAME)}”; it has: ${some}${options.length > 20 ? ', …' : ''}`);
    }
    el.selectedIndex = chosen[0].index;
    for (const option of chosen.slice(1)) option.selected = true;
    announce(el);
    const want = [...options].filter((o) => chosen.includes(o)).map((o) => tidy(o.text)).join(', ');
    return afterwards(el, () => (valueOf(el) === want ? null : `the list holds “${cut(valueOf(el), MOST_VALUE)}” now`));
  };
  // The answer once the page had a moment to take what it was given, or to set
  // it back.
  const afterwards = (el, note) => ({ ...handed([['frame']], () => ({ done: true, note: isConnected(el) ? note() : null })), did: true });

  const toggle = (el, text) => {
    const want = text.trim().toLowerCase();
    if (want !== 'true' && want !== 'false') throw new Error('it takes true or false');
    if (checked(el) === (want === 'true')) return { done: true };
    if (want === 'false' && kindOf(el) === 'radio') {
      throw new Error('a radio button is turned off by choosing another');
    }
    // Only a click asks the person first.
    if (submission(acting(el))) throw new Error('it submits a form; click it instead');
    press(el);
    return afterwards(el, () => (String(checked(el)) === want ? null : `it is ${checked(el)} now: the page set it back, or did not take it yet`));
  };

  const selectAll = (el) => {
    if (!isEditor(el)) return el.select();
    const range = createRange(document);
    range.selectNodeContents(el);
    const selection = getSelection();
    selection.removeAllRanges();
    selection.addRange(range);
  };
  const edit = (el, text) => {
    selectAll(el);
    // Editors that keep their own copy of the text follow this one, as they
    // follow the keyboard; the plain way is for when it is refused.
    if (text === '' ? command(document, 'delete') : command(document, 'insertText', false, text)) return;
    el.textContent = text;
    send(el, new InputEvent('input', { bubbles: true, composed: true, inputType: 'insertText', data: text }));
  };

  // The key that ends `text` when a person types it, which pages listen to; null
  // for a text that ends with no key of its own. Clearing a field takes one too.
  const keyFor = (text) => {
    if (text === '') return KEYS.Backspace;
    const last = [...text.trimEnd()].at(-1);
    if (last === undefined) return null;
    const code = /[a-z]/i.test(last) ? `Key${last.toUpperCase()}` : /\d/.test(last) ? `Digit${last}` : '';
    return { key: last, code, name: '', n: code ? last.toUpperCase().charCodeAt(0) : 229 };
  };
  const madeKey = (type, { key, code, name, n, shift }) => new KeyboardEvent(type, {
    key, code, keyIdentifier: name, keyCode: n, which: n,
    charCode: type === 'keypress' ? n : 0, shiftKey: shift === true,
    bubbles: true, cancelable: true, composed: true, view: window,
  });

  const FORMS = {
    date: '2026-05-02', month: '2026-05', week: '2026-W18', time: '14:30', 'datetime-local': '2026-05-02T14:30', color: '#ff8800', number: '12.5',
  };
  // What a field holds of `text`; an error when that is nothing. Asked of a copy:
  // the page is told of what is typed, not of a try.
  const fits = (el, text) => {
    const set = tag(el) === 'input' ? setInputValue : setAreaValue;
    const copy = el.cloneNode(false);
    set(copy, text);
    if (text !== '' && copy.value === '') {
      const form = FORMS[typeOf(el)];
      throw new Error(`a ${typeOf(el)} field does not take that text${form ? `; it takes one like ${form}` : ''}`);
    }
    return copy.value;
  };

  // What there is to tell of a field that holds another text than it was given.
  const other = (el, text) => {
    const flat = (s) => s.replace(/\r\n?/g, '\n').trim();
    if (flat(el.value) === flat(text)) return null;
    if (secret(el)) return 'the field took another text than that';
    return `the field holds “${cut(tidy(el.value), MOST_VALUE)}” now`;
  };

  // Types into a field or an editor of a page in WebKit, with made events in
  // the order of a keyboard's.
  const typeMade = (el, text) => {
    const key = keyFor(text);
    if (key) send(el, madeKey('keydown', key));
    if (!isConnected(el)) return null;
    if (isEditor(el)) {
      edit(el, text);
    } else {
      const input = { bubbles: true, composed: true, data: text === '' ? null : text, inputType: text === '' ? 'deleteContentBackward' : 'insertText' };
      // A page that takes it to itself puts in what it wants.
      if (send(el, new InputEvent('beforeinput', { ...input, cancelable: true }))) {
        const most = el.maxLength >= 0 ? el.maxLength : Infinity;
        (tag(el) === 'input' ? setInputValue : setAreaValue)(el, text.slice(0, most));
        send(el, new InputEvent('input', input));
      }
    }
    if (key) send(isConnected(el) ? el : focused(), madeKey('keyup', key));
    if (isEditor(el)) return null;
    changed(el);
    return other(el, text);
  };

  // The same with a real keyboard. The whole text comes at once.
  const typeReal = (el, text) => {
    // A page that gave the focus to something else: what is typed would go there.
    if (focused() !== el) return { done: true, note: typeMade(el, text) };
    const editor = isEditor(el);
    const before = editor ? null : el.value;
    selectAll(el);
    let [came, told, wrong] = [false, false, false];
    const heard = hearing([], ['beforeinput', 'input', 'change'], (event) => {
      if (!event.isTrusted) return;
      if (under(event) !== el && !within(under(event), el)) {
        // The page moved the focus at the key before the text.
        if (came || event.type === 'change') return;
        wrong = true;
        swallow(event);
        return;
      }
      if (event.type === 'change') told = true;
      else came = true;
    });
    const key = keyFor(text);
    const hand = [];
    if (key && text !== '') hand.push(['down', key.key, key.code, key.n]);
    if (text === '') hand.push(['key', 'Backspace']);
    else if (!editor) hand.push(['text', text]);
    else {
      // A line is ended without the key for it: in many a chat that sends it.
      text.split(/\r\n?|\n/).forEach((line, i) => {
        if (i > 0) hand.push(['line']);
        if (line) hand.push(['text', line]);
      });
    }
    if (key && text !== '') hand.push(['up', key.key, key.code, key.n]);
    return handed(hand, () => {
      heard();
      // A field for one digit may take it at the key, and go on to the next.
      if (wrong && !editor && el.value === text) return { done: true };
      if (wrong && !editor && el.value !== before) throw new Error(`the page gave the keys to something else just then: ${other(el, text)}; read the page again`);
      if (wrong) throw new Error('the page gave the keys to something else just then, so nothing was typed; read the page again');
      // What a page inside this one is given is not heard here.
      if (!came && isFrame(focused())) throw new Error('the page gave the keys to a page inside it just then, so the text may be there; read the page again');
      if (!isConnected(el)) return { done: true };
      if (editor) {
        // What it was not even asked for is no place a keyboard types in.
        if (!came && text !== '') edit(el, text);
        return { done: true };
      }
      if (!came && text !== '' && el.value !== text) return { done: true, note: typeMade(el, text) };
      if (!told) changed(el);
      return { done: true, note: other(el, text) };
    }, heard);
  };

  // `password`: the person allowed typing into a password field.
  const fill = (id, text, password) => {
    const el = usable(id);
    const known = toldOf(el);
    onlyHere(el, id);
    const guarded = () => {
      if (secret(el) && password !== true) {
        throw new Error(`e${id} is a password field now, so nothing was typed; type again to ask the person`);
      }
    };
    const kind = kindOf(el);
    const name = tag(el);
    if (kind === 'check' || kind === 'radio') {
      reveal(el);
      return toggle(el, text);
    }
    const typed = CONTROLS.has(name) && (kind === 'field' || kind === 'area');
    if (!typed && kind !== 'select' && !isEditor(el)) throw new Error(`e${id} takes no text`);
    if (typed && typeOf(el) === 'file') throw new Error(`a file is not typed; click e${id} with --file PATH`);
    if (typed && el.readOnly) throw new Error(`e${id} is read-only`);
    guarded();
    if (typed) fits(el, text);
    watchStir(el, true);
    reveal(el);
    const had = focused() === el;
    focus(el, { preventScroll: true });
    guarded(); // Some pages make it one when it gets the focus.
    if (isConnected(el)) isStill(id, el, known);
    stir.begin();
    carets.delete(el); // The next key goes to the end of it.
    if (kind === 'select') {
      return choose(el, text);
    }
    // Dates, colours and the like are not typed as a text.
    const plainly = typed && !takesText(el);
    if (plainly) {
      const set = name === 'input' ? setInputValue : setAreaValue;
      set(el, text);
      announce(el);
      return { done: true, note: other(el, text) };
    }
    if (!real) return { done: true, note: typeMade(el, text) };
    if (had && !isEditor(el)) return typeReal(el, text);
    // A page does things of its own when it gets the focus, and an editor
    // follows what is selected only a moment later.
    if (isEditor(el)) selectAll(el);
    return handed([['frame']], () => {
      if (!isConnected(el)) throw STALE;
      guarded();
      isStill(id, el, known);
      stir.begin();
      return typeReal(el, text);
    });
  };

  // --- Keys -------------------------------------------------------------

  // In Chrome real keys do what they do; what only scrolls the page or goes on
  // with Tab is done here too, which gets there at once and passes over frames.
  //
  // `name`: WebKit's own name of the key. A made key that has it does most of
  // what a real one does: Return follows a link, Space presses a button, an
  // arrow goes to the next radio button, Escape closes a dialog. It does not
  // edit text, move the caret or scroll: that is done here. So is Tab, as
  // WebKit hands the keys to another view of the window after the last
  // element.
  const KEYS = {
    Return: { key: 'Enter', code: 'Enter', name: 'Enter', n: 13 },
    Tab: { key: 'Tab', code: 'Tab', name: '', n: 9 },
    'Shift+Tab': { key: 'Tab', code: 'Tab', name: '', n: 9, shift: true },
    Escape: { key: 'Escape', code: 'Escape', name: 'U+001B', n: 27 },
    Space: { key: ' ', code: 'Space', name: 'U+0020', n: 32 },
    // With a name, WebKit goes back a page on Backspace.
    Backspace: { key: 'Backspace', code: 'Backspace', name: '', n: 8 },
    Delete: { key: 'Delete', code: 'Delete', name: '', n: 46 },
    Up: { key: 'ArrowUp', code: 'ArrowUp', name: 'Up', n: 38 },
    Down: { key: 'ArrowDown', code: 'ArrowDown', name: 'Down', n: 40 },
    Left: { key: 'ArrowLeft', code: 'ArrowLeft', name: 'Left', n: 37 },
    Right: { key: 'ArrowRight', code: 'ArrowRight', name: 'Right', n: 39 },
    PageUp: { key: 'PageUp', code: 'PageUp', name: 'PageUp', n: 33 },
    PageDown: { key: 'PageDown', code: 'PageDown', name: 'PageDown', n: 34 },
    Home: { key: 'Home', code: 'Home', name: 'Home', n: 36 },
    End: { key: 'End', code: 'End', name: 'End', n: 35 },
  };
  const BUTTONS = new Set(['button', 'submit', 'reset', 'image', 'file', 'color']);
  const TEXTS = new Set(['text', 'search', 'url', 'tel', 'email', 'password', 'number']);

  const typeIn = (el) => (tag(el) === 'input' ? typeOf(el) : '');
  const isMenu = (el) => tag(el) === 'select' && !el.multiple && el.size <= 1;
  // These show a panel of the system, which would take the person's keys.
  const hasPanel = (el) =>
    isMenu(el) || ['color', 'date', 'month', 'week', 'time', 'datetime-local'].includes(typeIn(el));
  const takesText = (el) => tag(el) === 'textarea' || TEXTS.has(typeIn(el)) || isEditor(el);

  // The element that has the keys of the page; its body when none has.
  const focused = () => {
    let el = activeIn(document) ?? bodyOf(document) ?? root(document);
    for (let inner; (inner = shadowRoot(el)?.activeElement); ) el = inner;
    return el;
  };
  const isFrame = (el) => ['iframe', 'frame'].includes(tag(el));
  const isPage = (el) => el === bodyOf(document) || el === root(document);

  // Where the caret was in a field after the last key. WebKit forgets it when
  // NyX takes the keys from the page, which is after each command.
  const carets = new WeakMap();
  const keepCaret = (el) => {
    const selection = getSelection();
    if (!isEditor(el)) carets.set(el, [el.selectionStart, el.selectionEnd, el.selectionDirection]);
    else if (selection.rangeCount > 0) carets.set(el, selection.getRangeAt(0).cloneRange());
  };
  // Puts it there again, or at the end of the text, unless the field has one.
  const putCaret = (el) => {
    const kept = carets.get(el);
    const selection = getSelection();
    if (isEditor(el)) {
      let range = kept;
      if (!range || !el.contains(range.commonAncestorContainer)) {
        range = createRange(document);
        range.selectNodeContents(el);
        range.collapse(false);
      }
      selection.removeAllRanges();
      selection.addRange(range);
    } else if (el.selectionStart !== null) {
      const end = el.value.length;
      el.setSelectionRange(kept?.[0] ?? end, kept?.[1] ?? end, kept?.[2] ?? 'none');
    } else {
      // An email field and some others do not tell where it is.
      el.select();
      selection.modify('move', 'forward', 'lineboundary');
    }
  };

  // Whether the key presses `el`, as a click does.
  const clicks = (el, key) => {
    const name = tag(el);
    if (!['Return', 'Space'].includes(key)) return false;
    if (name === 'button' || BUTTONS.has(typeIn(el))) return true;
    if (name === 'summary') return kindOf(el) !== null;
    if (key === 'Space') return ['checkbox', 'radio'].includes(typeIn(el));
    return ['a', 'area'].includes(name) && hasAttr(el, 'href');
  };

  // The form the key sends and the button it does that by, null when it
  // sends none.
  const sentBy = (el, key) => {
    if (clicks(el, key)) return submits(el) ? { form: el.form, button: el } : null;
    if (key !== 'Return' || !['input', 'select'].includes(tag(el)) || !el.form) return null;
    const { form } = el;
    const button = firstButton(form);
    if (button) return matches(button, ':disabled') ? null : { form, button };
    // With no button at all, only the one text field of a form sends it.
    const alone = [...formElements(form)].filter((other) => TEXTS.has(typeIn(other))).length === 1;
    return alone && TEXTS.has(typeIn(el)) ? { form, button: null } : null;
  };

  // What the key would do to element `id`, or to what has the focus when that
  // is null. That one is numbered then, from `next` on at the least.
  const describeKey = (id, key, next) => {
    unused = Math.max(unused, next, 1);
    const el = id === null ? focused() : element(id);
    if (id !== null) isStill(id, el, toldOf(el));
    onlyHere(el, id);
    if (isFrame(el)) throw new Error('a page inside this one has the keys, which NyX cannot reach; name an element');
    const sent = sentBy(el, key);
    const submit = sent && sending(sent.form, sent.button);
    if (submit) described.set(el, digest(submit));
    else described.delete(el);
    const page = isPage(el);
    return {
      id: page ? null : number(el),
      next: unused,
      kind: kindOf(el) ?? 'other',
      name: page ? '' : nameOf(el),
      href: clicks(el, key) && ['a', 'area'].includes(tag(el)) ? absolute(attr(el, 'href')) : null,
      password: secret(el),
      submit,
      held: submit !== null && heldBack(sent.form, sent.button),
      on: page || !clicks(el, key) ? null : isOn(el),
      seen: page ? null : keptOf(el),
    };
  };

  // Where Tab goes, in its order. A page inside this one is passed over.
  const stops = () => {
    const open = [...findInPage(document, 'dialog[open]')].filter((el) => matches(el, ':modal'));
    const first = [];
    const rest = [];
    const walk = (node) => {
      if (!isElement(node) || hasAttr(node, 'inert') || node === mark?.host) return;
      if (node instanceof HTMLElement && !isFrame(node) && !matches(node, ':disabled')) {
        const at = node.tabIndex;
        // Of radio buttons that belong together only the one turned on.
        const other = typeIn(node) === 'radio' && !node.checked && radios(node).some((r) => r.checked);
        if (at > 0) first.push([at, node]);
        else if ((at === 0 || (isEditor(node) && !hasAttr(node, 'tabindex'))) && !other) rest.push(node);
      }
      for (const child of childrenOf(node)) walk(child);
    };
    walk(open.at(-1) ?? root(document));
    return [...first.sort((a, b) => a[0] - b[0]).map(([, el]) => el), ...rest];
  };
  const radios = (el) => {
    const all = el.form ? [...formElements(el.form)] : [...findInPage(document, 'input')].filter((r) => !r.form);
    return all.filter((r) => typeIn(r) === 'radio' && r.name === el.name);
  };

  const goOn = (el, back) => {
    const all = stops();
    if (back) all.reverse();
    // After `el`, and from the start again after the last. `el` may be none
    // of them: then those that stand after it come first.
    const way = back ? Node.DOCUMENT_POSITION_PRECEDING : Node.DOCUMENT_POSITION_FOLLOWING;
    const at = all.indexOf(el);
    const from = at >= 0 ? at + 1 : isPage(el) ? 0 : Math.max(all.findIndex((n) => position(el, n) & way), 0);
    for (const next of [...all.slice(from), ...all.slice(0, from)]) {
      if (next === el || !visible(next)) continue;
      focus(next);
      if (focused() === next) return;
    }
  };

  const scroll = (el, key) => {
    const [x, y] = { Up: [0, -1], Down: [0, 1], Left: [-1, 0], Right: [1, 0] }[key] ?? [0, ['PageUp', 'Home'].includes(key) ? -1 : 1];
    const can = (up) => {
      const style = styleOf(up);
      if (!/auto|scroll/.test(x ? style.overflowX : style.overflowY)) return false;
      const [now, most] = x
        ? [up.scrollLeft, up.scrollWidth - up.clientWidth]
        : [up.scrollTop, up.scrollHeight - up.clientHeight];
      return x + y > 0 ? now < most - 1 : now > 0;
    };
    let view = el;
    while (view && (isPage(view) || !can(view))) view = parentOf(view);
    view ??= document.scrollingElement ?? root(document);
    const page = Math.max(view.clientHeight * 0.875, 40);
    const far = { PageUp: page, PageDown: page, Space: page, Home: view.scrollHeight, End: view.scrollHeight }[key] ?? 40;
    view.scrollBy({ left: x * far, top: y * far, behavior: 'instant' });
  };

  // Another choice of a list that opens as a menu, which only a person can use.
  const chooseNext = (el, by) => {
    const options = [...el.options];
    let at = el.selectedIndex + by;
    while (options[at] && matches(options[at], ':disabled')) at += by;
    if (!options[at]) return;
    el.selectedIndex = at;
    announce(el);
  };

  // What a key does that WebKit leaves to a real one.
  const keyDoes = (el, key) => {
    if (key === 'Tab' || key === 'Shift+Tab') return goOn(el, key !== 'Tab');
    const arrow = ['Up', 'Down', 'Left', 'Right'].includes(key);
    if (takesText(el)) {
      // What follows edits what has the focus, whatever that is.
      if (focused() !== el) return;
      switch (key) {
        case 'Return':
          if (tag(el) !== 'input') command(document, isEditor(el) ? 'insertParagraph' : 'insertLineBreak');
          return;
        case 'Space': command(document, 'insertText', false, ' '); return;
        case 'Backspace': command(document, 'delete'); return;
        case 'Delete': command(document, 'forwardDelete'); return;
      }
      if (arrow) {
        const upDown = key === 'Up' || key === 'Down';
        if (typeIn(el) === 'number' && upDown) return; // WebKit counts.
        const back = key === 'Up' || key === 'Left';
        const by = !upDown ? 'character' : tag(el) === 'input' ? 'lineboundary' : 'line';
        getSelection().modify('move', upDown ? (back ? 'backward' : 'forward') : back ? 'left' : 'right', by);
        return;
      }
    }
    if (isMenu(el) && arrow) return chooseNext(el, key === 'Up' || key === 'Left' ? -1 : 1);
    if (['input', 'select'].includes(tag(el)) && (arrow || key === 'Space')) return;
    if (clicks(el, key) || ['Return', 'Escape', 'Backspace', 'Delete'].includes(key)) return;
    scroll(el, key);
  };

  // Presses a key on element `id`, or on the page itself when that is null.
  // `password`: the person allowed it for a password field. `quiet`: nobody is
  // to hear of what has the keys then, which gets no number.
  const pressKey = (id, key, password, quiet = false) => {
    const el = id === null ? focused() : usable(id);
    if (id === null && !isPage(el)) throw new Error('something on the page has the keys now, so nothing was pressed; press again');
    const known = id === null ? null : toldOf(el);
    const same = () => known && isConnected(el) && isStill(id, el, known);
    const told = described.get(el);
    described.delete(el); // As for a click.
    const guarded = () => {
      if (secret(el) && password !== true) {
        throw new Error('it is a password field now, so the key did nothing; press again to ask the person');
      }
      const sent = sentBy(el, key);
      if (told !== (sent ? digest(sending(sent.form, sent.button)) : undefined)) {
        throw new Error('what the form sends has changed, so it was not sent');
      }
    };
    guarded();
    if (hasPanel(el) && (key === 'Space' || (key === 'Return' && typeIn(el) === 'color'))) {
      throw new Error(`that opens a panel only the person can use; choose with nyx web type e${id}`);
    }
    watchStir(el);
    const had = focused() === el;
    if (id !== null) {
      reveal(el);
      if (el instanceof HTMLElement) focus(el, { preventScroll: true });
    }
    const before = focused();
    if (before === el && takesText(el) && !(had && getSelection().rangeCount > 0)) putCaret(el);
    guarded(); // Some pages change it when it gets the focus.
    same();
    stir.begin();
    const sent = sentBy(el, key);
    if (real && typedReal(el, key)) return keyReal(el, key, told, sent, before, same, quiet);
    const event = (type) => madeKey(type, { ...KEYS[key], ...(hasPanel(el) ? { name: '' } : {}) });
    // A page that moved the focus or took the element away gets no more of it.
    const stays = () => isConnected(el) && focused() === before;
    const ends = watchSend(sent?.form ?? null, sent?.button ?? null, told);
    let note = null;
    try {
      let goes = send(el, event('keydown')) && stays();
      if (goes && (key === 'Return' || key === 'Space')) {
        guarded();
        goes = send(el, event('keypress')) && stays();
      }
      // Return has sent the form by now, if it does.
      if (goes && !(key === 'Return' && sent)) {
        guarded();
        keyDoes(el, key);
      }
      if (isConnected(el)) {
        if (key === 'Space' && clicks(el, key)) guarded();
        send(stays() ? el : focused(), event('keyup'));
      }
    } finally {
      note = ends();
    }
    return pressedKey(before, note, el, quiet);
  };
  const pressedKey = (before, note, el, quiet) => {
    const now = focused();
    if (takesText(now)) keepCaret(now);
    const moved = !quiet && now !== before && !isPage(now) && !isFrame(now);
    if (moved) tellOne(now);
    return {
      done: true,
      note,
      on: isConnected(el) && !isPage(el) ? isOn(el) : null,
      focus: moved ? { id: number(now), name: nameOf(now) } : null,
      next: unused,
    };
  };

  // Whether a key for `el` is one Chrome is given. Not one that opens a list:
  // that would be a menu of the system.
  const typedReal = (el, key) => {
    if (['Tab', 'Shift+Tab', 'PageUp', 'PageDown', 'Home', 'End'].includes(key)) return false;
    if (isMenu(el)) return key === 'Return' || key === 'Escape';
    return takesText(el) || clicks(el, key) || ['input', 'select'].includes(tag(el))
      || ['Return', 'Escape', 'Backspace', 'Delete'].includes(key);
  };
  // `before`: what has the keys, and is to get this one.
  const keyReal = (el, key, told, sent, before, same, quiet) => {
    let [came, wrong] = [false, false];
    const heard = hearing([], ['keydown', 'keypress', 'keyup'], (event) => {
      if (!event.isTrusted) return;
      if (!came && under(event) !== before) wrong = true;
      if (!came && !wrong) {
        try {
          same();
        } catch (e) {
          wrong = e;
        }
      }
      came = true;
      if (wrong) swallow(event);
    });
    const ends = watchSend(sent?.form ?? null, sent?.button ?? null, told);
    return handed([['key', key]], () => {
      heard();
      const note = ends();
      if (wrong instanceof Other) throw wrong;
      if (wrong || !came) throw new Error('something else on the page took the keys just then, so nothing was pressed; press again');
      return pressedKey(before, note, el, quiet);
    }, () => {
      heard();
      ends();
    });
  };

  const textOf = (el) => {
    if (secret(el)) return '(a password is not shown)';
    const value = valueOf(el);
    if (value !== null) return cut(value, MOST_TEXT);
    if (tag(el) === 'input') return nameOf(el);
    const all = words(el);
    if (all.length <= MOST_NAME) return all || nameOf(el); // A name stands in for a picture.
    // Of a comment there is nothing to see.
    const texts = childrenOf(el)
      .map((n) => (isElement(n) ? textBelow(n) : nodeType(n) === 3 ? tidy(n.data) : ''));
    return cut(texts.filter(Boolean).join('\n'), MOST_TEXT);
  };

  const read = (ids) => {
    if (ids.length === 0) return { text: textBelow(root(document)) };
    const els = ids.map(element);
    // Its name is told by that, and not its row.
    for (const el of els) tellings.set(el, { ...toldOf(el), name: nameOf(el) });
    if (els.length === 1) return { text: textOf(els[0]) };
    return { text: els.map((el, i) => `e${ids[i]}  ${textOf(el)}`).join('\n') };
  };

  // --- The mark on the page ---------------------------------------------

  let mark = null;
  const hosts = new WeakSet(); // The marks' own elements: no change of the page.

  // Set one by one: the page's rules may forbid style sheets, not this.
  const styled = (parent, styles) => {
    const el = create(document, XHTML, 'div');
    for (const [name, value] of Object.entries(styles)) el.style.setProperty(name, value, 'important');
    if (parent) appendChild(parent, el);
    return el;
  };

  // Around what a part of the mark is for; null when nothing of it shows.
  const aroundOf = ({ els, at }) => {
    if (at) {
      const { x, y } = at();
      return { left: x - 10, top: y - 10, right: x + 10, bottom: y + 10 };
    }
    if (els.length === 0) return { left: 3, top: 3, right: innerWidth - 3, bottom: innerHeight - 3 };
    const boxes = els.filter((el) => isConnected(el)).map((el) => boxHere(el))
      .filter((b) => b.width > 0 || b.height > 0);
    return boxes.length === 0 ? null : {
      left: Math.min(...boxes.map((b) => b.left)) - 5,
      top: Math.min(...boxes.map((b) => b.top)) - 5,
      right: Math.max(...boxes.map((b) => b.right)) + 5,
      bottom: Math.max(...boxes.map((b) => b.bottom)) + 5,
    };
  };
  const place = () => {
    const put = (el, name, px) => el.style.setProperty(name, `${px}px`, 'important');
    for (const part of mark?.parts ?? []) {
      const edge = aroundOf(part);
      for (const el of [part.outline, part.tab]) el.style.setProperty('visibility', edge ? 'visible' : 'hidden', 'important');
      if (!edge) continue;
      put(part.outline, 'left', edge.left);
      put(part.outline, 'top', edge.top);
      put(part.outline, 'width', edge.right - edge.left);
      put(part.outline, 'height', edge.bottom - edge.top);
      // Above the outline, else below it, else inside its top.
      const { width, height } = box(part.tab);
      const above = edge.top - height - 3;
      const below = edge.bottom + 3;
      const top = above >= 0 ? above : below + height <= innerHeight ? below : Math.max(edge.top, 0) + 3;
      put(part.tab, 'left', Math.max(2, Math.min(edge.left, innerWidth - width - 2)));
      put(part.tab, 'top', top);
    }
  };

  const unmark = () => {
    if (mark) {
      clearTimeout(mark.timer);
      removeEventListener('scroll', place, true);
      removeEventListener('resize', place, true);
      mark.host.remove();
      mark = null;
    }
    return { done: true };
  };

  const setMark = (ids, label, ms) => drawMark([{ els: ids.map(element) }], label, ms);
  // Each of `parts` has its own outline, around its `els` or the point `at`
  // tells, and a `label`. The first has that of the whole.
  const drawMark = (parts, label, ms) => {
    const [{ els = [] }] = parts;
    unmark();
    if (!root(document)) return { done: true };
    // A mark nobody can see tells nobody anything.
    const inView = els.some((el) => {
      const b = boxHere(el);
      return b.bottom > 0 && b.top < innerHeight && b.right > 0 && b.left < innerWidth;
    });
    if (els.length > 0 && !inView) reveal(els[0]);

    const colour = /^e\d+ waits/.test(label) ? '#b4581c' : '#7350cc';
    const host = styled(null, {
      all: 'initial', position: 'fixed', left: '0', top: '0', width: '0', height: '0',
      'z-index': '2147483647', 'pointer-events': 'none',
    });
    host.setAttribute('aria-hidden', 'true');
    const shadow = host.attachShadow({ mode: 'closed' });
    const drawn = parts.map((part, i) => {
      const outline = styled(shadow, {
        position: 'fixed', 'box-sizing': 'border-box', border: `2px ${i > 0 ? 'dashed' : 'solid'} ${colour}`,
        'border-radius': part.at ? '50%' : '8px', 'pointer-events': 'none',
      });
      const tab = styled(shadow, {
        position: 'fixed', display: 'flex', 'align-items': 'center', gap: '8px', padding: '3px 8px',
        background: colour, color: '#fff', 'border-radius': '4px', 'white-space': 'nowrap',
        font: '600 12px/14px -apple-system, system-ui, sans-serif', 'pointer-events': 'none',
      });
      styled(tab, {}).textContent = i > 0 ? part.label : label;
      return { els: [], ...part, outline, tab };
    });
    if (ms > 0) {
      const track = styled(drawn[0].tab, {
        width: '34px', height: '3px', 'border-radius': '2px', overflow: 'hidden',
        background: 'rgba(255, 255, 255, 0.4)',
      });
      // Its transform is left to the animation, so it is not one of the fixed styles.
      const bar = styled(track, { width: '100%', height: '100%', background: '#fff', 'transform-origin': 'left' });
      bar.animate([{ transform: 'scaleX(0)' }, { transform: 'scaleX(1)' }], { duration: ms, fill: 'forwards' });
    }
    hosts.add(host);
    appendChild(root(document), host);
    mark = { parts: drawn, host, timer: ms > 0 ? setTimeout(unmark, ms) : 0 };
    addEventListener('scroll', place, { capture: true, passive: true });
    addEventListener('resize', place, true);
    place();
    return { done: true };
  };

  // --- Waiting ----------------------------------------------------------

  const OFTEN = 50; // The text is not looked at more often than this,
  const SHARE = 4; // nor for more than one part in this many and one of the time,
  const SELDOM = 1000; // but this often also when no change was told.

  let waiting = null;

  // Ends the wait under way. `ago`: how many milliseconds before that the page
  // last changed, null when it did not while it was watched.
  const endWait = () => {
    let ago = null;
    if (waiting) {
      if (waiting.changed !== null) ago = Math.round(performance.now() - waiting.changed);
      waiting.observer?.disconnect();
      clearTimeout(waiting.timer);
      waiting = null;
    }
    return { done: true, ago };
  };

  const ours = ({ type, target, addedNodes, removedNodes }) => hosts.has(target)
    || (type === 'childList' && [...addedNodes, ...removedNodes].every((node) => hosts.has(node)));

  // The attributes that change what `read` shows. How an element looks is none
  // of them: many pages change styles and classes all the time.
  const TELLING = [
    'alt', 'aria-checked', 'aria-current', 'aria-disabled', 'aria-expanded', 'aria-hidden', 'aria-invalid', 'aria-label',
    'aria-labelledby', 'aria-level', 'aria-placeholder', 'aria-pressed', 'aria-selected', 'checked', 'contenteditable', 'disabled', 'hidden', 'href', 'inert', 'open',
    'placeholder', 'role', 'selected', 'tabindex', 'title', 'type', 'value',
  ];
  const UNREAD = new Set([...SILENT, 'link', 'meta']);
  const unread = (node) => nodeType(node) === 8 || (isElement(node) && UNREAD.has(tag(node)));
  // Whether a change may be one of what `read` shows.
  const tells = (record) => {
    if (ours(record)) return false;
    const { type, target, addedNodes, removedNodes } = record;
    if (type === 'attributes') return TELLING.includes(record.attributeName);
    const around = nodeType(target) === 3 ? parentNode(target) : target;
    if (around && unread(around)) return false;
    return type !== 'childList' || ![...addedNodes, ...removedNodes].every(unread);
  };

  // Every shadow root below `top` as well: an observer of the document sees
  // nothing of what is in one.
  const eachRoot = (top, all, act) => {
    act(top);
    for (const el of all(top, '*')) {
      const inner = shadowRoot(el);
      if (inner) eachRoot(inner, findInShadow, act);
    }
  };

  // Whether anything at all in the page changed since the last click or key.
  let stir = null;
  // `el`: what that is for; `typed`: with a text, so its own changes are none.
  // What it does that changes no element: a popover opens, a player starts,
  // something scrolls, a field gets another value.
  const STIRS = ['toggle', 'play', 'pause', 'scroll'];
  const MOST_HELD = 300;
  const heldBy = (field) => (['checkbox', 'radio'].includes(typeIn(field)) ? field.checked : field.value);
  // `text`: what the page showed before, for what may change by a style alone.
  const watchStir = (el, typed = false, text = null) => {
    stir?.end();
    // How the page was right before the press: `reveal` scrolls it too.
    let [places, fields] = [null, []];
    const placeOf = (view) => (nodeType(view) === 9 ? `${scrollX} ${scrollY}` : `${view.scrollLeft} ${view.scrollTop}`);
    const hear = (event) => {
      if (mine.moved || hosts.has(event.target)) return;
      if (event.type !== 'scroll') mine.end(true);
      else if (places && places.get(event.target) !== placeOf(event.target)) mine.end(true);
    };
    const mine = {
      moved: false,
      observer: new MutationObserver((records) => {
        if (records.every((r) => ours(r) || (typed && within(nodeType(r.target) === 3 ? parentNode(r.target) : r.target, el)))) return;
        mine.end(true);
      }),
      begin: () => {
        places = new Map([[document, placeOf(document)]]);
        for (let up = el; up; up = parentOf(up)) places.set(up, placeOf(up));
        fields = [...findInPage(document, 'input,select,textarea')].slice(0, MOST_HELD).filter((f) => !typed || f !== el).map((f) => [f, heldBy(f)]);
      },
      idle: () => !mine.moved && fields.every(([field, value]) => heldBy(field) === value) && (text === null || text === textNow()),
      end: (moved = false) => {
        mine.moved ||= moved;
        mine.observer.disconnect();
        for (const type of STIRS) removeEventListener(type, hear, true);
      },
    };
    stir = mine;
    for (const type of STIRS) addEventListener(type, hear, { capture: true, passive: true });
    eachRoot(document, findInPage, (top) => mine.observer.observe(top, {
      subtree: true, childList: true, characterData: true, attributes: true,
    }));
    return mine;
  };
  const textNow = () => render(root(document), false, MOST_PAGE).text;
  // For a drag, which changes much on its way: what counts is whether the page
  // is as it was when it is over.
  const watchNet = () => {
    stir?.end();
    const all = () => [
      ...childNodes(root(document))].filter((node) => isElement(node) && !hosts.has(node))
      .map((node) => outerHtml(node).replace(/ (class|style)=""/g, ''))
      .concat(textNow(), [...findInPage(document, 'input,select,textarea')].slice(0, MOST_HELD).map((field) => String(heldBy(field))));
    const was = all();
    const same = (now) => now.length === was.length && now.every((one, i) => one === was[i]);
    stir = { begin: () => {}, idle: () => same(all()), end: () => {} };
  };

  // Tells NyX once, as wait `n`, that `text` is on the page or, with `gone`,
  // no longer is; without a text, that the page has not changed for `rest`
  // milliseconds, and with `idle` when nothing at all did since the last click
  // or key. The answer says whether that is so already: of the second only with
  // `fresh`, for a page just loaded that has no script to change it. One wait
  // at a time.
  const startWait = (n, text, gone, rest, fresh) => {
    endWait();
    if (fresh && document.scripts.length === 0) return { holds: true };
    const flat = (s) => s.replace(/\s+/g, ' ');
    const want = text === null ? null : flat(composed(seenOf(text.replace(UNSAFE, ' ')))).trim();
    // What `read` shows, on one line.
    const holds = () => composed(flat(render(root(document), false, MOST_PAGE).text)).includes(want) !== gone;
    if (want !== null && holds()) return { holds: true };

    const now = () => performance.now();
    const told = () => {
      endWait();
      const idle = stir !== null && stir.idle();
      webkit.messageHandlers.nyx.postMessage(idle ? `${n} idle` : String(n));
    };
    const plan = (look, ms) => {
      clearTimeout(waiting.timer);
      waiting.timer = setTimeout(look, ms);
    };

    // An observer sees nothing of a shadow root it was not given, and nobody
    // tells of a new one. Whether there was one.
    const observed = new WeakSet();
    const follow = () => {
      let fresh = false;
      // A text can also come and go by a class or a style.
      const what = want === null ? { attributeFilter: TELLING } : { attributes: true, attributeOldValue: true };
      eachRoot(document, findInPage, (top) => {
        if (observed.has(top)) return;
        observed.add(top);
        fresh = true;
        waiting.observer.observe(top, { subtree: true, childList: true, characterData: true, ...what });
      });
      return fresh;
    };

    // Styles that only move or colour something show and hide no text.
    const shows = (style) => (style ?? '').match(/(^|;)\s*(display|visibility|content-visibility)\s*:[^;]*/gi)?.join() ?? '';
    const moves = ({ attributeName, target, oldValue }) =>
      attributeName === 'style' && shows(oldValue) === shows(attr(target, 'style'));
    const onChange = (changed) => new MutationObserver((records) => {
      if (!waiting) return;
      if (records.some(tells)) waiting.changed = now();
      changed?.(records);
    });

    if (want === null) {
      let from = now();
      const look = () => {
        // What is in a new shadow root may have come just now.
        const left = Math.max(from, waiting.changed ?? 0) + rest - now();
        if (left > 0) return plan(look, left);
        if (!follow()) return told();
        from = now();
        plan(look, rest);
      };
      waiting = { observer: onChange(null), timer: 0, changed: null };
      follow();
      plan(look, rest);
    } else {
      let free = now() + OFTEN; // When the text may be looked at again.
      let soon = false; // It will be then.
      const look = () => {
        const from = now();
        soon = false;
        let there = false;
        try {
          follow();
          there = holds();
        } catch {
          // A page can be in a state that cannot be read; it is looked at again.
        }
        if (there) return told();
        const pause = Math.max(OFTEN, SHARE * (now() - from));
        free = now() + pause;
        plan(look, Math.max(SELDOM, pause));
      };
      const changed = (records) => {
        if (soon || records.every((record) => ours(record) || moves(record))) return;
        soon = true;
        plan(look, Math.max(free - now(), 0));
      };
      waiting = { observer: onChange(changed), timer: 0, changed: null };
      follow();
      plan(look, SELDOM);
    }
    // One kept to go back to must not go on then.
    addEventListener('pagehide', endWait, true);
    return { holds: false };
  };

  // --- What the person edits --------------------------------------------

  let touched = null; // The fields edited since `watch`; null when not watching.

  // Listening from the start puts this before the page's own listeners,
  // which could otherwise keep an edit from it.
  const onEdit = (event) => {
    try {
      const target = event.composedPath()[0];
      if (!event.isTrusted || !(target instanceof Element)) return;
      secret(target);
      if (!touched) return;
      let el = target;
      while (el && !['field', 'area', 'select', 'check', 'radio'].includes(kindOf(el))) el = parentOf(el);
      if (el) touched.add(el);
    } catch {
      // An edit that cannot be noted must not disturb the page.
    }
  };
  const listen = () => {
    addEventListener('input', onEdit, true);
    addEventListener('change', onEdit, true);
  };
  listen();

  const watch = () => {
    listen(); // `document.open()` drops listeners; adding them twice changes nothing.
    touched = new Set();
    return { done: true };
  };

  const changes = () => {
    const els = [...(touched ?? [])].filter((el) => isConnected(el));
    touched = null;
    return {
      // Before the first snapshot no number is known to be free: those get 0.
      changes: els.map((el) => ({ id: numbers.get(el) ?? (unused > 0 ? number(el) : 0), name: nameOf(el) })),
      next: unused > 0 ? unused : null,
    };
  };

  // The largest thing in view whose words, if it has any, are only in its
  // picture: a canvas nothing is said of, or a picture that takes much of a
  // page with little else to read. What is there to look nice is none: it says
  // so, has text over it, or lets clicks through.
  const wordless = () => {
    const part = shownPart();
    const all = part.width * part.height;
    let [found, size] = [null, 0];
    for (const el of [...findInPage(document, 'canvas,img')].slice(0, 500)) {
      const canvas = tag(el) === 'canvas';
      if (!canvas && (tag(el) !== 'img' || hasAttr(el, 'alt'))) continue;
      const left = cross(box(el), part);
      if (!some(left) || left.width * left.height < Math.max(size, all * (canvas ? 0.1 : 0.3))) continue;
      const cut = cross(left, leftOf(el, part));
      if (!some(cut) || cut.width * cut.height < Math.max(size, all * (canvas ? 0.1 : 0.3))) continue;
      if (['aria-label', 'aria-labelledby', 'aria-describedby', 'title'].some((name) => tidy(attr(el, name) ?? ''))) continue;
      if (canvas && tidy(textIn(el))) continue;
      if (['presentation', 'none'].includes(roleOf(el)) || !visible(el) || opacityOf(el) < 0.3) continue;
      if (styleOf(el).pointerEvents === 'none' || !uncovered(el, cut)) continue;
      let quiet = false;
      for (let up = el; up; up = parentOf(up)) {
        quiet ||= attr(up, 'aria-hidden') === 'true' || hasAttr(up, 'inert')
          || (tag(up) === 'figure' && [...findAll(up, 'figcaption')].some((c) => tidy(textIn(c))));
      }
      if (quiet) continue;
      [found, size] = [{ el, part: cut, canvas }, cut.width * cut.height];
    }
    if (!found) return null;
    // The letters over it, and those anywhere in view.
    let [over, near] = [0, 0];
    const texts = walkerOf(document, root(document), 4);
    for (let n = 0, node = texts.nextNode(); node && n < 5000; n++, node = texts.nextNode()) {
      const letters = tidy(node.data).length;
      const parent = parentNode(node);
      if (letters === 0 || !parent || !isElement(parent) || SILENT.has(tag(parent))) continue;
      const range = createRange(document);
      range.selectNodeContents(node);
      const b = range.getBoundingClientRect();
      if (!some(cross(b, part)) || !visible(parent)) continue;
      near += letters;
      if (some(cross(b, found.part))) over += letters;
    }
    if (over > 20 || (!found.canvas && near > 400)) return null;
    return { id: number(found.el), canvas: found.canvas };
  };

  // `main`: also where in the text the main content is, null when the page does
  // not tell.
  const snapshot = (next, main = false) => {
    unused = Math.max(unused, next, 1);
    const seen = render(root(document), true, MOST_PAGE, main ? mainTurns() : null);
    const lacks = wordless(); // It may get a number.
    return {
      title: cut(tidy(title(document)), 300),
      url: location.href,
      next: unused,
      elements: seen.elements,
      more: seen.more,
      new: seen.fresh,
      retold: seen.retold,
      pdf: document.contentType === 'application/pdf',
      tables: seen.tables,
      code_blocks: seen.code_blocks,
      forms: seen.forms,
      text: seen.text,
      over: seen.over,
      main: seen.main ?? null,
      wordless: lacks,
    };
  };

  // `x`, `y`: for a click at that point, as `click` takes them.
  const describe = (id, x = null, y = null) => {
    const el = element(id);
    isStill(id, el, toldOf(el));
    if (x !== null) return landing(el, pointIn(el, x, y)?.el ?? el);
    const target = targetOf(el);
    if (target.submit) described.set(el, digest(target.submit));
    else described.delete(el);
    return { ...target, seen: keptOf(el) };
  };

  // --- Pages inside this one --------------------------------------------

  // Only a click at a point gets into one, and only into one of the same
  // site: the elements there have no number until then.

  const windowOf = getter(Document, 'defaultView');
  const viewOf = (node) => windowOf(ownerDocument(node));
  // The frame that `node` is in; null for what is in this page itself.
  const frameAround = (node) =>
    (ownerDocument(node) === document ? null : viewOf(node)?.frameElement ?? null);
  const inPage = (el) => {
    let node = el;
    while (node && isConnected(node) && ownerDocument(node) !== document) node = frameAround(node);
    return Boolean(node) && isConnected(node);
  };
  const onlyHere = (el, id) => {
    if (ownerDocument(el) !== document) {
      throw new Error(`e${id} is in a page inside this one, where NyX can only click`);
    }
  };

  // Where the page in `frame` starts, in the page that has the frame, and how
  // much larger it is drawn than it is laid out.
  const originOf = (frame) => {
    const b = box(frame);
    const style = styleOf(frame);
    const by = (drawn, laid) => (laid > 0 ? drawn / laid : 1);
    const wide = by(b.width, frame.offsetWidth);
    const high = by(b.height, frame.offsetHeight);
    return {
      left: b.left + wide * (frame.clientLeft + parseFloat(style.paddingLeft)),
      top: b.top + high * (frame.clientTop + parseFloat(style.paddingTop)),
      wide,
      high,
    };
  };

  // The box of `el` as this page has it, also of one in a frame.
  const boxHere = (el) => {
    let { left, top, width, height } = box(el);
    for (let frame = frameAround(el); frame; frame = frameAround(frame)) {
      const from = originOf(frame);
      left = from.left + left * from.wide;
      top = from.top + top * from.high;
      width *= from.wide;
      height *= from.high;
    }
    return { left, top, width, height, right: left + width, bottom: top + height };
  };

  // --- A point of the page ----------------------------------------------

  const pointed = method(Document, 'elementFromPoint');
  const pointedInShadow = method(ShadowRoot, 'elementFromPoint');
  // What the browser itself acts on when it is clicked.
  const NATIVE = new Set(['a', 'area', 'button', 'input', 'option', 'select', 'summary', 'textarea']);

  // The part of the page that shows, which is less once it is magnified.
  const shownPart = () => {
    const near = visualViewport;
    return near && near.scale !== 1
      ? { left: near.offsetLeft, top: near.offsetTop, width: near.width, height: near.height }
      : { left: 0, top: 0, width: innerWidth, height: innerHeight };
  };

  // The innermost element at a point of the window, with the point as the
  // page that has it counts. `far`: it is a frame of another site.
  const hit = (x, y) => {
    let from = document;
    let el = null;
    for (;;) {
      const inner = nodeType(from) === 9 ? pointed(from, x, y) : pointedInShadow(from, x, y);
      // A shadow root also tells of what is around it.
      if (!inner || (el !== null && rootOf(inner) !== from)) return el && { el, x, y, far: false };
      el = inner;
      const shadow = shadowRoot(el);
      if (shadow) {
        from = shadow;
      } else if (isFrame(el)) {
        const page = el.contentDocument;
        if (!page) return { el, x, y, far: true };
        const { left, top, wide, high } = originOf(el);
        x = (x - left) / wide;
        y = (y - top) / high;
        from = page;
      } else {
        return { el, x, y, far: false };
      }
    }
  };

  const within = (el, outer) => {
    for (let node = el; node; node = parentOf(node)) if (node === outer) return true;
    return false;
  };

  // Where a click at `x`, `y` lands in `owner`, which was told of. Null when
  // that is no longer there: what has a reference is clicked in its middle
  // then, as ever.
  const pointIn = (owner, x, y, none = `nothing was clicked at ${x},${y}`) => {
    const part = shownPart();
    const at = hit(part.left + x, part.top + y);
    if (at && !at.far && within(at.el, owner)) return at;
    if (kindOf(owner)) return null;
    throw new Error(`the page moved, so ${none}; look at it again`);
  };

  // What a click does that lands on `el` in `owner`, the one that is told of.
  const landing = (owner, el) => {
    // What the click itself lands on tells what it does.
    const target = targetOf(el);
    if (target.submit) described.set(owner, digest(target.submit));
    else described.delete(owner);
    return {
      ...target,
      id: number(owner),
      kind: kindOf(owner) ?? 'other',
      name: nameOf(owner),
      password: secret(owner),
      what: kindOf(owner) ? null : localName(owner),
      inside: ownerDocument(owner) !== document,
      seen: keptOf(owner),
    };
  };

  // As `describe` and `describeKey`, for what is at a point: the element with
  // a reference there, which gets one from `next` on when it has none, else
  // whatever is drawn there, named by `what`. `size`: how large the page
  // shows, which the point counts for.
  const describeAt = (x, y, next) => {
    unused = Math.max(unused, next, 1);
    const part = shownPart();
    if (x >= part.width || y >= part.height) {
      const size = `${Math.round(part.width)}x${Math.round(part.height)}`;
      throw new Error(`${x},${y} is outside the page as it shows, which is ${size} px; scroll first`);
    }
    const at = hit(part.left + x, part.top + y);
    if (!at) throw new Error(`there is nothing at ${x},${y}`);
    if (at.far) {
      throw new Error(`at ${x},${y} is a page of another site inside this one, which NyX cannot reach`);
    }
    let owner = at.el;
    while (owner && !kindOf(owner)) owner = parentOf(owner);
    const target = landing(owner ?? at.el, at.el);
    tellOne(owner ?? at.el);
    return { ...target, next: unused, size: [part.width, part.height] };
  };

  // --- What a picture shows ---------------------------------------------

  const MOST_MARKS = 300;
  const cross = (a, b) => {
    const left = Math.max(a.left, b.left);
    const top = Math.max(a.top, b.top);
    return {
      left, top,
      width: Math.min(a.left + a.width, b.left + b.width) - left,
      height: Math.min(a.top + a.height, b.top + b.height) - top,
    };
  };
  const some = (b) => b.width >= 2 && b.height >= 2;

  // What is left of `part` of the page once all that `el` is in cut it off.
  const leftOf = (el, part) => {
    let position = styleOf(el).position;
    for (let up = parentOf(el); up && !isPage(up) && position !== 'fixed'; up = parentOf(up)) {
      const style = styleOf(up);
      // It is laid out by the next one around it that is placed.
      if (position === 'absolute' && style.position === 'static') continue;
      if (style.display !== 'inline' && style.display !== 'contents'
        && (style.overflowX !== 'visible' || style.overflowY !== 'visible')) {
        part = cross(part, box(up));
      }
      position = style.position;
    }
    return part;
  };

  // Whether anything of `el` in `b` is not under something else.
  const uncovered = (el, b) =>
    [[0.5, 0.5], [0.15, 0.2], [0.85, 0.2], [0.15, 0.8], [0.85, 0.8]].some(([x, y]) => {
      const at = hit(b.left + b.width * x, b.top + b.height * y)?.el;
      return at && (within(at, el) || within(el, at) || acting(at) === acting(el));
    });

  // The first number for what gets one next, `next` or a later one.
  const numbersFrom = (next) => {
    unused = Math.max(unused, next, 1);
    return unused;
  };

  // --- Before a step lands ------------------------------------------------

  let aimed = null; // What keeps the last `aim` from its element, null for nothing.

  // What is over `el`, so that a person could not press it there; null for
  // nothing. `press`: only its middle counts, where a click goes. The box of a
  // check box or a radio button is often drawn over it by the page.
  const coverOf = (el, press) => {
    const drawn = ['checkbox', 'radio'].includes(typeIn(el)) ? parentOf(el) : el;
    const over = (x, y) => {
      const at = hit(x, y)?.el;
      return at && !within(at, drawn) && !within(el, at) && acting(at) !== acting(el) ? at : null;
    };
    const b = [...clientRects(el)].find(some);
    if (!b) return null;
    const { x, y } = middleOf(el);
    // Where the page has it, for one in a frame.
    const here = boxHere(el);
    const own = box(el);
    const wide = own.width > 0 ? here.width / own.width : 1;
    const high = own.height > 0 ? here.height / own.height : 1;
    const cover = over(here.left + (x - own.left) * wide, here.top + (y - own.top) * high);
    return cover && (press || !uncovered(el, here)) ? cover : null;
  };
  // Its outermost part that `el` is not in, by its number or its words.
  const coverName = (cover, el) => {
    let top = cover;
    for (let up = parentOf(top); up && !within(el, up); up = parentOf(up)) top = up;
    for (let node = cover; node; node = node === top ? null : parentOf(node)) {
      const id = numbers.get(node);
      if (id !== undefined && nameOf(node)) return `e${id} “${cut(nameOf(node), MOST_PLACE)}”`;
    }
    const said = cut(words(top), MOST_PLACE);
    return `<${tidy(localName(top))}>${said ? ` “${said}”` : ''}`;
  };

  // Tells NyX once, as wait `n`, when element `id` can be acted on: a person
  // sees it, it is not disabled, nothing is over it, and it is in the same
  // place for two frames. The answer says whether that is so already. It goes
  // on until `endWait`, or until the element has left the page, which the next
  // question about it tells.
  const aim = (n, id, press) => {
    endWait();
    let last = null;
    let shown = false; // It was scrolled to.
    let centred = false;
    // What is in the way now, null for nothing.
    const hinders = () => {
      const el = element(id);
      isStill(id, el, toldOf(el));
      if (disabled(el)) return `e${id} is disabled`;
      if (!visible(el)) return `e${id} is hidden now`;
      if (!shown) reveal(el);
      shown = true;
      const { left, top, width, height } = boxHere(el);
      const before = last;
      last = [left, top, width, height];
      // Nothing is drawn while the page is out of sight, so nothing moves.
      if (!document.hidden && !last.every((at, i) => at === before?.[i])) return `e${id} keeps moving`;
      const cover = coverOf(el, press);
      if (!cover) return null;
      if (!centred) {
        // From under what stays at the top or the bottom.
        centred = true;
        scrollTo(el, { block: 'center', inline: 'nearest', behavior: 'instant' });
      }
      return `e${id} is covered by ${coverName(cover, el)}`;
    };
    return clear(n, hinders);
  };

  // The same for a click at a point, once the page shows as large as it was,
  // `width` by `height`, when element `id` was found there: a question to the
  // person takes room from the page, which has it back only a moment after the
  // answer. What has a reference is found without the point too, so it does not
  // wait for a page that keeps another size.
  const RESIZES = 1000;
  const aimAt = (n, id, x, y, width, height) => {
    endWait();
    const began = performance.now();
    let last = null;
    return clear(n, () => {
      const el = element(id);
      isStill(id, el, toldOf(el));
      const part = shownPart();
      const { left, top, width: wide, height: high } = boxHere(el);
      const before = last;
      last = [left, top, wide, high];
      const other = part.width !== width || part.height !== height;
      const at = other ? null : hit(part.left + x, part.top + y);
      if (!at || at.far || !within(at.el, el)) {
        if (!kindOf(el) || performance.now() - began < RESIZES) {
          const why = other ? 'the page has another size now' : `something else is at ${x},${y} now`;
          return `${why}, so nothing was clicked; look at it again`;
        }
      }
      const moves = !document.hidden && !last.every((v, i) => v === before?.[i]);
      return moves ? `what is at ${x},${y} keeps moving` : null;
    });
  };

  // Tells NyX once, as wait `n`, when `hinders` finds nothing in the way.
  const clear = (n, hinders) => {
    aimed = hinders();
    if (aimed === null) return { holds: true };
    // A frame, or a moment where none is drawn.
    const next = () => {
      const mine = waiting;
      let went = false;
      const go = () => {
        if (went || waiting !== mine) return;
        went = true;
        clearTimeout(mine.timer);
        look();
      };
      mine.timer = setTimeout(go, OFTEN);
      requestAnimationFrame(go);
    };
    const look = () => {
      try {
        aimed = hinders();
      } catch (e) {
        aimed = e === STALE || e instanceof Other ? null : String(e?.message || e);
      }
      if (aimed !== null) return next();
      endWait();
      webkit.messageHandlers.nyx.postMessage(String(n));
    };
    waiting = { observer: null, timer: 0, changed: null };
    next();
    addEventListener('pagehide', endWait, true);
    return { holds: false };
  };
  // Ends that, and says what was in the way at last.
  const missed = () => {
    endWait();
    if (aimed !== null) throw new Error(aimed);
    return { done: true };
  };

  // The part of element `id` that is in view, and whether that is all of it.
  const partOf = (id, part) => {
    const el = element(id);
    if (!visible(el)) throw new Error(`e${id} is not shown on the page`);
    const frame = frameAround(el);
    let all = boxHere(el);
    if (!frame && !some(all)) {
      // What is in it can show though it has no size of its own.
      const range = createRange(document);
      range.selectNodeContents(el);
      all = range.getBoundingClientRect();
    }
    const left = cross(all, frame ? cross(part, boxHere(frame)) : leftOf(el, part));
    if (some(left)) {
      const cut = all.width - left.width > 1 || all.height - left.height > 1;
      return { box: [left.left - part.left, left.top - part.top, left.width, left.height], cut };
    }
    if (frame || !some(all)) throw new Error(`e${id} is not in view`);
    // How far what scrolls around it has to go.
    const view = rollerOf(parentOf(el));
    const page = view === pageView();
    const around = page ? part : box(view);
    const far = all.top + Math.min(all.height, around.height) / 2 - around.top - around.height / 2;
    const screens = Math.min(Math.max(Math.round(Math.abs(far) / Math.max(around.height * 0.875, 40)), 1), 100);
    if (Math.abs(far) < around.height / 2) throw new Error(`e${id} is not in view: it is beside what shows, or cut off by what is around it`);
    const way = far > 0 ? 'down' : 'up';
    throw new Error(`e${id} is out of view; scroll there first: nyx web scroll ${way} ${screens}${page ? '' : ` e${id}`}`);
  };

  // Where the fields are whose text is not to be told, also those in pages
  // of the same site inside this one.
  const hiddenFields = () => {
    const found = [];
    const search = (from) => {
      for (const el of nodeType(from) === 9 ? findInPage(from, '*') : findInShadow(from, '*')) {
        if (shadowRoot(el)) search(shadowRoot(el));
        if (holdsSecret(el)) found.push(boxHere(el));
        if (!['iframe', 'frame'].includes(tag(el))) continue;
        let inner = null;
        try {
          inner = el.contentDocument;
        } catch {
          // Of another site.
        }
        if (inner) search(inner);
      }
    };
    search(document);
    return found;
  };

  // How large the page shows, and how far it is scrolled. `next`: also where
  // each element with a reference is, numbered from there on as a `snapshot`
  // does; null for none. `id`: also where that element is. `words`: the
  // picture is to be read, so also what must not be.
  const look = (next, id = null, words = false) => {
    const part = shownPart();
    const things = [];
    const flat = (b) => [b.left - part.left, b.top - part.top, b.width, b.height];
    // Of a step that is over: no picture has it. Chrome sends what it drew last,
    // which has it still until the page is drawn again.
    if (mark?.timer) {
      unmark();
      if (real) return handed([['frame']], () => look(next, id, words));
    }
    if (next !== null) {
      unused = Math.max(unused, next, 1);
      render(root(document), true, MOST_PAGE);
      for (const [id, ref] of byNumber) {
        const el = ref.deref();
        if (things.length >= MOST_MARKS) break;
        if (!el || !isConnected(el) || ownerDocument(el) !== document || !kindOf(el) || !visible(el)) continue;
        const left = leftOf(el, part);
        const boxes = [...clientRects(el)].slice(0, 4).map((b) => cross(b, left)).filter(some);
        if (boxes.length === 0 || !boxes.some((b) => uncovered(el, b))) continue;
        let texts = boxes;
        if (!CONTROLS.has(tag(el))) {
          const range = createRange(document);
          range.selectNodeContents(el);
          texts = [...range.getClientRects()].slice(0, 12).map((b) => cross(b, left)).filter(some);
        }
        things.push({ id, name: cut(nameOf(el), 80), boxes: boxes.map(flat), texts: texts.map(flat) });
      }
    }
    return {
      width: part.width,
      height: part.height,
      x: Math.round(scrollX),
      y: Math.round(scrollY),
      things,
      next: unused > 0 ? unused : null,
      part: id === null ? null : partOf(id, part),
      hidden: words ? hiddenFields().map((b) => cross(b, part)).filter(some).map(flat) : [],
      language: words ? attr(root(document), 'lang') : null,
    };
  };

  // --- Scrolling --------------------------------------------------------

  let rolling = null; // The way that is under way, until `rolled` ends it.

  const canRoll = (el) =>
    !isPage(el) && el.scrollHeight > el.clientHeight + 1 && /auto|scroll|overlay/.test(styleOf(el).overflowY);
  const pageView = () => document.scrollingElement ?? root(document);
  const pageRolls = () => {
    const view = pageView();
    if (view.scrollHeight <= view.clientHeight + 1) return false;
    // The rule of the body goes for the page when the root has none.
    const own = styleOf(root(document)).overflowY;
    const body = bodyOf(document);
    return !/hidden|clip/.test(own === 'visible' && body ? styleOf(body).overflowY : own);
  };
  // What scrolls: `el` or the nearest one around it; without `el` the page,
  // or what is in the middle of one that stands still.
  const rollerOf = (el) => {
    let up = el;
    if (!up && !pageRolls()) up = hit(innerWidth / 2, innerHeight / 2)?.el;
    while (up && !canRoll(up)) up = parentOf(up);
    return up ?? pageView();
  };

  const edgeOf = (view) => {
    const most = view.scrollHeight - view.clientHeight;
    if (most <= 1) return 'all';
    if (view.scrollTop >= most - 1) return 'bottom';
    return view.scrollTop <= 1 ? 'top' : null;
  };

  // Starts to scroll `screens` of them `way`. `ms`: when to ask `rolled`.
  const roll = (id, way, screens) => {
    const view = rollerOf(id === null ? null : element(id));
    const seen = id === null ? null : keptOf(element(id));
    const from = view.scrollTop;
    // A little of what was there stays, as with Page Down.
    const far = screens * Math.max(view.clientHeight * 0.875, 40);
    const end = () => {
      const most = Math.max(view.scrollHeight - view.clientHeight, 0);
      const to = { top: 0, bottom: most, up: from - far, down: from + far }[way];
      return Math.min(Math.max(to, 0), most);
    };
    const go = (top) => view.scrollTo({ top, behavior: 'instant' });
    if (Math.abs(end() - from) < 1) {
      // Asked again once the page is at rest: it may be loading more.
      rolling = { view, over: true, text: textIn(view) };
      return { done: true, ms: 0, edge: edgeOf(view), seen };
    }
    const ms = Math.min(240 + 60 * Math.abs(end() - from) / Math.max(view.clientHeight, 40), 900);
    const began = performance.now();
    const mine = { view, over: false, text: textIn(view), finish: () => go(end()) };
    rolling = mine;
    const step = () => {
      if (rolling !== mine) return;
      const t = Math.min((performance.now() - began) / ms, 1);
      go(from + (end() - from) * (t < 0.5 ? 2 * t * t : 1 - 2 * (1 - t) * (1 - t)));
      if (t < 1) requestAnimationFrame(step);
      else mine.over = true;
    };
    requestAnimationFrame(step);
    return { done: true, ms: Math.ceil(ms), edge: null, seen };
  };

  // Ends it, also where nothing moves by itself as the page is hidden.
  const rolled = () => {
    const mine = rolling;
    rolling = null;
    if (!mine || !isConnected(mine.view)) return { done: true, ms: 0, edge: null };
    if (!mine.over) mine.finish();
    // A list that takes away at its start what it adds at its end is as long
    // as before, and stands at its end though it got more.
    return { done: true, ms: 0, edge: edgeOf(mine.view), other: textIn(mine.view) !== mine.text };
  };
  const stay = () => {
    rolling = null;
    return { done: true };
  };

  // --- What an agent points at ------------------------------------------

  // Beside the mark further up, which is NyX's own and tells what it does or
  // asks. These words are the agent's, and a page may have talked it into them:
  // whatever they say they look the same, begin with who says them, and look
  // like nothing of NyX's. Neither mark takes the other away.
  const SVG = 'http://www.w3.org/2000/svg';
  const [LINE, HALO, PAPER, INK] = ['#0b8a9c', '#ffffff', '#f2fbfc', '#0c2a31'];
  const AROUND = 5; // From an element to the line around it,
  const THICK = 3; // which is this wide,
  const RING = 2; // and has a ring outside, to be seen on any page.
  const STRIP = 8; // What the line takes of the page with that, also in a corner.
  const LONG = 26; // The arrow,
  const WIDE = 14; // and its head.
  const FREE = 6; // At the edges of the view.
  const WIDEST = 320;
  const LEAST = 160; // Words are made no narrower than this to have them beside it.
  const MOST_SAID = 200;
  const SLOW = 120; // How often it is looked whether anything moved,
  const FRAMES_ON = 10; // and in how many frames after something did.
  const VEILED = 4000; // No longer than this out of sight for a picture.

  let pointing = null;

  // Styles are only set anew when they are others: most of the time nothing moves.
  const dress = (el, styles) => {
    for (const [name, value] of Object.entries(styles)) {
      if (el.style.getPropertyValue(name) !== value) el.style.setProperty(name, value, 'important');
    }
  };
  const between = (least, n, most) => Math.max(least, Math.min(n, most));

  // What shows of the page, without the bars that scroll it.
  const openPart = () => {
    const [part, near] = [shownPart(), visualViewport];
    return near ? { ...part, width: Math.min(part.width, near.width), height: Math.min(part.height, near.height) } : part;
  };

  // The same where `el` is.
  const roomOf = (el) => {
    let part = openPart();
    for (let frame = frameAround(el); frame; frame = frameAround(frame)) part = cross(part, boxHere(frame));
    return ownerDocument(el) === document ? leftOf(el, part) : part;
  };

  // An element that is pointed at: where it is, and what cuts it off there.
  const spotOn = (el) => ({ el, box: () => boxHere(el), room: () => roomOf(el) });
  // The same for a part of the page: it goes where the element under its
  // middle goes, and what that has in it.
  const spotAt = ({ left, top, width, height }) => {
    const el = hit(left + width / 2, top + height / 2)?.el ?? root(document);
    const whole = [root(ownerDocument(el)), bodyOf(ownerDocument(el))].includes(el);
    const went = () => (whole ? [0, 0] : [el.scrollLeft, el.scrollTop]);
    const [was, from] = [boxHere(el), went()];
    const seen = () => some(cross(boxHere(el), roomOf(el)));
    const shown = seen();
    return {
      el,
      box: () => {
        const [b, to] = [boxHere(el), went()];
        return { left: left + b.left - was.left + from[0] - to[0], top: top + b.top - was.top + from[1] - to[1], width, height };
      },
      room: () => (shown && !seen() ? roomOf(el) : openPart()),
    };
  };

  // The line around what shows of `spot`, with its ring; null when nothing does.
  const lineAround = (spot, part) => {
    const b = cross(spot.box(), spot.room());
    if (b.width <= 0 || b.height <= 0) return null;
    const out = AROUND + THICK + RING;
    const left = Math.round(Math.max(b.left - out, part.left));
    const top = Math.round(Math.max(b.top - out, part.top));
    return {
      left, top,
      width: Math.round(Math.min(b.left + b.width + out, part.left + part.width)) - left,
      height: Math.round(Math.min(b.top + b.height + out, part.top + part.height)) - top,
    };
  };

  // How much of use the words would hide at `place`: more for what else is
  // outlined than for what can be pressed or written in, and that more than text.
  const EVERY = 16;
  const hiddenBy = (place, others) => {
    const [right, bottom] = [place.left + place.width, place.top + place.height];
    let sum = 0;
    for (let x = place.left + EVERY / 2; x < right; x += EVERY) {
      for (let y = place.top + EVERY / 2; y < bottom; y += EVERY) {
        if (others.some((b) => x >= b.left && x < b.left + b.width && y >= b.top && y < b.top + b.height)) sum += 20;
        const el = hit(x, y)?.el;
        let used = false;
        for (let up = el, n = 0; up && n < 4 && !used; up = parentOf(up), n++) used = kindOf(up) !== null;
        if (used) sum += 5;
        else if (el && [...childNodes(el)].some((node) => nodeType(node) === 3 && textIn(node).trim() !== '')) sum += 1;
      }
    }
    return sum;
  };

  // Where the words go for a `line`, and the way the arrow shows from them:
  // beside it where there is room, and where they hide least; inside it when it
  // takes all of the view. They stay on that side while there is room, as nobody
  // can read what jumps about. `sized` gives how large they are at most so wide.
  const wordsBy = (line, others, sized, part, was) => {
    const [right, bottom] = [part.left + part.width, part.top + part.height];
    const all = part.width - 2 * FREE;
    const along = (from, long, own, low, high) => Math.round(between(low + FREE, from + long / 2 - own / 2, high - FREE - own));
    const at = (way) => {
      const across = { left: right - FREE - line.left - line.width - LONG, right: line.left - LONG - part.left - FREE }[way] ?? all;
      const { width, height } = sized(Math.max(across, LEAST));
      const [x, y] = [along(line.left, line.width, width, part.left, right), along(line.top, line.height, height, part.top, bottom)];
      const [left, top] = {
        up: [x, line.top + line.height + LONG],
        down: [x, line.top - LONG - height],
        left: [line.left + line.width + LONG, y],
        right: [line.left - LONG - width, y],
      }[way];
      const fits = left >= part.left + FREE && top >= part.top + FREE && left + width <= right - FREE && top + height <= bottom - FREE;
      return fits ? { way, left, top, width, height } : null;
    };
    const kept = was && at(was);
    if (kept) return kept;
    let [best, least] = [null, Infinity];
    for (const place of ['up', 'down', 'left', 'right'].map(at)) {
      const hides = place ? hiddenBy(place, others) : Infinity;
      if (hides < least) [best, least] = [place, hides];
    }
    if (best) return { ...best, ...at(best.way) };
    const { width, height } = sized(all);
    const inside = { way: 'up', left: along(line.left, line.width, width, part.left, right), inside: true };
    return { ...inside, top: along(line.top, 2 * (RING + THICK + LONG) + height, height, part.top, bottom), width, height };
  };

  // The same for what is out of view, or scrolled off in what it is in: at the
  // edge it is behind.
  const wordsTo = (b, room, sized, part) => {
    const { width, height } = sized(part.width - 2 * FREE);
    const edge = some(cross(room, part)) ? cross(room, part) : part;
    const [right, bottom] = [edge.left + edge.width, edge.top + edge.height];
    let way = 'down';
    if (b.top + b.height <= edge.top) way = 'up';
    else if (b.top < bottom && b.left + b.width <= edge.left) way = 'left';
    else if (b.top < bottom && b.left >= right) way = 'right';
    const x = Math.round(between(edge.left + FREE + WIDE, b.left + b.width / 2, right - FREE - WIDE));
    const y = Math.round(between(edge.top + FREE + WIDE, b.top + b.height / 2, bottom - FREE - WIDE));
    const inX = (left) => Math.round(between(part.left + FREE, left, part.left + part.width - FREE - width));
    const inY = (top) => Math.round(between(part.top + FREE, top, part.top + part.height - FREE - height));
    const [high, low] = [Math.round(edge.top + FREE), Math.round(bottom - FREE)];
    const [near, far] = [Math.round(edge.left + FREE), Math.round(right - FREE)];
    const place = {
      up: { way, tip: { left: x, top: high }, left: inX(x - width / 2), top: inY(high + LONG) },
      down: { way, tip: { left: x, top: low }, left: inX(x - width / 2), top: inY(low - LONG - height) },
      left: { way, tip: { left: near, top: y }, left: inX(near + LONG), top: inY(y - height / 2) },
      right: { way, tip: { left: far, top: y }, left: inX(far - LONG - width), top: inY(y - height / 2) },
    }[way];
    return { ...place, width, height };
  };

  // The tip of the arrow from the words at `place` to `line`.
  const tipOn = (line, { way, left, top, width, height, inside }) => {
    const [right, bottom] = [line.left + line.width, line.top + line.height];
    const x = Math.round(between(line.left, between(left + WIDE, line.left + line.width / 2, left + width - WIDE), right));
    const y = Math.round(between(line.top, between(top + WIDE, line.top + line.height / 2, top + height - WIDE), bottom));
    if (inside) return { left: x, top: top - LONG };
    return { up: { left: x, top: bottom }, down: { left: x, top: line.top }, left: { left: right, top: y }, right: { left: line.left, top: y } }[way];
  };

  // The arrow that goes `way`, to its `tip`: its box, and its shape in that.
  const arrowTo = (way, tip) => {
    const box = {
      up: { left: tip.left - WIDE / 2, top: tip.top, width: WIDE, height: LONG },
      down: { left: tip.left - WIDE / 2, top: tip.top - LONG, width: WIDE, height: LONG },
      left: { left: tip.left, top: tip.top - WIDE / 2, width: LONG, height: WIDE },
      right: { left: tip.left - LONG, top: tip.top - WIDE / 2, width: LONG, height: WIDE },
    }[way];
    // One that goes up, from its tip on: how far across, and how far down.
    const shape = [[7, 1], [13, 11], [9, 11], [9, LONG], [5, LONG], [5, 11], [1, 11]];
    const turned = shape.map(([x, y]) => ({ up: [x, y], down: [x, LONG - y], left: [y, x], right: [LONG - y, x] })[way]);
    return { box, path: `M${turned.map((p) => p.join(' ')).join('L')}Z` };
  };

  // Puts all of it where it belongs now, and tells what it takes of the view.
  const lay = () => {
    const { host, layer, spots, lines, words, arrow } = pointing;
    const part = openPart();
    const first = spots[0];
    const b = first.box();
    if (!(b.width > 0 && b.height > 0) || !visible(first.el)) {
      dress(layer, { display: 'none' });
      return [];
    }
    dress(layer, { display: 'block' });
    // A page that moves its root moves what is fixed in it as well.
    const off = box(host);
    const set = (el, { left, top, width, height }) => dress(el, {
      left: `${left - off.left}px`, top: `${top - off.top}px`, width: `${width}px`, height: `${height}px`,
    });
    const around = spots.map((spot, i) => (i === 0 || (inPage(spot.el) && visible(spot.el)) ? lineAround(spot, part) : null));
    const sized = (most) => {
      dress(words, { 'max-width': `${Math.min(WIDEST, Math.floor(most)) - 2 * RING}px` });
      return { width: words.offsetWidth + 2 * RING, height: words.offsetHeight + 2 * RING };
    };
    const place = around[0]
      ? wordsBy(around[0], around.slice(1).filter(Boolean), sized, part, pointing.way)
      : wordsTo(b, first.room(), sized, part);
    if (around[0]) pointing.way = place.inside ? null : place.way;
    dress(words, { left: `${place.left + RING - off.left}px`, top: `${place.top + RING - off.top}px` });
    const shaft = arrowTo(place.way, place.tip ?? tipOn(around[0], place));
    set(arrow, shaft.box);
    if (attr(arrow.firstChild, 'd') !== shaft.path) arrow.firstChild.setAttribute('d', shaft.path);
    const areas = [place, shaft.box];
    lines.forEach((el, i) => {
      const line = around[i];
      dress(el, { display: line ? 'block' : 'none' });
      if (!line) return;
      const { left, top, width, height } = line;
      set(el, { left: left + RING, top: top + RING, width: Math.max(width - 2 * RING, 0), height: Math.max(height - 2 * RING, 0) });
      areas.push(
        { left, top, width, height: STRIP }, { left, top: top + height - STRIP, width, height: STRIP },
        { left, top, width: STRIP, height }, { left: left + width - STRIP, top, width: STRIP, height },
      );
    });
    return areas.map((a) => [a.left - part.left, a.top - part.top, a.width, a.height].map(Math.round));
  };

  const tellPoint = (n, what) => webkit.messageHandlers.nyx.postMessage(`point ${n} ${what}`);
  const unpoint = (why = null) => {
    if (pointing) {
      const { n, host, unveils, ends } = pointing;
      pointing = null;
      clearTimeout(unveils);
      for (const end of ends) end();
      host.remove();
      if (why) tellPoint(n, why);
    }
    return { done: true };
  };

  // Whether what the words are beside has left the page, or is another thing
  // now than was told, as in a list that uses its rows again.
  const lost = (mine) => {
    const { el } = mine.spots[0];
    if (!inPage(el)) return true;
    const now = performance.now();
    if (!mine.told || now - mine.looked < 1000) return false;
    mine.looked = now;
    return becameOther(el, mine.told) !== null;
  };

  // Over the page; and over a dialog or the like that is over all of that, when
  // what is pointed at is in one.
  const lift = ({ host, spots }) => {
    appendChild(root(document), host);
    let over = false;
    try {
      for (let up = spots[0].el; up && !over; up = parentOf(up)) over = matches(up, ':modal, :popover-open, :fullscreen');
    } catch {
      // Not known here.
    }
    if (!over || typeof host.showPopover !== 'function') return;
    host.setAttribute('popover', 'manual');
    host.showPopover();
  };

  const follow = () => {
    const mine = pointing;
    if (!mine) return;
    if (lost(mine)) {
      unpoint('gone');
      return;
    }
    // A page can throw out what it does not know, but not for ever.
    if (!isConnected(mine.host) && mine.thrown++ < 20) lift(mine);
    const takes = lay().join(' ');
    mine.still = takes === mine.takes ? mine.still + 1 : 0;
    mine.takes = takes;
    if (takes !== mine.said && performance.now() - mine.saidAt >= 50) {
      [mine.said, mine.saidAt] = [takes, performance.now()];
      tellPoint(mine.n, `at ${takes}`);
    }
    // In frames while something moves, which a page nobody sees has none of.
    const turn = ++mine.turn;
    const next = () => {
      if (pointing === mine && mine.turn === turn) follow();
    };
    setTimeout(next, SLOW);
    if (mine.still < FRAMES_ON) requestAnimationFrame(next);
  };

  // Shows `text` as the agent's beside the first of these elements, or beside
  // `area`: a part of the page as it shows. `n`: what NyX calls it.
  const pointAt = (n, ids, area, text) => {
    const els = ids.map(element);
    els.forEach((el, i) => {
      isStill(ids[i], el, toldOf(el));
      if (!visible(el)) throw new Error(`e${ids[i]} is hidden now`);
    });
    const part = shownPart();
    if (area && (area[0] >= part.width || area[1] >= part.height)) {
      const size = `${Math.round(part.width)}x${Math.round(part.height)}`;
      throw new Error(`${area.join()} is outside the page as it shows, which is ${size} px; scroll first`);
    }
    unpoint();
    const cutOff = (el) => {
      const [b, seen] = [boxHere(el), cross(boxHere(el), roomOf(el))];
      return seen.width < Math.min(b.width, part.width) - 1 || seen.height < Math.min(b.height, part.height) - 1;
    };
    if (els.length > 0 && cutOff(els[0])) scrollTo(els[0], { block: 'center', inline: 'nearest', behavior: 'instant' });
    const spots = area
      ? [spotAt(cross({ left: part.left + area[0], top: part.top + area[1], width: area[2], height: area[3] }, part))]
      : els.map(spotOn);

    // Under NyX's own mark: these words never hide what that asks.
    const host = styled(null, {
      all: 'initial', display: 'block', position: 'fixed', left: '0', top: '0', width: '0', height: '0', overflow: 'visible',
      'z-index': '2147483646', 'pointer-events': 'none', 'user-select': 'none', '-webkit-user-select': 'none', direction: 'ltr',
    });
    host.setAttribute('aria-hidden', 'true');
    const layer = styled(host.attachShadow({ mode: 'closed' }), { 'pointer-events': 'none' });
    const lines = spots.map(() => styled(layer, {
      position: 'fixed', 'box-sizing': 'border-box', border: `${THICK}px solid ${LINE}`, 'border-radius': '8px',
      'box-shadow': `0 0 0 ${RING}px ${HALO}, inset 0 0 0 1px ${HALO}`,
    }));
    const arrow = appendChild(layer, create(document, SVG, 'svg'));
    dress(arrow, { position: 'fixed', overflow: 'visible' });
    const drawn = appendChild(arrow, create(document, SVG, 'path'));
    const paints = { fill: LINE, stroke: HALO, 'stroke-width': '3', 'stroke-linejoin': 'round', 'paint-order': 'stroke' };
    for (const [name, value] of Object.entries(paints)) drawn.setAttribute(name, value);
    const words = styled(layer, {
      position: 'fixed', 'box-sizing': 'border-box', width: 'max-content', padding: '7px 11px',
      background: PAPER, color: INK, border: `2px solid ${LINE}`, 'border-radius': '10px', 'box-shadow': `0 0 0 ${RING}px ${HALO}`,
      font: '500 13px/19px -apple-system, BlinkMacSystemFont, system-ui, sans-serif', 'text-align': 'left',
      'white-space': 'normal', 'overflow-wrap': 'anywhere',
    });
    styled(words, { display: 'inline', 'font-weight': '700', color: '#07687a' }).textContent = 'Agent: ';
    // Written from right to left they stay behind that all the same.
    const said = styled(words, { display: 'inline', 'unicode-bidi': 'isolate' });
    said.setAttribute('dir', 'auto');
    said.textContent = cut(composed(seenOf(safe(text))).replace(/\s+/g, ' ').trim(), MOST_SAID) || 'look here';

    hosts.add(host);
    const mine = {
      n, host, layer, spots, lines, words, arrow, unveils: 0, ends: [], way: null, turn: 0, still: 0, thrown: 0,
      told: els.length > 0 ? toldOf(els[0]) : null, looked: performance.now(), takes: '', said: '', saidAt: 0,
    };
    // A click of the person in it says that they saw it. One that NyX makes
    // does not: `later` is what is left to do of that. A key that clicks has no
    // place.
    const clicked = (event) => {
      if (!event.isTrusted || later !== null) return;
      const inside = (b) => event.clientX >= b.left && event.clientX < b.left + b.width && event.clientY >= b.top && event.clientY < b.top + b.height;
      const placed = event.detail > 0 && event.view === window;
      const hits = (spot) => (!area && within(under(event), spot.el)) || (placed && inside(cross(spot.box(), spot.room())));
      if (mine.spots.some((spot) => inPage(spot.el) && hits(spot))) unpoint('clicked');
    };
    const move = () => follow();
    const leave = () => unpoint();
    addEventListener('scroll', move, { capture: true, passive: true });
    addEventListener('resize', move, true);
    addEventListener('pagehide', leave, true);
    mine.ends.push(hearing(els.map(viewOf).filter(Boolean), ['click'], clicked), () => {
      removeEventListener('scroll', move, true);
      removeEventListener('resize', move, true);
      removeEventListener('pagehide', leave, true);
    });
    pointing = mine;
    lift(mine);
    const areas = lay();
    [mine.said, mine.saidAt] = [areas.join(' '), performance.now()];
    follow();
    return { names: els.map(nameOf), areas };
  };

  // Out of sight for a picture of the page, and back.
  const veil = (on) => {
    const mine = pointing;
    if (mine) {
      clearTimeout(mine.unveils);
      dress(mine.layer, { visibility: on ? 'hidden' : 'visible' });
      if (on) mine.unveils = setTimeout(veil, VEILED, false);
    }
    return { done: true };
  };

  // --- Answers ----------------------------------------------------------

  // Half of a character pair is not valid text and would spoil the JSON.
  const json = (value) =>
    JSON.stringify(value, (_, v) => (typeof v === 'string' ? v.replace(/[\ud800-\udfff]/gu, '\ufffd') : v));
  const mouse = mouseWith({
    real, handed, hearing, under, swallow, send, matches, scrollTo, setRange: setInputValue, isConnected, isHtml, tag, typeIn, styleOf, parentOf,
    element, kindOf, frameAround, visible, disabled, toldOf, tellOne, isStill, Other, landing, forget: (el) => described.delete(el),
    takesText, isEditor, hasPanel, NATIVE, within, lands, hit, shownPart, boxHere, pointOf, pointIn, reveal, coverOf, coverName,
    mouseAt, point, focusAt, viewOf, watchStir, watchNet, textNow, clear, endWait, drawMark, numbersFrom,
  });
  const pilot = pilotWith({
    hit, boxHere, originOf, roomOf, shownPart, cross, uncovered, visible, inPage, isPage, kindOf, roleOf, nameBy, leadsTo, words, secret,
    seenField, opacityOf, styleOf, tidy, childrenOf, parentOf, frameAround, viewOf, isEditor, editable, isHtml, isElement, tag, attr, box,
    localName, nodeType, parentNode, isConnected, ownerDocument, shadowRoot, textIn, createRange, bodyOf, root, SILENT, CONTROLS,
    tellingOf, inRow: (el, told) => rowNow(el, told).inRow, summaryOf, following: followWith({ boxHere, roomOf, cross, parentOf, frameAround, rootOf, nodeType, ownerDocument, windowOf }),
  });

  const phone = phoneWith({
    real, handed, atEnd, send, command, numbers, byNumber, tellings, described, tellOne, landing, click, describeKey, pressKey, hit, kindOf, parentOf,
    shownPart, styleOf, focused, isPage, isFrame, isEditor, takesText, isConnected, carets, putCaret, keepCaret, keyFor, madeKey, root,
  });

  const answer = (f) => (...args) => {
    try {
      return json(f(...args));
    } catch (e) {
      if (e instanceof Other) return json({ became: e.message });
      return json(e === STALE ? { stale: true } : { error: String(e?.message || e) });
    }
  };

  Object.defineProperty(globalThis, '__nyx', {
    value: Object.freeze({
      snapshot: answer(snapshot),
      untold: answer(untold),
      describe: answer(describe),
      seek: answer(seek),
      goOn: answer(nextPart),
      halt: answer(halt),
      click: answer(click),
      describeKey: answer(describeKey),
      pressKey: answer(pressKey),
      fill: answer(fill),
      read: answer(read),
      mark: answer(setMark),
      unmark: answer(unmark),
      wait: answer(startWait),
      endWait: answer(endWait),
      aim: answer(aim),
      aimAt: answer(aimAt),
      missed: answer(missed),
      watch: answer(watch),
      changes: answer(changes),
      describeAt: answer(describeAt),
      look: answer(look),
      roll: answer(roll),
      rolled: answer(rolled),
      stay: answer(stay),
      hover: answer(mouse.hover),
      aimDrag: answer(mouse.aimDrag),
      describeDrag: answer(mouse.describeDrag),
      markDrag: answer(mouse.markDrag),
      drag: answer(mouse.drag),
      point: answer(pointAt),
      unpoint: answer(() => unpoint()),
      veil: answer(veil),
      pilotOver: answer(pilot.over),
      pilotPick: answer(pilot.pick),
      pilotKeep: answer(pilot.keep),
      pilotRest: answer(pilot.rest),
      phoneTap: answer(phone.tap),
      phoneScroll: answer(phone.scroll),
      phoneType: answer(phone.type),
      phonePress: answer(phone.press),
    }),
  });
})();
