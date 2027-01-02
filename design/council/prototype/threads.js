// The figure: one function for the seam, the plan and the phone.
// box: positioned element whose children [data-k] are the rows; cx: middle; d: how far the threads part.
const C=v=>`var(--${v})`;
function threads(box,{cx,d,lanes=['a','b'],blind=false,tight=false,ink='text',ground='surf',need='need',mint='mint'}){
  const rows=[...box.querySelectorAll(':scope>[data-k]')].map(e=>({k:e.dataset.k,y:e.offsetTop,h:e.offsetHeight}));
  if(!rows.length)return;
  const gap=tight?7:11;for(let i=rows.length-1;i>0;i--)if(rows[i].k=='dispute'&&rows[i-1].k=='dispute'&&rows[i].h>gap*3){rows[i-1].h-=gap;rows.splice(i,0,{k:'pinch',y:rows[i].y-gap,h:gap*2});rows[i+1].y+=gap;rows[i+1].h-=gap}
  const H=box.scrollHeight,[a,b]=lanes.map(C),t=C(ink),near=tight?1:1.2,out=[];
  const X={agree:[0,0],ok:[-near*1.6,near*1.6],but:[0,0],part:[-d*.38,d*.38],dispute:[-d,d],a:[-d*.38,d],b:[-d,d*.38],open:[-d*.6,d*.6],sealed:[-d,d],me:[0,0],old:[0,0],shaken:[0,0],end:[-d,d],over:[0,d*.8],later:[-d*.5,d*.5],solo:[-d*.7,d*.7],pinch:[-d*.35,d*.35]};
  const one=k=>['agree','but','ok','me','old','shaken'].includes(k);
  const line=(D,c,w=1.6,x='')=>out.push(`<path d="${D}" fill="none" stroke="${c}" stroke-width="${w}" stroke-linecap="round" ${x}/>`);
  const turn=tight?7:11;
  rows.forEach((r,i)=>{
    const y0=i?r.y:0,y1=i==rows.length-1?H:r.y+r.h,m=(y0+y1)/2,[xa,xb]=X[r.k].map(v=>cx+v),n=rows[i+1]&&X[rows[i+1].k].map(v=>cx+v);
    const top=i&&one(rows[i-1].k)!=one(r.k)||i&&X[rows[i-1].k][0]!=X[r.k][0]||i&&X[rows[i-1].k][1]!=X[r.k][1]?turn:0;
    if(r.k=='sealed'&&box.dataset.wall!=='no')out.push(`<rect x="${cx-d+2}" y="${y0}" width="${2*d-4}" height="${y1-y0}" fill="${C('sealed')}"/>`);
    const px=i?X[rows[i-1].k].map(v=>cx+v):[xa,xb];
    const lane=(x,p,c,dash,op='')=>{const g=r.k=='open'?(tight?5:9):0;
      const s=top&&p!=x?`M${p} ${y0-turn}C${p} ${y0} ${x} ${y0-turn*.2} ${x} ${y0+turn}`:`M${x} ${y0-(i?0:0)}`;
      const from=top&&p!=x?y0+turn:y0, to=n&&X[rows[i+1].k].some((v,j)=>v!=X[r.k][j])?y1-turn:y1;
      const body=g?`${s}L${x} ${m-g}M${x} ${m+g}L${x} ${to}`:`${s}L${x} ${Math.max(from,to)}`;
      line(body,c,1.7,(dash?'stroke-dasharray="5 4" ':'')+op)};
    const merged=one(r.k);
    const ca=merged?t:blind?t:a,cb=merged?t:blind?t:b;
    if(merged&&top&&!one(rows[i-1].k)){ // the two come in with their own colours
      line(`M${px[0]} ${y0-turn}C${px[0]} ${y0} ${cx} ${y0-turn*.2} ${xa} ${y0+turn}`,blind?t:a,1.7);
      line(`M${px[1]} ${y0-turn}C${px[1]} ${y0} ${cx} ${y0-turn*.2} ${xb} ${y0+turn}`,blind?t:b,1.7,blind?'stroke-dasharray="5 4"':'');
      const to=n&&X[rows[i+1].k].some((v,j)=>v!=X[r.k][j])?y1-turn:y1;
      (r.k=='ok'?[xa,xb]:[cx]).forEach(x=>line(`M${x} ${y0+turn}L${x} ${Math.max(y0+turn,to)}`,t,r.k=='ok'?1.4:2,r.k=='old'?'stroke-dasharray="2 4"':''));
    }else if(merged&&r.k!='ok'){
      const to=n&&X[rows[i+1].k].some((v,j)=>v!=X[r.k][j])?y1-turn:y1;
      line(top?`M${(px[0]+px[1])/2} ${y0-turn}L${cx} ${to}`:`M${cx} ${y0}L${cx} ${to}`,t,2,r.k=='old'?'stroke-dasharray="2 4"':'');
    }else{ if(r.k=='later'){lane(xa,px[0],ca,true);lane(xb,px[1],cb,true)}else{ lane(xa,px[0],r.k=='over'?t:ca,false,r.k=='b'?'opacity=".45"':''); lane(xb,px[1],cb,blind,r.k=='a'?'opacity=".45"':r.k=='end'?'opacity="0"':'');} }
    if(r.k=='part')[-1,0,1].forEach(j=>{const y=m+j*(tight?5:7);line(`M${xa} ${y}L${xb} ${y}`,t,1.1)});
    if(r.k=='but'){out.push(`<path d="M${cx-4} ${m-4}L${cx+4} ${m}L${cx-4} ${m+4}Z" fill="${C(ground)}" stroke="${blind?t:b}" stroke-width="1.4"/>`)}
    if(r.k=='open'&&!tight)out.push(`<text x="${cx}" y="${m+4}" text-anchor="middle" font-size="12" fill="${C(need)}">?</text>`);
    if(r.k=='over'||r.k=='me')out.push(`<path d="M${tight?0:Math.max(0,cx-d-4)} ${m}L${cx} ${m}" stroke="${C(mint)}" stroke-width="2.4"/><circle cx="${cx}" cy="${m}" r="${tight?2.4:3.4}" fill="${C(mint)}"/>`);
    if(r.k=='shaken')out.push(`<path d="M${cx-5} ${m-9}l7 6l-6 5l8 7" fill="none" stroke="${C(ground)}" stroke-width="5"/><path d="M${cx} ${m-11}l4 7l-7 4l7 5l-4 7" fill="none" stroke="${C(need)}" stroke-width="1.8"/>`);
    if(r.k=='end')out.push(`<path d="M${xb} ${y0}L${xb} ${m}M${xb-3} ${m}L${xb+3} ${m}" stroke="${b}" stroke-width="1.7"/>`);
  });
  const svg=`<svg class="thr" width="${cx+d+8}" height="${H}" aria-hidden="true">${out.join('')}</svg>`;
  box.querySelector(':scope>svg.thr')?.remove();box.insertAdjacentHTML('afterbegin',svg);
}
const WORD={agree:'= agreed',ok:'= agreed',but:'=! 1 concern',part:'~ in part',over:'+ yours, Codex objects',dispute:'<> disputed',a:'< only Claude',b:'> only Codex',open:'? open',sealed:'sealed',me:'+ yours',old:'x replaced',shaken:'! shaken',end:'ended'};
