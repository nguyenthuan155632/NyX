const $=(s,e=document)=>e.querySelector(s),$$=(s,e=document)=>[...e.querySelectorAll(s)];
let at=0,sel=-1,pins=true;const calm=()=>document.body.classList.contains('calm');
const logo=`<svg width="14" height="16" viewBox="0 0 14 16" fill="none" stroke-width="1.7" aria-hidden="true"><path d="M7 0V3C7 5 2 5 2 8S7 11 7 13V16" stroke="var(--a)"/><path d="M7 0V3C7 5 12 5 12 8S7 11 7 13V16" stroke="var(--b)"/></svg>`;
function draw(){
  const s=S[at],blind=!!s.blind,needs=/asks you|for you|shaken|interrupt/.test(s.status||'');
  sel=s.sel??-1;let html;
  if(s.phones)html=`<div class="phones">${s.phones.join('')}</div>`;
  else{
    const seam=s.raw?'':`<div class="seam ${s.form} ${s.seal||blind?'sealed':''}" ${s.narrow?'style="position:absolute;right:0;top:0;bottom:0;width:470px;z-index:5"':''} role="region" aria-label="Council">${s.form=='rest'?`<div class="rows" data-thr="rest">${s.rows.map((r,i)=>`<div data-k="${r[0]}" data-i="${i}"></div>`).join('')}</div>`:s.body}</div>`;
    const inner=s.raw||(s.form=='focus'?seam:`${s.L}${seam}${s.Rt}`);
    html=`<div class="win" ${s.narrow?'style="left:250px;right:250px"':''}><header class="title"><span class="dots"><i></i><i></i><i></i></span><div class="tray"><div class="tab on">nyx</div><div class="tab">docs</div></div><span class="grow"></span>${s.raw?'':`<button class="chip ${needs?'need':'on'}" data-chip>${blind?'Council':logo+' Council'} <kbd>⇧⌘U</kbd></button>`}${s.narrow?'':`<span class="chip">Pilot <kbd>⇧⌘P</kbd></span><span class="chip">Git <kbd>⇧⌘G</kbd></span><span class="chip">Files <kbd>⌘P</kbd></span>`}</header>
    <div class="area" style="flex-direction:column"><div class="area" style="flex:1">${inner}</div>${s.foot||''}</div><footer class="status"><b>main</b><span>2 panes</span><span class="${needs?'N':''}" data-status>${s.status||'No Council'}</span><span class="grow"></span>${s.narrow?'':'<span>87×38</span><span class="M">0.84 ms</span>'}</footer></div>`;
  }
  $('#stage').innerHTML=html;
  if(s.seal&&s.form=='compact'){const r=$('.seam');const w=document.createElement('div');w.className='rows';w.dataset.thr='wall';w.style.cssText='position:absolute;left:0;top:66px;bottom:118px;width:44px';w.innerHTML='<div data-k="sealed" style="height:100%"></div>';r.append(w)}
  $$('[data-topic]').forEach(e=>topic(e,+e.dataset.topic));
  if(blind)web();
  if(sel>=0)$$('.pr').forEach(e=>e.style.background=+e.dataset.i==sel?'var(--lift)':'');
  figures();
  if(s.reveal&&!calm()){$$('.from-l,.from-r').forEach((e,i)=>e.animate([{transform:`translateX(${i?60:-60}%)`,opacity:0},{transform:'none',opacity:1}],{duration:320,easing:'ease-out'}))}
  notes(s);rail();fit();
}
function figures(){const blind=!!S[at].blind;$$('[data-thr]').forEach(b=>{const m=b.dataset.thr;
  const w={rest:{cx:6,d:4.4,tight:true},compact:{cx:22,d:11},wall:{cx:22,d:11},open:{cx:28,d:13},plan:{cx:0,d:34},phone:{cx:17,d:9,lanes:['pa','pb'],ink:'ink2',ground:'card',need:'ac',mint:'ac'}}[m];
  if(m=='plan'){const r=b.querySelector('.pr'),cs=getComputedStyle(r).gridTemplateColumns.split(' ').map(parseFloat);w.cx=20+cs[0]+cs[1]+cs[2]/2}
  threads(b,{...w,blind})})}
function topic(e,i){const [h,st,x]=TOPIC[i];e.innerHTML=`<h3>${h} <small>${st}</small></h3><div class="scroll">${x}</div>${field('to both ▾','Join in<span class="caret" style="opacity:0"></span>')}`}
function pick(i){const rows=$$('.r[data-i],.pr[data-i]');if(!rows.length)return;sel=(i+rows.length)%rows.length;rows.forEach(r=>{const on=+r.dataset.i==sel;r.classList.toggle('sel',on);if(r.matches('.pr'))r.style.background=on?'var(--lift)':''});rows[sel].focus({preventScroll:true});const t=$('[data-topic]');if(t&&TOPIC[sel]){topic(t,sel);place()}}
function next(step){const rows=$$('.r[data-i],.pr[data-i]');let i=sel;for(let n=0;n<rows.length;n++){i=(i+step+rows.length)%rows.length;if(['dispute','open','part','shaken'].includes(rows[i].dataset.k))return pick(i)}}
function notes(s){const n=Array.isArray(s.notes)?s.notes:Object.values(s.notes);
  $('#notes').innerHTML=`<div><h2>${s.id.replace(/^0/,'')}. ${s.name}</h2><ol>${n.map((x,i)=>`<li><b>${i+1}</b><span>${x}</span></li>`).join('')}</ol></div><div><table>${s.keys.map(r=>`<tr><td>${r[0].split(' ').map(k).join(' ')}</td><td>${r[1]}</td></tr>`).join('')}</table></div>`;place()}
function place(){$$('.pin').forEach(e=>e.remove());const s=S[at],st=$('#stage'),z=st.getBoundingClientRect(),q=z.width/1440;const put=(e,n)=>{if(!e)return;const r=e.getBoundingClientRect(),p=document.createElement('span');p.className='pin';p.textContent=n;p.style.left=Math.min(1418,Math.max(4,(r.right-z.left)/q-11))+'px';p.style.top=Math.max(4,(r.top-z.top)/q-8)+'px';st.append(p)};
  $$('[data-n]',st).forEach(e=>put(e,e.dataset.n));
  (s.pin||[]).forEach(([c,n])=>put($(c,st),n));
  if(!Array.isArray(s.notes))Object.keys(s.notes).forEach((w,i)=>{const e={seam:'.seam .rows',chip:'[data-chip]',status:'[data-status]',web:'.web .f'}[w];put($(e,st),i+1)})}
function rail(){const gs=[...new Set(S.map(s=>s.group))];$('#list').innerHTML=gs.map(g=>`<h2>${g}</h2>`+S.map((s,i)=>s.group==g?`<button class="s" data-go="${i}" aria-current="${i==at}"><i>${s.id.replace(/^0/,'')}</i><span>${s.name}</span></button>`:'').join('')).join('');$('#list [aria-current=true]')?.scrollIntoView({block:'nearest'})}
function fit(){const w=$('#main').clientWidth-40,h=innerHeight-210,q=Math.max(.5,Math.min(1,w/1440,Math.max(h/860,.72)));$('#stage').style.transform=`scale(${q})`;$('#fit').style.cssText=`width:${1440*q}px;height:${860*q}px`;place()}
function go(i,hash=true){at=(i+S.length)%S.length;if(hash)history.replaceState(null,'','#'+S[at].id);draw()}
const to=id=>go(S.findIndex(s=>s.id==id));
// two pages in step
const ITEMS=[['High','A second click submits twice'],['High','An edit is lost when two phones return'],['Medium','The header covers the first row'],['Low','A label has no colour in Foil'],['Medium','The queue is read twice']];let flt='All';
function web(){for(const s of ['x','y']){const b=$(`.web.${s}`);$('.f',b).innerHTML=['All','High','Medium','Low'].map(f=>`<button class="${f==flt?'on':''}" data-w="${f}">${f}${s=='x'?'':' '+(f=='All'?5:ITEMS.filter(i=>i[0]==f).length)}</button>`).join('');$('ul',b).innerHTML=ITEMS.filter(i=>flt=='All'||i[0]==flt).map(i=>s=='x'?`<li><i>${i[0]}</i>${i[1]}</li>`:`<li>${i[1]}<i style="margin-left:auto">${i[0]}</i></li>`).join('')}}
let hold=0;
document.addEventListener('click',e=>{const q=c=>e.target.closest(c);let x;
  if(x=q('[data-go]'))return go(+x.dataset.go);
  if(x=q('[data-w]')){flt=x.dataset.w;web();return}
  if(x=q('#judge .btn')){$('#judge').innerHTML='<span>Stored. <b>X is Codex</b>, 18 min, cost not told. <b>Y is Claude Code</b>, 24 min, $2.10.</span>';return}
  if(x=q('[data-act=approve]')){$('#stage .title [data-chip]').className='chip on';$$('.pr small').forEach(r=>{r.insertAdjacentHTML('beforeend',' <span class="M">✓</span>')});x.parentNode.innerHTML='<span class="M">Approved by you. They begin to build.</span>';return}
  if(q('[data-chip]'))return cycle();
  if(q('.seam.rest')&&!S[at].blind)return S[at].seal?to('05'):to('08b');
  if(x=q('.r[data-i],.pr[data-i]')){if(S[at].id=='08b'){to('09')}pick(+x.dataset.i);return}
  if(x=q('[data-set]')){const c=x.dataset.set,on=document.body.classList.toggle(c);x.setAttribute('aria-pressed',c=='nopins'?!on:on);if(c=='light')figures()}});
document.addEventListener('pointerdown',e=>{const b=e.target.closest('[data-hold]');if(!b)return;const i=$('i',b),t0=performance.now();hold=1;(function f(t){if(!hold){i.style.width=0;return}const p=Math.min(1,(t-t0)/600);i.style.width=Math.max(0,p*100)+'%';if(p<1)requestAnimationFrame(f);else{$('span',b).textContent='Approved';hold=0;i.style.width=0}})(t0)});
addEventListener('pointerup',()=>hold=0);
function cycle(){const id=S[at].id;to({ '04':'05','05':'04','08':'08b','08b':'09','09':'08','10':'09'}[id]||'08')}
document.addEventListener('keydown',e=>{if(e.target.matches('input,textarea'))return;const c=e.key,cmd=e.metaKey||e.ctrlKey;
  if(cmd&&e.shiftKey&&c.toLowerCase()=='u'){e.preventDefault();return cycle()}
  if(cmd&&e.shiftKey&&c=='Enter'){e.preventDefault();return to(S[at].id=='10'?'09':'10')}
  if(cmd&&c=='Enter'){$('#stage .btn.go')?.click();return}
  if(cmd||e.altKey)return;
  const m={ArrowRight:()=>go(at+1),ArrowLeft:()=>go(at-1),j:()=>pick(sel+1),k:()=>pick(sel-1),ArrowDown:()=>pick(sel+1),ArrowUp:()=>pick(sel-1),n:()=>next(1),p:()=>next(-1),v:()=>S[at].seal&&to('06'),t:()=>to(S[at].id=='27'?'09':'27'),s:()=>to('12'),x:()=>to('13'),i:()=>to('14'),e:()=>to('15'),E:()=>to('16'),Escape:()=>({'10':'09','09':'08b','08b':'08','05':'04'})[S[at].id]&&to({'10':'09','09':'08b','08b':'08','05':'04'}[S[at].id])}[c];
  if(m){e.preventDefault();m()}});
addEventListener('resize',fit);addEventListener('hashchange',()=>{const i=S.findIndex(s=>s.id==location.hash.slice(1));if(i>=0)go(i,false)});
if(matchMedia('(prefers-reduced-motion:reduce)').matches)document.body.classList.add('calm');
go(Math.max(0,S.findIndex(s=>s.id==(location.hash.slice(1)||'08'))),false);
