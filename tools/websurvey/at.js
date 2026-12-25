// What is drawn at these points, where words were seen that the text lacks.
(pts) => JSON.stringify(pts.map(([x, y]) => { let el = document.elementFromPoint(x, y); while (el?.shadowRoot?.elementFromPoint(x, y) && el.shadowRoot.elementFromPoint(x, y) !== el) el = el.shadowRoot.elementFromPoint(x, y);
  if (!el) return 'nothing'; if (['canvas', 'img', 'video', 'iframe', 'svg', 'picture', 'object', 'embed'].includes(el.localName) || el.closest('svg')) return el.closest('svg') ? 'svg' : el.localName;
  for (let n = el, i = 0; n && i < 4; n = n.parentElement, i++) if (getComputedStyle(n).backgroundImage.includes('url(')) return 'background';
  if (el.closest('[aria-hidden=true]')) return 'aria-hidden'; if (el.querySelector('img,canvas,svg,video')) return `${el.localName} over a picture`; return el.localName; }))
