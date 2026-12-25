// What a person can press, by the page itself, and whether NyX has a number for it.
(() => {
  const P = globalThis.__probe, out = { classes: {}, misses: [] };
  const all = []; const each = (root) => { for (const el of root.querySelectorAll('*')) { all.push(el); if (el.shadowRoot) each(el.shadowRoot); } }; each(document);
  const up = (el) => el.assignedSlot ?? el.parentElement ?? (el.getRootNode() instanceof ShadowRoot ? el.getRootNode().host : null);
  const cur = new Map(); const hand = (el) => { if (!el) return false; let v = cur.get(el); if (v === undefined) { v = getComputedStyle(el).cursor === 'pointer'; cur.set(el, v); } return v; };
  const sees = (el) => { const r = el.getBoundingClientRect(); return r.width >= 6 && r.height >= 6 && r.right + scrollX > 0 && r.bottom + scrollY > 0 && el.checkVisibility({ opacityProperty: true, visibilityProperty: true, contentVisibilityAuto: false }); };
  const words = (el) => (el.innerText ?? el.textContent ?? '').replace(/\s+/g, ' ').trim();
  const off = (el) => el.matches(':disabled,[aria-disabled=true]') || el.closest('[inert]');
  const under = (el) => { const l = [...el.querySelectorAll('*')]; if (el.shadowRoot) l.push(...el.shadowRoot.querySelectorAll('*')); return l; };
  for (const el of all) {
    const t = el.localName; let c = '';
    if ((t === 'a' && el.hasAttribute('href')) || t === 'button' || t === 'select' || t === 'textarea' || t === 'summary' || (t === 'input' && el.type !== 'hidden')) c = 'native';
    else if (t === 'label' && el.control && !el.control.disabled) c = sees(el.control) ? 'label, control seen' : 'label, control hidden';
    else if (el.dataset?.probe) c = hand(el) || el.tabIndex >= 0 || el.getAttribute('role') ? `${'script'}, looks so` : 'script, no sign';
    else if (hand(el) && !hand(up(el))) c = 'hand only';
    if (!c || !sees(el) || off(el) || el.closest('[aria-hidden=true]') || (t === 'label' && el.control?.disabled)) continue;
    const r = el.getBoundingClientRect(), w = words(el);
    if (c !== 'native' && (r.width * r.height > innerWidth * innerHeight * 0.35 || w.length > 300)) continue;
    let how = 'none';
    for (let n = el; n; n = up(n)) if (P.has(n)) { how = 'own'; break; }
    if (how === 'none' && t === 'label' && P.has(el.control)) how = 'own';
    if (how === 'none') { const l = el.closest('label'); if (l && l !== el && (P.has(l) || (l.control && P.has(l.control)))) how = 'own'; }
    if (how === 'none' && under(el).some((n) => P.has(n))) how = 'part';
    const k = (out.classes[c] ??= { own: 0, part: 0, none: 0 }); k[how]++;
    if (how === 'none' && out.misses.length < 400) out.misses.push({ c, t, w: w.slice(0, 50), a: el.closest('[aria-hidden=true]') ? 'aria-hidden' : '', id: (el.getAttribute('aria-label') ?? el.title ?? '').slice(0, 40), cls: String(el.className?.baseVal ?? el.className ?? '').slice(0, 50), x: Math.round(r.x), y: Math.round(r.y), wd: Math.round(r.width), h: Math.round(r.height) });
  }
  return JSON.stringify(out);
})()
