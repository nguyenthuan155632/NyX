// When to look again where an element of the page is, for what NyX draws over
// it outside of the page (see `pilot.js`). While the page stays as it is nothing
// is looked at and nothing is due: whatever moves an element, hides it or has
// it say something else is told of here, and then it is looked once a frame
// until that rests.
//
// - What scripts write in the page: an observer of each root the element is in.
// - That its box is elsewhere, cut off elsewhere or of another size, whatever
//   did that, such as a picture that came above it or another rule in a style
//   sheet: observers of the box itself (`guard`).
// - What is scrolled or magnified, and what a style does for the pointer, the
//   keys or a field: events.
// - What an animation does on its way, which the browser may draw without a
//   word: those of the element and of all it is in are looked for each time.
//
// Nothing tells of two things. A script can give a style sheet a rule that
// hides or covers an element and leaves its box where it was; and an animation
// that a script begins where nothing else happens may not be known before its
// first steps are drawn. Both are seen with the next thing that is told of, and
// NyX asks by itself when the pointer moves, a click picks or the page shows.
globalThis.__nyxFollow = (page) => {
  'use strict';
  const { boxHere, roomOf, cross, parentOf, frameAround, rootOf, nodeType, ownerDocument, windowOf } = page;

  const SLOW = 120; // ms from one look to the next while something is written that moves nothing.
  const STILL = 3; // So many frames that are like the one before are a rest.

  // These may move an element, and are looked at with the next frame.
  const MOVES = ['scroll', 'transitionrun', 'transitionend', 'transitioncancel', 'animationstart', 'animationend', 'animationcancel', 'toggle', 'fullscreenchange', 'load'];
  // With these a style may be another one. There can be many.
  const TOUCHES = ['pointerover', 'pointerdown', 'pointerup', 'focusin', 'focusout', 'input', 'change'];
  const HOW = { capture: true, passive: true };
  // Past what a page gives such a name: a document has its forms and pictures by
  // theirs.
  const { addEventListener: listen, removeEventListener: unlisten } = EventTarget.prototype;
  const isDocument = (root) => nodeType(root) === 9;
  const fontsOf = (page) => Object.getOwnPropertyDescriptor(Document.prototype, 'fonts')?.get.call(page);
  const animationsIn = (root) => (isDocument(root) ? Document : ShadowRoot).prototype.getAnimations.call(root);

  // What an animation changes that puts nothing elsewhere.
  const PAINT = /^(?:offset|computedOffset|easing|composite|.*[cC]olor|background.*|boxShadow|textShadow|filter|backdropFilter|fill|stroke.*|outline.*)$/;
  const goes = (frame) => Object.entries(frame).some(([name, value]) => (name === 'opacity' ? Number(value) < 0.1 : !PAINT.test(name)));

  // `els`: those that are followed now. `roots`: other parts of the page that
  // they show, closed off from it as shadow roots are. `look`: looks where they
  // are, and answers whether that is another place.
  return ({ els, roots, look }) => {
    let on = false;
    let [frame, timer, still, last] = [0, 0, 0, 0];

    const soon = () => {
      if (!on || frame) return;
      clearTimeout(timer);
      timer = 0;
      frame = requestAnimationFrame(step);
    };
    // For what is likely nothing to them: a page can write without an end.
    const later = () => {
      if (!on || frame || timer) return;
      const wait = still < STILL ? 0 : last + SLOW - performance.now();
      if (wait <= 0) return soon();
      timer = setTimeout(() => {
        timer = 0;
        soon();
      }, wait);
    };
    // A page can make events of its own: only the browser's count.
    const real = (act) => (event) => {
      if (event.isTrusted) act();
    };
    const [moves, touches] = [real(soon), real(later)];

    // --- Who tells --------------------------------------------------------

    const writes = new MutationObserver(later);
    let heard = new Set(); // The roots that are listened to.
    const each = (root, act) => {
      for (const type of MOVES) act(root, type, moves);
      for (const type of TOUCHES) act(root, type, touches);
      const view = windowOf(isDocument(root) ? root : ownerDocument(root));
      if (view) for (const on of [view, view.visualViewport]) act(on, 'resize', moves);
      if (view) act(view.visualViewport, 'scroll', moves);
      if (isDocument(root) && fontsOf(root)) act(fontsOf(root), 'loadingdone', moves);
    };
    const hush = () => {
      writes.disconnect();
      for (const root of heard) each(root, (on, type, act) => unlisten.call(on, type, act, HOW));
      heard = new Set();
    };
    const hear = (all) => {
      if ([...heard].some((root) => !all.has(root))) hush();
      heard = all;
      // Once more does no harm, and `document.open()` drops them.
      for (const root of all) {
        writes.observe(root, { subtree: true, childList: true, characterData: true, attributes: true });
        each(root, (on, type, act) => listen.call(on, type, act, HOW));
      }
    };

    // Tells once more or less of `el` is in a part of the view than at first.
    const lookout = (el, rootMargin) => {
      let [eye, was, least] = [null, null, 0];
      const saw = (entries) => {
        const { intersectionRatio: now, boundingClientRect: { width, height } } = entries.at(-1);
        if (was !== null) {
          if (Math.abs(now - was) > least) soon();
          return;
        }
        // Less than what a tenth of a pixel makes of it.
        [was, least] = [now, 0.1 / Math.max(width, height, 1)];
        eye.disconnect();
        open([Math.max(now - least, 0), Math.min(now + least, 1)]);
        // It may have gone on since it was looked at.
        soon();
      };
      const open = (threshold) => {
        eye = new IntersectionObserver(saw, { rootMargin, threshold });
        eye.observe(el);
      };
      open(0);
      return () => eye.disconnect();
    };
    const guards = new Map(); // By the element: where it was, and how to end them.
    const guard = (el) => {
      const [b, near] = [boxHere(el), visualViewport];
      const seen = cross(b, roomOf(el));
      const all = { width: near.width * near.scale, height: near.height * near.scale };
      const at = [b.left, b.top, b.width, b.height, seen.left, seen.top, seen.width, seen.height, all.width, all.height].join();
      if (guards.get(el)?.at === at) return;
      unguard(el);
      // How much of it is in view: it comes, goes and is cut off.
      const eyes = [lookout(el, '0px')];
      if (seen.width > 0 && seen.height > 0) {
        // How much of it is where it is seen now: it moves. And how much of it
        // the middle of that is: it grows and shrinks.
        for (const part of [0, 0.25]) {
          const [x, y] = [seen.width * part, seen.height * part];
          const off = [seen.top + y, all.width - seen.left - seen.width + x, all.height - seen.top - seen.height + y, seen.left + x];
          eyes.push(lookout(el, off.map((n) => `${-Math.floor(n)}px`).join(' ')));
        }
      }
      guards.set(el, { at, end: () => eyes.forEach((end) => end()) });
    };
    const unguard = (el) => {
      guards.get(el)?.end();
      guards.delete(el);
    };

    // Whether an animation runs on one of `line` that may move or hide it. What
    // goes with the scrolling tells of that.
    const drifts = (line) => [...heard].some((root) => animationsIn(root).some(({ playState, effect, timeline }) =>
      playState === 'running' && effect && !effect.pseudoElement && line.has(effect.target) && !(timeline && 'source' in timeline) && effect.getKeyframes().some(goes)));

    // ----------------------------------------------------------------------

    const step = () => {
      frame = 0;
      last = performance.now();
      let went = false;
      try {
        went = look();
      } catch {
        // A page can be in a state that cannot be read; it is looked at again.
      }
      still = went ? 0 : still + 1;
      if (!on) return;
      if (still < STILL) return soon();
      try {
        if (settle()) later();
      } catch {
        later(); // What cannot be watched is looked at now and then.
      }
    };
    // It rests: whoever tells is where the elements are now. Whether one of them
    // may still move by itself.
    const settle = () => {
      const all = new Set(els());
      const line = new Set(); // With all that they are in.
      for (const el of all) for (let up = el; up && !line.has(up); up = parentOf(up) ?? frameAround(up)) line.add(up);
      hear(new Set([document, ...roots(), ...[...line].map((el) => rootOf(el))]));
      for (const el of [...guards.keys()]) if (!all.has(el)) unguard(el);
      for (const el of all) guard(el);
      return drifts(line);
    };

    return {
      // Others may be followed now, or from now on.
      go: () => {
        [on, still] = [true, 0];
        soon();
      },
      rest: () => {
        on = false;
        cancelAnimationFrame(frame);
        clearTimeout(timer);
        [frame, timer] = [0, 0];
        hush();
        for (const el of [...guards.keys()]) unguard(el);
      },
    };
  };
};
