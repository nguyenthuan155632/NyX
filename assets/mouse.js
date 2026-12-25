// What the mouse does in a page beside a plain click: it rests on something,
// presses with the other button or with keys held, and drags. `page.js`, which
// comes right after this, takes it with what it needs of it. As there, Chrome
// is told what a real mouse is to do, and WebKit gets made events.
globalThis.__nyxMouse = (page) => {
  'use strict';
  const {
    real, handed, hearing, under, swallow, send, matches, scrollTo, setRange, isConnected, isHtml, tag, typeIn, styleOf, parentOf,
    element, kindOf, frameAround, visible, disabled, toldOf, tellOne, isStill, Other, landing, forget,
    isEditor, takesText, hasPanel, NATIVE, within, lands, hit, shownPart, boxHere, pointOf, pointIn, reveal, coverOf, coverName,
    mouseAt, point, focusAt, viewOf, watchStir, watchNet, textNow, clear, endWait, drawMark, numbersFrom,
  } = page;

  // --- Keys and the other button ----------------------------------------

  // The name an event has for a key that is held, and the bit Chrome has.
  const HELD = { option: ['altKey', 1], control: ['ctrlKey', 2], command: ['metaKey', 4], shift: ['shiftKey', 8] };
  const heldIn = (keys) => Object.fromEntries(keys.map((key) => [HELD[key][0], true]));
  const bitsOf = (keys) => keys.reduce((all, key) => all | HELD[key][1], 0);

  // The right button, with made events in either engine: they tell the page,
  // and open no menu of the browser or the system whatever the page does.
  const pressRight = (el, placed, keys) => {
    const at = { ...mouseAt(el, placed), ...heldIn(keys), button: 2 };
    const pointer = { ...at, pointerId: 1, pointerType: 'mouse', isPrimary: true };
    watchStir(el).begin();
    send(el, new PointerEvent('pointerdown', { ...pointer, buttons: 2 }));
    if (send(el, new MouseEvent('mousedown', { ...at, buttons: 2 })) && isConnected(el)) focusAt(el);
    // A page that shows a menu of its own keeps the browser from its one.
    const own = !send(el, new MouseEvent('contextmenu', { ...at, detail: 0 }));
    send(el, new PointerEvent('pointerup', pointer));
    send(el, new MouseEvent('mouseup', at));
    return { done: true, note: own ? null : 'the page shows no menu of its own there, and the one of the browser is not opened' };
  };

  // --- Resting on something ---------------------------------------------

  const FOLLOWS = 5; // How often the mouse follows what moves when it comes near.
  const apart = (a, b) => Math.hypot(a.x - b.x, a.y - b.y);

  // `x`, `y`: where on the page as it shows; without them the middle. The
  // mouse stays there. What is disabled may say why, so that is no matter.
  const hover = (id, x = null, y = null) => {
    const owner = element(id);
    const known = toldOf(owner);
    isStill(id, owner, known);
    if (!visible(owner)) throw new Error(`e${id} is hidden now`);
    const placed = x === null ? null : pointIn(owner, x, y, `the mouse was not moved to ${x},${y}`);
    const el = placed ? placed.el : owner;
    if (!placed) reveal(el);
    // A menu can open by a style alone, which changes no element.
    watchStir(el, false, textNow()).begin();
    if (!real) {
      point(el, mouseAt(el, placed));
      // Some menus wait for a mouse that has come to rest.
      return handed([['frame']], () => {
        if (isConnected(el)) point(el, mouseAt(el, placed));
        return { done: true };
      });
    }
    const part = shownPart();
    const spot = () => (placed ? { x: part.left + x, y: part.top + y } : pointOf(el));
    let came = false;
    const heard = hearing([viewOf(el)], ['mouseover', 'mousemove'], (event) => {
      if (event.isTrusted && lands(under(event), el)) came = true;
    });
    const go = (times) => {
      const at = spot();
      return handed([['move', at.x, at.y], ['frame']], () => {
        came ||= isConnected(owner) && matches(owner, ':hover');
        const moved = isConnected(el) && apart(spot(), at) > 1;
        if (times < FOLLOWS && moved) return go(times + 1);
        heard();
        if (!came) throw new Error(`something came over e${id} when the mouse did, so the mouse is not on it; read the page again`);
        return { done: true };
      }, heard);
    };
    return go(0);
  };

  // --- The ends of a drag -----------------------------------------------

  // Each is `{ id }`, or `{ x, y }` of the page as it shows, with the `id` that
  // was told of it. The other end can be `{ by: [dx, dy] }` as well.

  // How wide the knob of a slider of the browser's own is.
  const KNOB = 16;
  // Which way a slider goes: its value grows from `from` by `long` along `axis`.
  const trackOf = (el) => {
    const b = boxHere(el);
    const flat = b.width >= b.height;
    const long = Math.max((flat ? b.width : b.height) - KNOB, 1);
    const back = flat ? styleOf(el).direction === 'rtl' : true;
    return { flat, long, back, from: (flat ? b.left : b.top) + KNOB / 2, across: flat ? b.top + b.height / 2 : b.left + b.width / 2 };
  };
  const boundsOf = (el) => {
    const least = Number(el.min || 0);
    return [least, Math.max(Number(el.max || 100), least)];
  };
  const knobOf = (el) => {
    const { flat, long, back, from, across } = trackOf(el);
    const [least, most] = boundsOf(el);
    const share = most > least ? (Number(el.value) - least) / (most - least) : 0;
    const along = from + long * (back ? 1 - share : share);
    return flat ? { x: along, y: across } : { x: across, y: along };
  };

  // Where `el` is taken: a slider at its knob, anything else in its middle, or
  // beside what can be pressed in it, by which many pages drag nothing.
  const TRIES = [[0.5, 0.5], [0.5, 0.2], [0.5, 0.8], [0.15, 0.5], [0.85, 0.5], [0.1, 0.15], [0.9, 0.85]];
  const gripOf = (el) => {
    if (typeIn(el) === 'range') return knobOf(el);
    const middle = pointOf(el);
    const b = boxHere(el);
    const free = ({ x, y }) => {
      const on = hit(x, y);
      if (!on || on.far || !within(on.el, el)) return false;
      for (let node = on.el; node !== el; node = parentOf(node)) if (NATIVE.has(tag(node)) || isEditor(node)) return false;
      return true;
    };
    return [middle, ...TRIES.map(([w, h]) => ({ x: b.left + b.width * w, y: b.top + b.height * h }))].find(free) ?? middle;
  };

  const inPart = ({ x, y }) => {
    const { left, top, width, height } = shownPart();
    return x >= left && y >= top && x < left + width && y < top + height;
  };
  const outside = (x, y) => {
    const { width, height } = shownPart();
    return new Error(`${Math.round(x)},${Math.round(y)} is outside the page as it shows, which is ${Math.round(width)}x${Math.round(height)} px; scroll first`);
  };

  // A point goes with what is there, when that is scrolled.
  const endOf = ({ id, x, y }, takes) => {
    if (x === undefined) {
      const el = element(id);
      return { id, el, owner: el, given: false, at: () => (takes ? gripOf(el) : pointOf(el)) };
    }
    const part = shownPart();
    let last = { x: part.left + x, y: part.top + y };
    if (!inPart(last)) throw outside(x, y);
    const on = hit(last.x, last.y);
    if (!on) throw new Error(`there is nothing at ${x},${y}`);
    if (on.far) throw new Error(`at ${x},${y} is a page of another site inside this one, which NyX cannot reach`);
    let owner = on.el;
    while (owner && !kindOf(owner)) owner = parentOf(owner);
    owner ??= on.el;
    const b = boxHere(owner);
    const [dx, dy] = [last.x - b.left, last.y - b.top];
    const at = () => {
      if (isConnected(owner)) {
        const now = boxHere(owner);
        last = { x: now.left + dx, y: now.top + dy };
      }
      return last;
    };
    return { id: null, el: on.el, owner, given: true, at };
  };

  // Found once for a drag: what is asked of it next is of the same two.
  let plan = null;
  const endsOf = (from, to) => {
    const plainly = ({ id, x, y, by }) => (x === undefined ? { id, by } : { x, y });
    const key = JSON.stringify([plainly(from), plainly(to)]);
    if (plan?.key !== key) plan = { key, a: endOf(from, true), b: to.by ? null : endOf(to, false), by: to.by ?? null };
    return plan;
  };
  const called = (end) => (end.id === null ? 'what is there' : `e${end.id}`);

  // Why an end cannot be used now, null when it can. Throws once it is not what
  // was told of it.
  const hindered = (end) => {
    if (end.given && (!isConnected(end.owner) || end.id === null)) return null;
    if (!isConnected(end.el)) throw new Other(`${called(end)} has left the page`);
    isStill(end.id, end.owner, toldOf(end.owner));
    if (disabled(end.owner)) return `${called(end)} is disabled`;
    return visible(end.owner) ? null : `${called(end)} is hidden now`;
  };
  const stays = (end) => {
    const why = hindered(end);
    if (why) throw new Error(why);
  };

  const MIDDLE = { block: 'center', inline: 'nearest', behavior: 'instant' };
  // Has both in view, or the first alone when they are too far apart.
  const together = (a, b) => {
    if (!a.given) reveal(a.owner);
    if (!b || inPart(b.at())) return;
    scrollTo(b.owner, { block: 'nearest', inline: 'nearest', behavior: 'instant' });
    if (!inPart(a.at())) scrollTo(a.owner, MIDDLE);
  };

  // As `aim`, for both ends: the second is looked at only when it is in view
  // together with the first.
  const aimDrag = (n, from, to) => {
    endWait();
    plan = null;
    let [last, shown, centred] = [null, false, false];
    return clear(n, () => {
      const { a, b } = endsOf(from, to);
      const ends = [a, b].filter(Boolean);
      const why = ends.map(hindered).find(Boolean);
      if (why) return why;
      if (!shown) together(a, b);
      shown = true;
      const before = last;
      last = ends.flatMap((end) => Object.values(end.at()));
      if (!document.hidden && !last.every((at, i) => at === before?.[i])) {
        const moves = ends.find((_, i) => last[2 * i] !== before?.[2 * i] || last[2 * i + 1] !== before?.[2 * i + 1]);
        return `${called(moves)} keeps moving`;
      }
      for (const end of ends) {
        const cover = end.given || !inPart(end.at()) ? null : coverOf(end.el, true);
        if (!cover) continue;
        if (!centred) scrollTo(end.owner, MIDDLE);
        centred = true;
        return `${called(end)} is covered by ${coverName(cover, end.el)}`;
      }
      return null;
    });
  };

  // What is at both ends. What a point is on gets a number from `next` on.
  const describeDrag = (from, to, next) => {
    numbersFrom(next);
    const { a, b } = endsOf(from, to);
    [a, b].filter(Boolean).forEach(stays);
    const said = (end) => {
      const target = landing(end.owner, end.el);
      forget(end.owner); // Nothing is pressed.
      if (end.given) tellOne(end.owner);
      end.id = target.id;
      return target;
    };
    const first = said(a);
    const { width, height } = shownPart();
    return { ...first, to: b && said(b), next: numbersFrom(0), size: [width, height] };
  };

  const markDrag = (from, to, label, ms) => {
    const { a, b, by } = endsOf(from, to);
    const start = a.at();
    const part = (end) => (end.given ? { at: end.at } : { els: [end.owner] });
    const second = b ? part(b) : { at: () => ({ x: start.x + by[0], y: start.y + by[1] }) };
    return drawMark([part(a), { ...second, label: 'to here' }], label, ms);
  };

  // --- The mouse that drags ---------------------------------------------

  // Whether a text can be let fall there, which the browser does by itself.
  const editable = (el) => {
    for (let node = el; node; node = parentOf(node)) if (takesText(node)) return true;
    return false;
  };
  const NOT_TAKEN = 'the page takes nothing there, so it was let go without a drop';

  // Chrome's. `Tab` in `src/webview/chrome` holds the button and lets it go,
  // whatever comes in between.
  const realMouse = (a, b) => {
    const hand = [];
    let [pressed, came, wrong, up, gone] = [false, false, null, false, false];
    // The last events of a drag of the browser's own, and where that was over.
    let [started, over, on, dropped] = [null, null, null, false];
    const lifted = () => started !== null && !started.defaultPrevented;
    const types = ['pointerdown', 'mousedown', 'pointerup', 'mouseup', 'click', 'dragstart', 'dragover', 'dragleave', 'drop', 'dragend'];
    let heard = () => {};
    const hear = (event) => {
      if (!event.isTrusted) return;
      switch (event.type) {
        case 'pointerdown':
        case 'mousedown':
          if (!came && !lands(under(event), a.el) && !within(under(event), a.owner)) wrong = `something else was at that place just then, so ${called(a)} was not dragged; read the page again`;
          came = true;
          if (wrong) swallow(event);
          break;
        case 'pointerup':
        case 'mouseup':
          up = true;
          // The browser tells of none after a drag of its own.
          if (lifted()) swallow(event);
          if (gone && event.type === 'mouseup') setTimeout(heard); // The click comes before that.
          break;
        // A drag is no click, wherever it ends: that would follow a link or
        // send a form nobody asked for.
        case 'click': swallow(event); break;
        case 'dragstart': started = event; break;
        case 'dragover': [over, on] = [event, under(event)]; break;
        case 'dragleave': if (under(event) === on) on = null; break;
        case 'drop': dropped = true; break;
        case 'dragend': up = true; break;
      }
    };
    // Called off, Chrome tells the element that was dragged, and not the one it
    // was over, which may show that it would take it.
    const leaves = () => {
      if (on && isConnected(on)) send(on, new DragEvent('dragleave', { bubbles: true, composed: true, dataTransfer: new DataTransfer() }));
      on = null;
    };
    return {
      hand: () => [...hand.splice(0), ['frame']],
      move: ({ x, y }) => hand.push(['move', x, y]),
      grab: ({ x, y }) => {
        pressed = true;
        heard = hearing([a, b].filter(Boolean).map((end) => viewOf(end.el)), types, hear);
        hand.push(['grab', x, y]);
      },
      drag: ({ x, y }) => hand.push(['drag', x, y]),
      came: () => {
        if (wrong) throw new Error(wrong);
        if (!came) throw new Error(`the mouse did not reach ${called(a)}, so it was not dragged; read the page again`);
      },
      // Whether Chrome has yet to say what it drags.
      lifts: () => {
        if (lifted()) hand.push(['lifted']);
        return lifted();
      },
      * drop({ x, y }) {
        // `Tab` lets go by itself when it lasts too long.
        if (up) throw new Error(`the page took too long over the drag of ${called(a)}, so it was called off`);
        const taken = !lifted() || over?.defaultPrevented || editable(hit(x, y)?.el);
        if (!taken) leaves();
        hand.push(taken ? ['drop', x, y] : ['off']);
        yield;
        if (lifted() && !dropped) return NOT_TAKEN;
        if (!lifted() && !up) throw new Error(`the drag of ${called(a)} did not end as it was to; read the page again`);
        return null;
      },
      end: () => heard(),
      off: () => {
        // The next click is the person's.
        if (!pressed || up) return heard();
        leaves();
        gone = true;
        setTimeout(heard, 1000); // Should nothing be heard of it any more.
      },
    };
  };

  // WebKit's: events in the order of a real one's.
  const madeMouse = () => {
    let [src, start, last, quiet, free, tried, native, range] = [null, null, null, false, false, false, null, null];
    const init = ({ x, y }, more = {}) => ({
      bubbles: true, cancelable: true, composed: true, view: window, detail: 0, button: 0, buttons: 1,
      clientX: x, clientY: y, screenX: x, screenY: y, movementX: last ? x - last.x : 0, movementY: last ? y - last.y : 0, ...more,
    });
    const pointer = (p, more = {}) => ({ ...init(p, more), pointerId: 1, pointerType: 'mouse', isPrimary: true, pressure: more.buttons === 0 ? 0 : 0.5 });
    // A page inside this one is not told: the points are of this one.
    const at = ({ x, y }) => {
      let el = hit(x, y)?.el;
      while (el && frameAround(el)) el = frameAround(el);
      return el ?? document.documentElement;
    };
    // What was pressed may have taken the pointer to itself, to be told of it
    // wherever it is. WebKit grants that to a real one only, without a word:
    // so it is told as well.
    const alsoTo = (on, type, p, more) => {
      if (isConnected(src) && !within(on, src)) send(src, new PointerEvent(type, pointer(p, more)));
    };

    const slide = ({ x, y }) => {
      const { flat, long, back, from } = trackOf(range.el);
      const [least, most] = boundsOf(range.el);
      const share = Math.min(Math.max(((flat ? x : y) - from) / long, 0), 1);
      put(String(least + (most - least) * (back ? 1 - share : share)));
    };
    const put = (value) => {
      const was = range.el.value;
      setRange(range.el, value);
      if (range.el.value !== was) send(range.el, new InputEvent('input', { bubbles: true, composed: true }));
    };

    const dragged = (type, p, more = {}) => new DragEvent(type, { ...init(p, more), dataTransfer: native.data });
    // The browser's own drag, of the nearest around it that can be dragged.
    const lifts = () => {
      let node = src;
      while (node && !(isHtml(node) && node.draggable === true)) node = parentOf(node);
      if (!node) return false;
      const data = new DataTransfer();
      const url = tag(node) === 'a' ? node.href : tag(node) === 'img' ? node.src : null;
      if (url) for (const type of ['text/uri-list', 'text/plain']) data.setData(type, url);
      native = { node, data, over: null, taken: false };
      if (!send(node, dragged('dragstart', start))) {
        native = null;
        return false;
      }
      send(src, new PointerEvent('pointercancel', pointer(last, { buttons: 0, cancelable: false })));
      return true;
    };
    const carry = (p) => {
      if (isConnected(native.node)) send(native.node, dragged('drag', p));
      const [on, was] = [at(p), native.over && isConnected(native.over) ? native.over : null];
      if (on !== native.over) {
        send(on, dragged('dragenter', p, { relatedTarget: was }));
        if (was) send(was, dragged('dragleave', p, { relatedTarget: on, cancelable: false }));
        native.over = on;
      }
      native.taken = !send(on, dragged('dragover', p));
    };
    const ends = (p) => {
      const node = isConnected(native.node) ? native.node : document;
      send(node, dragged('dragend', p, { buttons: 0, cancelable: false }));
    };
    const letGo = (p) => {
      const on = at(p);
      const free = { buttons: 0 };
      send(on, new PointerEvent('pointerup', pointer(p, free)));
      alsoTo(on, 'pointerup', p, free);
      if (!quiet) send(isConnected(on) ? on : at(p), new MouseEvent('mouseup', init(p, { ...free, detail: 1 })));
      if (range && range.el.value !== range.was) send(range.el, new Event('change', { bubbles: true }));
    };
    const drag = (p) => {
      if (!tried && free && !range && apart(p, start) >= 3) {
        tried = true;
        lifts();
      }
      if (native) {
        carry(p);
      } else {
        const on = at(p);
        point(on, init(p), quiet);
        alsoTo(on, 'pointermove', p, { button: -1 });
        if (range) slide(p);
      }
      last = p;
    };
    return {
      hand: () => [['frame']],
      move: (p) => point(at(p), init(p, { buttons: 0 })),
      grab: (p) => {
        [src, start, last] = [at(p), p, p];
        // A page that keeps the pointer to itself gets no events of a mouse.
        quiet = !send(src, new PointerEvent('pointerdown', pointer(p)));
        if (!quiet && isConnected(src)) free = send(src, new MouseEvent('mousedown', init(p, { detail: 1 })));
        if (free && isConnected(src)) focusAt(src);
        if (free && typeIn(src) === 'range') range = { el: src, was: src.value };
      },
      drag,
      came: () => {},
      lifts: () => false,
      * drop(p) {
        const taken = native?.taken;
        if (!native) letGo(p);
        else {
          if (taken) send(native.over, dragged('drop', p, { buttons: 0 }));
          ends(p);
        }
        src = null;
        yield;
        return native && !taken ? NOT_TAKEN : null;
      },
      end: () => {},
      // Back to where it began, or without a drop.
      off: () => {
        if (src === null) return;
        if (native) {
          if (native.over && isConnected(native.over)) send(native.over, dragged('dragleave', last, { cancelable: false }));
          ends(last);
        } else {
          tried = true;
          drag(start);
          if (range) put(range.was);
          letGo(start);
        }
        src = null;
      },
    };
  };

  // --- Dragging ---------------------------------------------------------

  const RESTS = 150; // Milliseconds over the target, for pages that wait for that.
  const FIRST = [4, 9]; // Pixels, for pages that take less for a click.
  const towards = (from, to, share) => ({ x: from.x + (to.x - from.x) * share, y: from.y + (to.y - from.y) * share });
  const isIn = ({ x, y }, b) => x >= b.left && x <= b.right && y >= b.top && y <= b.bottom;

  function* dragging({ a, b, by }, mouse) {
    let at = a.at();
    for (let times = 0; ; times++) {
      mouse.move(at);
      yield;
      [a, b].filter(Boolean).forEach(stays);
      const now = a.at();
      if (apart(now, at) <= 1) break;
      if (times >= FOLLOWS) throw new Error(`${called(a)} keeps moving`);
      at = now;
    }
    const on = hit(at.x, at.y);
    if (!on || on.far || !(lands(on.el, a.el) || within(on.el, a.owner))) {
      throw new Error(`something came over ${called(a)} when the mouse did, so it was not dragged; read the page again`);
    }
    const start = at;
    const goal = () => (b ? b.at() : { x: start.x + by[0], y: start.y + by[1] });
    if (!b && !inPart(goal())) {
      const part = shownPart();
      throw outside(goal().x - part.left, goal().y - part.top);
    }
    watchNet();
    mouse.grab(start);
    yield;
    mouse.came();
    for (const far of FIRST) {
      const all = apart(start, goal());
      if (all <= far) break;
      at = towards(start, goal(), far / all);
      mouse.drag(at);
      yield;
    }
    if (mouse.lifts()) yield;
    if (b && !inPart(b.at())) {
      // Too far from where it began to be seen with that.
      stays(b);
      scrollTo(b.owner, MIDDLE);
      mouse.drag(at);
      yield;
      const cover = coverOf(b.el, true);
      if (!inPart(b.at()) || (cover && !within(cover, a.owner))) {
        throw new Error(`${called(b)} ${cover ? `is covered by ${coverName(cover, b.el)}` : 'is not in view'}, so nothing was dropped`);
      }
    }
    // Until the mouse is there it goes to where the target is by then. After
    // that it stays: a list that makes room moves what is in it.
    let [end, there] = [goal(), false];
    const steps = Math.min(Math.max(Math.ceil(apart(at, end) / 50), 3), 12);
    for (let left = steps; left > 0; left--) {
      if (!there) {
        if (b) stays(b);
        end = goal();
      }
      at = towards(at, end, 1 / left);
      there ||= !b || !isConnected(b.owner) || isIn(at, boxHere(b.owner));
      mouse.drag(at);
      yield;
      if (mouse.lifts()) yield;
    }
    const [began, near] = [performance.now(), apart(start, end) > 1 ? towards(end, start, 1 / apart(start, end)) : end];
    do {
      for (const p of [near, end]) {
        mouse.drag(p);
        yield;
      }
    } while (performance.now() - began < RESTS);
    const note = yield* mouse.drop(end);
    return { done: true, note };
  }

  // `from`, `to`: as `describeDrag` was given them, with the numbers it told.
  const drag = (from, to) => {
    const ends = endsOf(from, to);
    for (const [end, told] of [[ends.a, from], [ends.b, to]]) {
      if (!end) continue;
      if (end.id === null || end.id !== told.id) throw new Error('the page moved, so nothing was dragged; look at it again');
      stays(end);
      if (!real && frameAround(end.el)) throw new Error(`${called(end)} is in a page inside this one, where NyX can only click`);
    }
    if (hasPanel(ends.a.el)) throw new Error(`${called(ends.a)} opens at a press, so it is not dragged; choose with nyx web type ${called(ends.a)}`);
    const mouse = real ? realMouse(ends.a, ends.b) : madeMouse();
    const run = dragging(ends, mouse);
    const next = () => {
      let said;
      try {
        said = run.next();
      } catch (e) {
        mouse.off();
        throw e;
      }
      if (!said.done) return handed(mouse.hand(), next, mouse.off);
      mouse.end();
      plan = null;
      return said.value;
    };
    return next();
  };

  return { heldIn, bitsOf, pressRight, hover, aimDrag, describeDrag, markDrag, drag };
};
