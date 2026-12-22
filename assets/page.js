// What NyX runs in a browsed page: it reads the page as text with numbered
// elements (`e14`) and acts on them. It lives in a content world of its own,
// so the page's scripts cannot reach it, but the document is the page's, and
// nothing found in it is trusted. Every function answers with a JSON string:
// what it is asked for, `{"error": "..."}`, or `{"stale": true}` when an
// element has left the page. `src/pagescript.rs` builds the calls and reads
// the answers.
(() => {
  'use strict';
  if (typeof globalThis.__nyx?.snapshot === 'function') return;

  const MOST_ELEMENTS = 400;
  const MOST_TEXT = 60000;
  const MOST_NAME = 80;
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
  const isConnected = getter(Node, 'isConnected');
  const ownerDocument = getter(Node, 'ownerDocument');
  const baseUrl = getter(Node, 'baseURI');
  const appendChild = method(Node, 'appendChild');
  const localName = getter(Element, 'localName');
  const namespace = getter(Element, 'namespaceURI');
  const shadowRoot = getter(Element, 'shadowRoot');
  const assignedSlot = getter(Element, 'assignedSlot');
  const attr = method(Element, 'getAttribute');
  const hasAttr = method(Element, 'hasAttribute');
  const matches = method(Element, 'matches');
  const findAll = method(Element, 'querySelectorAll');
  const clientRects = method(Element, 'getClientRects');
  const box = method(Element, 'getBoundingClientRect');
  const scrollTo = method(Element, 'scrollIntoView');
  const innerText = getter(HTMLElement, 'innerText');
  const focus = method(HTMLElement, 'focus');
  const press = method(HTMLElement, 'click');
  const send = method(EventTarget, 'dispatchEvent');
  const formElements = getter(HTMLFormElement, 'elements');
  const formMethod = getter(HTMLFormElement, 'method');
  const byId = method(Document, 'getElementById');
  const createRange = method(Document, 'createRange');
  const command = method(Document, 'execCommand');
  const create = method(Document, 'createElementNS');
  const root = getter(Document, 'documentElement');
  const title = getter(Document, 'title');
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

  const plain = (s) => String(s).replace(/\r\n?/g, '\n').replace(UNSAFE, '')
    // The page's own text must not pass for one of the marks below.
    .replace(MARK, '[ ');
  const tidy = (s) => plain(s).replace(/\s+/g, ' ').trim();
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
  };
  const roleKind = (el) => {
    const role = roleOf(el);
    return Object.hasOwn(ROLES, role) ? ROLES[role] : null;
  };

  // What an element is to someone using the page; null when it is only content.
  const kindOf = (el) => {
    switch (tag(el)) {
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
    return roleKind(el);
  };

  const disabled = (el) => matches(el, ':disabled') || attr(el, 'aria-disabled') === 'true';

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

  const absolute = (url) => {
    try {
      return new URL(url, baseUrl(document)).href;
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
    if (!el || !isConnected(el) || ownerDocument(el) !== document) {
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

  // The words an element shows, without the values of fields inside it.
  // `names`: it is there to name another, which it does hidden as well.
  const words = (el, names = false) => {
    let out = '';
    const all = names && styleOf(el).visibility !== 'visible';
    // `shows`: whether text right here is visible.
    const walk = (node, shows) => {
      if (out.length > 4 * MOST_NAME) return;
      if (nodeType(node) === 3) {
        if (shows) out += node.data;
        return;
      }
      if (!isElement(node)) return;
      const name = tag(node);
      if (SILENT.has(name) || CONTROLS.has(name)) return;
      if (node !== el && (isEditor(node) || attr(node, 'aria-hidden') === 'true')) return;
      const style = styleOf(node);
      if (style.display === 'none' && !(names && node === el)) return;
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
      for (const child of childrenOf(node)) walk(child, shows);
      if (apart) out += ' ';
    };
    walk(el, true);
    return tidy(out);
  };

  const nameOf = (el) => {
    const name = tag(el);
    const kind = kindOf(el);
    const tries = [
      () => attr(el, 'aria-label'),
      () => (attr(el, 'aria-labelledby') ?? '').split(/\s+/).filter(Boolean).slice(0, 8)
        .map((id) => byId(document, id)).filter(Boolean).map((by) => words(by, true)).join(' '),
      () => (CONTROLS.has(name) ? [...(el.labels ?? [])].map((by) => words(by, true)).join(' ') : ''),
      () => {
        if (name === 'input' && kind === 'button') {
          const type = typeOf(el);
          if (type === 'image') return attr(el, 'alt');
          return el.value || { submit: 'Submit', reset: 'Reset' }[type];
        }
        return CONTROLS.has(name) || isEditor(el) || roleOf(el) === 'textbox' ? '' : words(el);
      },
      () => attr(el, 'placeholder') ?? attr(el, 'aria-placeholder'),
      () => attr(el, 'title'),
      () => (CONTROLS.has(name) ? attr(el, 'name') : ''),
      () => (kind === 'link' ? attr(el, 'href') : ''),
    ];
    for (const attempt of tries) {
      const found = tidy(attempt() ?? '');
      if (found) return cut(found, MOST_NAME);
    }
    return '';
  };

  const checked = (el) =>
    tag(el) === 'input' ? el.checked : attr(el, 'aria-checked') === 'true';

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
        return plain(innerText(el)).trim();
      default: return null;
    }
  };
  const holdsSecret = (el) => secret(el) && el.value !== '';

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
      const body = plain(s).replace(/\s+/g, ' ');
      if (body.startsWith(' ')) this.space = true;
      let inner = body.trim();
      if (!inner) return;
      // Nor may a mark come together from pieces of text.
      const flat = this.gap === 0 && !this.space && !this.lead;
      if (flat && this.open && OPENED.test(this.open + inner)) inner = ` ${inner}`;
      this.put(inner);
      this.space = body.endsWith(' ');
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

  const FAR = new Set(['p', 'ul', 'ol', 'dl', 'table', 'blockquote', 'figure', 'form', 'hr']);
  const CANDIDATES = 'a[href],button,input,textarea,select,summary,[contenteditable],[role]';

  // Walks what a person can see below `start`. `numbering`: elements
  // without a number get one.
  const render = (start, numbering) => {
    const seen = {
      elements: [], fresh: [], headings: 0, tables: 0, code_blocks: 0, forms: 0, over: false,
    };

    const note = (el, kind) => {
      if (seen.elements.length >= MOST_ELEMENTS) {
        seen.over = true;
        return null;
      }
      let id = numbers.get(el);
      if (id === undefined && numbering) {
        id = number(el);
        seen.fresh.push(id);
      }
      const name = nameOf(el);
      const value = valueOf(el);
      seen.elements.push({
        id: id ?? 0,
        kind,
        name,
        value: value === null ? null : cut(value, MOST_VALUE),
        href: kind === 'link' && hasAttr(el, 'href') ? absolute(attr(el, 'href')) : null,
        password: secret(el),
      });
      const word = { field: 'field', area: 'field', select: 'select', check: 'check', radio: 'radio' }[kind];
      const held = value === null ? (holdsSecret(el) ? '(not shown)' : '') : cut(tidy(value), MOST_VALUE);
      const label = [id === undefined ? '' : `e${id}`, word ?? '', name].filter(Boolean).join(' ');
      return `[${label}${held ? `: ${held}` : ''}]`;
    };

    const code = (el, out) => {
      seen.code_blocks++;
      const body = plain(isHtml(el) ? innerText(el) : el.textContent).replace(/^\n+|\s+$/g, '');
      // Marks would break the code, so what can be pressed in it comes after it.
      const from = seen.elements.length;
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
      if (seen.elements.length > from) {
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
          const cell = new Writer(MOST_TEXT);
          walk(c, cell, true, depth, marks);
          return cell.done().replace(/\s+/g, ' ');
        });
      if (cells.some(Boolean)) {
        out.lines(1);
        out.put(cells.join(' | '));
        out.lines(1);
      }
    };

    // `shows`: whether text right here is visible. `depth`: lists around
    // this. `marks`: also collects the marks of elements.
    const walk = (node, out, shows, depth, marks) => {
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

      const kind = kindOf(node);
      const count = () => {
        if (/^h[1-6]$/.test(name) || roleOf(node) === 'heading') seen.headings++;
        else if (name === 'table') seen.tables++;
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
          const made = note(node, kind);
          if (made !== null) {
            apart();
            out.put(made);
            marks?.push(made);
            const content = !CONTROLS.has(name) && !isEditor(node);
            const nested = content
              && ([...findAll(node, CANDIDATES)].some((n) => kindOf(n)) || shadowRoot(node) !== null);
            if (nested || (content && words(node).length > MOST_NAME)) {
              out.space = true;
              for (const child of childrenOf(node)) walk(child, out, shows, depth, marks);
            } else if (content) {
              seen.headings += findAll(node, 'h1,h2,h3,h4,h5,h6').length;
            }
            apart();
            return;
          }
        }
        if (CONTROLS.has(name)) {
          // Not one the agent can use, but a person reads it too.
          const value = valueOf(node);
          apart();
          out.text([nameOf(node), value ?? ''].filter(Boolean).join(': '));
          apart();
          return;
        }
      }
      if (CONTROLS.has(name)) return;

      count();
      if (style.contentVisibility === 'hidden') return;
      const inside = (deeper = depth) => {
        for (const child of childrenOf(node)) walk(child, out, shows, deeper, marks);
      };

      if (localName(node) === 'svg') {
        if (shows) out.text(attr(node, 'aria-label') ?? '');
        return;
      }
      switch (name) {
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
            out.put(`(a page inside this one, not read: ${cut(plain(absolute(attr(node, 'src') ?? '')), 200)})`);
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
        const line = new Writer(MOST_TEXT);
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

    const out = new Writer(MOST_TEXT);
    if (start) walk(start, out, true, 0, null);
    const notes = [];
    if (out.full) notes.push(`(cut here: the page has more than ${MOST_TEXT} characters)`);
    if (seen.over) notes.push(`(only the first ${MOST_ELEMENTS} elements are numbered)`);
    seen.text = [out.done(), ...notes].filter(Boolean).join('\n\n');
    return seen;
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
    return width > 2 && height > 2 && right + scrollX > 0 && bottom + scrollY > 0
      && opacityOf(el) > 0.05;
  };

  // What pressing `button` sends, or null when it submits nothing.
  const submission = (button) => {
    const name = tag(button);
    if (name !== 'button' && name !== 'input') return null;
    if (!['submit', 'image'].includes(typeOf(button)) || !button.form) return null;
    const form = button.form;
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
    if (!all.includes(button)) all.push(button);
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
    // An empty one of the button counts too: the form goes to the page itself.
    const action = (attr(button, 'formaction') ?? attr(form, 'action') ?? '').trim();
    return {
      action: action ? absolute(action) : location.href,
      method: hasAttr(button, 'formmethod') ? button.formMethod : formMethod(form),
      fields,
    };
  };

  const targetOf = (el) => {
    const actor = acting(el);
    const isLink = ['a', 'area'].includes(tag(actor)) && hasAttr(actor, 'href');
    return {
      kind: kindOf(el) ?? 'other',
      name: nameOf(el),
      href: isLink ? absolute(attr(actor, 'href')) : null,
      password: secret(el),
      submit: submission(actor),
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

  // --- Acting -----------------------------------------------------------

  const reveal = (el) => {
    const { top, bottom, left, right } = box(el);
    if (top < 0 || left < 0 || bottom > innerHeight || right > innerWidth) {
      scrollTo(el, { block: 'center', inline: 'nearest', behavior: 'instant' });
    }
  };

  const usable = (id) => {
    const el = element(id);
    if (disabled(el)) throw new Error(`e${id} is disabled`);
    if (!visible(el)) throw new Error(`e${id} is hidden now`);
    return el;
  };

  // Presses `el`. Listeners of the page run before the form is sent, and may
  // change it: it is compared once more when the submit begins. What a
  // listener changes after that, or sends by itself with fetch, is not seen.
  // `at`: the click for what is no HTML element, such as an icon in a button.
  const pressAsTold = (el, told, at) => {
    const button = acting(el);
    let changed = false;
    const check = (event) => {
      if (told === undefined || event.target !== button.form) return;
      const submit = submission(button);
      if (submit && told === digest(submit)) return;
      changed = true;
      event.preventDefault();
      event.stopImmediatePropagation();
    };
    addEventListener('submit', check, true);
    try {
      if (el instanceof HTMLElement) press(el);
      else send(el, new MouseEvent('click', at));
    } finally {
      removeEventListener('submit', check, true);
    }
    if (changed) throw new Error('what the form sends has changed, so it was not sent');
  };

  const click = (id) => {
    const el = usable(id);
    const told = described.get(el);
    described.delete(el); // One answer from the person is for one press.
    unchanged(el, told);
    reveal(el);
    if (el instanceof HTMLElement) focus(el, { preventScroll: true });
    const { left, top, width, height } = box(el);
    const at = {
      bubbles: true, cancelable: true, composed: true, view: window, detail: 1, button: 0,
      clientX: left + width / 2, clientY: top + height / 2,
    };
    const pointer = { ...at, pointerId: 1, pointerType: 'mouse', isPrimary: true };
    send(el, new PointerEvent('pointerdown', { ...pointer, buttons: 1 }));
    send(el, new MouseEvent('mousedown', { ...at, buttons: 1 }));
    send(el, new PointerEvent('pointerup', pointer));
    send(el, new MouseEvent('mouseup', at));
    unchanged(el, told); // The page has just had a chance to change it.
    pressAsTold(el, told, at);
    return { done: true };
  };

  const announce = (el) => {
    send(el, new InputEvent('input', { bubbles: true, composed: true, inputType: 'insertReplacementText' }));
    send(el, new Event('change', { bubbles: true }));
  };

  const choose = (el, text) => {
    const options = [...el.options].filter((o) => !matches(o, ':disabled'));
    const want = tidy(text);
    const option = options.find((o) => tidy(o.text) === want)
      ?? options.find((o) => o.value === text)
      ?? options.find((o) => tidy(o.text).toLowerCase() === want.toLowerCase());
    if (!option) {
      const some = options.slice(0, 20).map((o) => tidy(o.text)).join(', ');
      throw new Error(`no option “${cut(want, MOST_NAME)}”; it has: ${some}${options.length > 20 ? ', …' : ''}`);
    }
    el.selectedIndex = option.index;
    announce(el);
  };

  const toggle = (el, text) => {
    const want = text.trim().toLowerCase();
    if (want !== 'true' && want !== 'false') throw new Error('it takes true or false');
    if (checked(el) === (want === 'true')) return;
    if (want === 'false' && kindOf(el) === 'radio') {
      throw new Error('a radio button is turned off by choosing another');
    }
    // Only a click asks the person first.
    if (submission(acting(el))) throw new Error('it submits a form; click it instead');
    press(el);
  };

  const edit = (el, text) => {
    const range = createRange(document);
    range.selectNodeContents(el);
    const selection = getSelection();
    selection.removeAllRanges();
    selection.addRange(range);
    // Editors that keep their own copy of the text follow this one, as they
    // follow the keyboard; the plain way is for when it is refused.
    if (text === '' ? command(document, 'delete') : command(document, 'insertText', false, text)) return;
    el.textContent = text;
    send(el, new InputEvent('input', { bubbles: true, composed: true, inputType: 'insertText', data: text }));
  };

  // `password`: the person allowed typing into a password field.
  const fill = (id, text, password) => {
    const el = usable(id);
    const guarded = () => {
      if (secret(el) && password !== true) {
        throw new Error(`e${id} is a password field now, so nothing was typed; type again to ask the person`);
      }
    };
    const kind = kindOf(el);
    const name = tag(el);
    if (kind === 'check' || kind === 'radio') {
      reveal(el);
      toggle(el, text);
      return { done: true };
    }
    const typed = CONTROLS.has(name) && (kind === 'field' || kind === 'area');
    if (!typed && kind !== 'select' && !isEditor(el)) throw new Error(`e${id} takes no text`);
    if (typed && typeOf(el) === 'file') throw new Error('only the person can choose a file');
    if (typed && el.readOnly) throw new Error(`e${id} is read-only`);
    guarded();
    reveal(el);
    focus(el, { preventScroll: true });
    guarded(); // Some pages make it one when it gets the focus.
    if (kind === 'select') {
      choose(el, text);
    } else if (typed) {
      const before = el.value;
      const set = name === 'input' ? setInputValue : setAreaValue;
      set(el, text);
      if (text !== '' && el.value === '') {
        set(el, before);
        throw new Error(`a ${typeOf(el)} field does not take that text`);
      }
      announce(el);
    } else {
      edit(el, text);
    }
    return { done: true };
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
      .map((n) => (isElement(n) ? render(n, false).text : nodeType(n) === 3 ? tidy(n.data) : ''));
    return cut(texts.filter(Boolean).join('\n'), MOST_TEXT);
  };

  const read = (ids) => {
    if (ids.length === 0) return { text: render(root(document), false).text };
    const els = ids.map(element);
    if (els.length === 1) return { text: textOf(els[0]) };
    return { text: els.map((el, i) => `e${ids[i]}  ${textOf(el)}`).join('\n') };
  };

  // --- The mark on the page ---------------------------------------------

  let mark = null;

  // Set one by one: the page's rules may forbid style sheets, not this.
  const styled = (parent, styles) => {
    const el = create(document, XHTML, 'div');
    for (const [name, value] of Object.entries(styles)) el.style.setProperty(name, value, 'important');
    if (parent) appendChild(parent, el);
    return el;
  };

  const place = () => {
    if (!mark) return;
    const boxes = mark.els.filter((el) => isConnected(el)).map((el) => box(el))
      .filter((b) => b.width > 0 || b.height > 0);
    let edge;
    if (mark.els.length === 0) {
      edge = { left: 3, top: 3, right: innerWidth - 3, bottom: innerHeight - 3 };
    } else if (boxes.length === 0) {
      mark.host.style.setProperty('display', 'none', 'important');
      return;
    } else {
      edge = {
        left: Math.min(...boxes.map((b) => b.left)) - 5,
        top: Math.min(...boxes.map((b) => b.top)) - 5,
        right: Math.max(...boxes.map((b) => b.right)) + 5,
        bottom: Math.max(...boxes.map((b) => b.bottom)) + 5,
      };
    }
    const put = (el, name, px) => el.style.setProperty(name, `${px}px`, 'important');
    mark.host.style.setProperty('display', 'block', 'important');
    put(mark.outline, 'left', edge.left);
    put(mark.outline, 'top', edge.top);
    put(mark.outline, 'width', edge.right - edge.left);
    put(mark.outline, 'height', edge.bottom - edge.top);
    // Above the outline, else below it, else inside its top.
    const { width, height } = box(mark.label);
    const above = edge.top - height - 3;
    const below = edge.bottom + 3;
    const top = above >= 0 ? above : below + height <= innerHeight ? below : Math.max(edge.top, 0) + 3;
    put(mark.label, 'left', Math.max(2, Math.min(edge.left, innerWidth - width - 2)));
    put(mark.label, 'top', top);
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

  const setMark = (ids, label, ms) => {
    const els = ids.map(element);
    unmark();
    if (!root(document)) return { done: true };
    // A mark nobody can see tells nobody anything.
    const inView = els.some((el) => {
      const b = box(el);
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
    const outline = styled(shadow, {
      position: 'fixed', 'box-sizing': 'border-box', border: `2px solid ${colour}`,
      'border-radius': '8px', 'pointer-events': 'none',
    });
    const tab = styled(shadow, {
      position: 'fixed', display: 'flex', 'align-items': 'center', gap: '8px', padding: '3px 8px',
      background: colour, color: '#fff', 'border-radius': '4px', 'white-space': 'nowrap',
      font: '600 12px/14px -apple-system, system-ui, sans-serif', 'pointer-events': 'none',
    });
    styled(tab, {}).textContent = label;
    if (ms > 0) {
      const track = styled(tab, {
        width: '34px', height: '3px', 'border-radius': '2px', overflow: 'hidden',
        background: 'rgba(255, 255, 255, 0.4)',
      });
      // Its transform is left to the animation, so it is not one of the fixed styles.
      const bar = styled(track, { width: '100%', height: '100%', background: '#fff', 'transform-origin': 'left' });
      bar.animate([{ transform: 'scaleX(0)' }, { transform: 'scaleX(1)' }], { duration: ms, fill: 'forwards' });
    }
    appendChild(root(document), host);
    mark = { els, host, outline, label: tab, timer: ms > 0 ? setTimeout(unmark, ms) : 0 };
    addEventListener('scroll', place, { capture: true, passive: true });
    addEventListener('resize', place, true);
    place();
    return { done: true };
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

  const snapshot = (next) => {
    unused = Math.max(unused, next, 1);
    const seen = render(root(document), true);
    return {
      title: cut(tidy(title(document)), 300),
      url: location.href,
      next: unused,
      elements: seen.elements,
      new: seen.fresh,
      headings: seen.headings,
      tables: seen.tables,
      code_blocks: seen.code_blocks,
      forms: seen.forms,
      text: seen.text,
    };
  };

  const describe = (id) => {
    const el = element(id);
    const target = targetOf(el);
    if (target.submit) described.set(el, digest(target.submit));
    else described.delete(el);
    return target;
  };

  // --- Answers ----------------------------------------------------------

  // Half of a character pair is not valid text and would spoil the JSON.
  const json = (value) =>
    JSON.stringify(value, (_, v) => (typeof v === 'string' ? v.replace(/[\ud800-\udfff]/gu, '\ufffd') : v));
  const answer = (f) => (...args) => {
    try {
      return json(f(...args));
    } catch (e) {
      return json(e === STALE ? { stale: true } : { error: String(e?.message || e) });
    }
  };

  Object.defineProperty(globalThis, '__nyx', {
    value: Object.freeze({
      snapshot: answer(snapshot),
      describe: answer(describe),
      click: answer(click),
      fill: answer(fill),
      read: answer(read),
      mark: answer(setMark),
      unmark: answer(unmark),
      watch: answer(watch),
      changes: answer(changes),
    }),
  });
})();
