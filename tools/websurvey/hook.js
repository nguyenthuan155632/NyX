// In the page, before its scripts: notes what listens to the mouse, for judge.js.
(() => {
  const S = new WeakMap(), o = EventTarget.prototype.addEventListener;
  const T = new Set(['click', 'mousedown', 'mouseup', 'pointerdown', 'pointerup']);
  EventTarget.prototype.addEventListener = function (t, f, x) {
    if (f && T.has(t) && this instanceof Element) S.set(this, true);
    return o.call(this, t, f, x);
  };
  const each = (root, f) => { for (const el of root.querySelectorAll('*')) { f(el); if (el.shadowRoot) each(el.shadowRoot, f); } };
  globalThis.__tagAll = () => {
    let n = 0;
    each(document, (el) => {
      let why = S.has(el) || typeof el.onclick === 'function' ? 'listener' : '';
      if (!why) for (const k of Object.keys(el)) if (k.startsWith('__reactProps$') || k.startsWith('__reactEventHandlers$')) {
        const p = el[k]; if (p && (p.onClick || p.onMouseDown || p.onPointerDown)) why = 'react';
      }
      if (why) { el.setAttribute('data-probe', why); n++; }
    });
    return n;
  };
})();
