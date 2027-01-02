// The simulated coordinator: a list of events, and a state that is worked out from it.
// Nothing else is kept. Replay, branches and approvals use the same function.
const hash=s=>{let h=2166136261;for(const c of s){h^=c.charCodeAt(0);h=Math.imul(h,16777619)}return (h>>>0).toString(16).padStart(8,'0').slice(0,4)};
const SEATS=['a','b'],NAME={a:'Claude Code',b:'Codex',p:'You',n:'NyX'};
function fresh(){return {phase:'none',seats:{},rows:[],turns:[],notes:[],ev:[],exps:[],tasks:[],branches:[],approvals:[],checks:[],findings:[],sealed:{},challenge:null,at:0,paused:false,objective:0,goal:'',unsure:[],joined:null,commits:false,wake:{ok:true,limit:20,used:0},git:{target:'main',base:'4be1',tip:'4be1',epoch:0,touched:{}}}}
// decisions: what these rest on, whole way up; and what rests on one, whole way down. A circle ends by itself
const above=(s,ids)=>{const out=new Set(),go=i=>{if(out.has(i))return;const r=s.rows.find(r=>r.id==i);if(!r)return;out.add(i);(r.dep||[]).forEach(go)};ids.forEach(go);return out};
const below=(s,id)=>s.rows.filter(r=>r.id!=id&&above(s,[r.id]).has(id));
// the words stay and so does who signed them, but it has to be said again that they still hold
function mark(r,why,at){if(!r.text)return;const seats=SEATS.filter(k=>r.stance[k]&&!r.stance[k].old),person=!!(r.ruling&&r.ruling.yes);if(!seats.length&&!person)return;r.confirm={why,seats,person};r.hist.push({t:`To be confirmed: ${why}`,at})}
function put(s,e){
  const row=id=>s.rows.find(r=>r.id==id),x=e.d;
  ({created(){s.title=x.title;s.goal=x.title;s.mode=x.mode;s.phase=x.phase||'alone';s.objective=1;s.commits=!!x.commits;if(x.wake)s.wake={...s.wake,...x.wake}},
    objective(){s.objective++;s.goal=s.title=x.text;s.sealed={};s.rows.forEach(r=>mark(r,'the objective changed',e.t))},
    sure(){s.seats[x.seat].sure=x.sure},unsure(){s.unsure.push({...x,id:e.n})},unsured(){s.unsure=s.unsure.filter(u=>u.id!=x.id)},
    rung(){s.wake.used++},wake(){Object.assign(s.wake,x)},
    moved(){s.git.tip=x.tip;if(x.rewritten){s.git.epoch++;s.git.base=x.tip}else s.tasks.forEach(t=>{if(overlap(t.area,x.files||[]))s.git.touched[t.id]=x.tip})},
    target(){s.git.target=x.name;s.git.tip=x.tip||s.git.tip;if(!x.contains)s.git.epoch++},
    joined(){s.joined={target:s.git.target,tip:s.git.tip,plan:planRev(s).id}},
    commit(){const t=s.tasks.find(t=>t.id==x.task);t.commits=1;t.by=x.by},
    seat(){s.seats[x.seat]={...(s.seats[x.seat]||{}),...x}},
    sealed(){s.sealed[x.seat]=true;s.seats[x.seat].now='is ready';},
    opened(){s.phase='talk';s.sealed={};SEATS.forEach(k=>s.seats[k]&&(s.seats[k].now='reads'))},
    phase(){s.phase=x.to},
    row(){s.rows.push({rev:1,stance:{},hist:[],from:[],dep:[],claims:{},...x})},
    reword(){const r=row(x.row);r.text=x.text;r.rev++;r.by=x.by;r.parents=x.parents||r.parents;r.ruling=null;r.stance=Object.fromEntries(Object.entries(r.stance).map(([k,v])=>[k,{...v,old:true}]));delete r.open;r.confirm=null;r.hist.push({t:`New wording by ${NAME[x.by]}`,at:e.t});below(s,r.id).forEach(q=>mark(q,`“${r.title}” has a new wording`,e.t))},
    stand(){const r=row(x.row),b=r.stance[x.seat];r.stance[x.seat]={...x,rev:r.rev};if(r.confirm){r.confirm.seats=r.confirm.seats.filter(k=>k!=x.seat);if(!r.confirm.seats.length&&!r.confirm.person)r.confirm=null}if(SEATS.every(k=>{const v=r.stance[k];return v&&!v.old&&v.rev==r.rev&&v.say=='agree'}))r.reopened=false;r.hist.push({seat:x.seat,say:x.say,conf:x.conf,from:b&&b.conf,was:b&&b.say,why:x.why,because:x.because,at:e.t})},
    rule(){const r=row(x.row);r.ruling={yes:x.yes!==false,rev:r.rev,on:x.on||'Mac'};r.confirm=null;r.reopened=false;r.later=false;r.hist.push({t:`${x.yes===false?'Rejected':'Decided'} by you, on the ${x.on||'Mac'}`,at:e.t})},
    later(){row(x.row).later=true}, 
    reopen(){const r=row(x.row);r.reopened=true;r.later=false;r.ruling=null;r.hist.push({t:`Reopened: ${x.why}`,at:e.t})},
    shaken(){row(x.row).shaken=x.why},
    turn(){s.turns.push({...x,at:e.t,n:e.n});if(x.by!='p'&&s.seats[x.by])s.seats[x.by].now=''},
    idea(){const t=s.turns.find(t=>t.id==x.turn);t.idea=!t.idea},
    note(){s.notes.push({...x,at:e.t,n:e.n});s.seats[x.to].guided=(s.seats[x.to].guided||0)+1},
    shared(){s.notes.find(n=>n.id==x.note).shared=true},
    evidence(){s.ev.push({...x,at:e.t})},
    exp(){const o=s.exps.find(v=>v.id==x.id);o?Object.assign(o,x):s.exps.push({...x})},
    fork(){s.branches.push({...x,state:'open',n:e.n,at:e.t})},
    branch(){Object.assign(s.branches.find(b=>b.id==x.id),x)},
    checks(){s.checks=x.list},
    approve(){s.approvals.push({...x,at:e.t});if(x.phase)s.phase=x.phase},
    task(){const t=s.tasks.find(v=>v.id==x.id);t?Object.assign(t,x):s.tasks.push({commits:0,...x})},
    finding(){const f=s.findings.find(v=>v.id==x.id);f?Object.assign(f,x):s.findings.push({...x})},
    challenge(){s.challenge=x.state},
    lost(){s.seats[x.seat].gone=true;s.seats[x.seat].now='has ended'},
    back(){Object.assign(s.seats[x.seat],{gone:false,now:'',session:(s.seats[x.seat].session||1)+1,how:x.how})},
    paused(){s.paused=true},resumed(){s.paused=false},recalled(){s.recalled=x.ids},closed(){s.phase='closed'}}[e.k]||(()=>{}))();
  s.at=e.n;return s}
// a branch shares the events of its parent up to the point where it began.
// Consent to wake, its limit, each wake that was used and a pause are of the whole Council: they count in every branch,
// wherever they were written, also in a branch that was made from the past
const WHOLE=['wake','rung','paused','resumed'];
function fold(events,br='main',upto=Infinity){
  const f=events.find(e=>e.k=='fork'&&e.d.id==br),s=fresh();
  for(const e of events){if(e.n>upto)break;if(e.br==br||WHOLE.includes(e.k)||br!='main'&&e.br=='main'&&e.n<=f.d.at||br!='main'&&['seat','sure'].includes(e.k)&&e.br=='main')put(s,JSON.parse(JSON.stringify(e)))}
  s.br=br;s.allBranches=events.filter(e=>e.k=='fork'&&e.n<=upto).map(e=>({...e.d,...Object.assign({},...events.filter(v=>v.k=='branch'&&v.d.id==e.d.id&&v.n<=upto).map(v=>v.d))}));return s}
// what a row is, from who signed which wording and what the person ruled. Only "agree" is agreement: an abstention never is
function word(r,s){
  const now=v=>v&&!v.old&&v.rev==r.rev?v:null,V=SEATS.map(k=>now(r.stance[k])),[a,b]=V,is=w=>V.filter(v=>v&&v.say==w),obj=is('object'),yes=is('agree'),none=is('abstain'),con=yes.filter(v=>v.concern),all=yes.length==SEATS.length;
  if(r.replaced)return ['old','x replaced'];
  if(r.shaken)return ['shaken','! shaken'];
  if(r.later)return ['later','- later'];
  if(r.confirm&&(r.confirm.person||!obj.length))return ['part',r.confirm.person?'~ you have to confirm':'~ to be confirmed'];
  if(r.ruling&&r.ruling.yes){if(obj.length)return ['over',`+ yours, ${NAME[obj[0].seat]} objects`];if(all)return [con.length?'but':'agree',con.length?'=! 1 concern':'= agreed'];return ['me',none.length?`+ yours, ${NAME[none[0].seat]} abstains`:'+ yours']}
  if(r.reopened)return ['dispute','<> reopened'];
  if(obj.length)return ['dispute','<> disputed'];
  if(all)return [con.length?'but':'agree',con.length?'=! 1 concern':'= agreed'];
  if(none.length==SEATS.length)return ['open','? both abstain'];
  if(none.length&&yes.length)return ['part',`~ ${NAME[none[0].seat]} abstains`];
  if(a||b)return ['part',`~ ${NAME[a?'b':'a']} has to sign`];
  if(r.ask)return ['open','? asks you'];
  if(r.claims.a&&r.claims.b)return ['dispute','<> disputed'];
  if(r.claims.a)return ['a','< only Claude'];if(r.claims.b)return ['b','> only Codex'];
  return ['open','? open']}
const settled=r=>['agree','but','me','over','old'].includes(word(r)[0]);
// a path of a task and a changed file: one is the other, or a folder above it. "…" stands for folders in between
const overlap=(area,files)=>String(area||'').split(',').map(a=>a.trim()).filter(Boolean).some(a=>{const [x,y]=a.split('…');return files.some(f=>y!=null?f.startsWith(x)&&f.includes(y.replace(/^\//,'')+'/'):f==a||f.startsWith(a.replace(/\/$/,'')+'/')||a.startsWith(f.replace(/\/$/,'')+'/'))});
// everything a task needs: the tasks before it, the decisions of all of them, and what those rest on
const before=(t,s)=>{const out=new Set(),go=i=>{if(out.has(i))return;const t=s.tasks.find(t=>t.id==i);if(!t)return;out.add(i);(t.needs||[]).forEach(go)};go(t.id);return [...out].map(i=>s.tasks.find(t=>t.id==i))};
const grounds=(t,s)=>above(s,before(t,s).flatMap(t=>t.of||[]));
const open_=(ids,s)=>[...ids].filter(i=>!settled(s.rows.find(r=>r.id==i)));
const why_=s=>[s.objective,s.goal,s.git.epoch];
const rowHash=(r,s)=>hash(JSON.stringify([why_(s),r.id,[...above(s,[r.id])].sort().map(i=>[i,s.rows.find(v=>v.id==i).text])]));
const taskHash=(t,s)=>hash(JSON.stringify([why_(s),t.id,before(t,s).sort((x,y)=>x.id<y.id?-1:1).map(q=>[q.id,q.owner,q.title,q.area,s.git.touched[q.id]||'']),[...grounds(t,s)].sort().map(i=>rowHash(s.rows.find(r=>r.id==i),s))]));
// the scope: what was allowed and how much of it. What was used of a limit is not part of it, so a wake changes no approval
const scopeHash=s=>hash(JSON.stringify([why_(s),s.wake.ok,s.wake.limit,s.commits]));
// one identifiable revision of everything that is approved
function planRev(s){const parts={objective:hash(JSON.stringify([s.objective,s.goal])),target:hash(JSON.stringify([s.git.target,s.git.epoch]))};s.rows.forEach(r=>parts[r.id]=rowHash(r,s));s.tasks.forEach(t=>parts[t.id]=taskHash(t,s));parts.checks=hash(JSON.stringify([why_(s),s.checks]));parts.scope=scopeHash(s);const id=hash(JSON.stringify(parts));return {parts,id,no:1+new Set(s.approvals.map(a=>a.id)).size-(s.approvals.length&&s.approvals.at(-1).id==id?1:0)}}
// changed: other content than what was approved. waits: the same content, but something under it is open again
function approval(s){const p=planRev(s),l=s.approvals.at(-1);if(!l)return {p,state:'none',stale:[],changed:[],waits:[]};
  const changed=[...new Set([...Object.keys(p.parts),...Object.keys(l.parts)])].filter(k=>l.parts[k]!=p.parts[k]);
  const waits=[...s.rows.filter(r=>open_(above(s,[r.id]),s).length),...s.tasks.filter(t=>open_(grounds(t,s),s).length)].map(x=>x.id).filter(k=>!changed.includes(k));
  const stale=[...changed,...waits];return {p,last:l,state:stale.length?'stale':'valid',stale,changed,waits}}
const held=(t,s)=>t.state!='done'&&t.state!='joined'&&(open_(grounds(t,s),s).length>0||approval(s).stale.includes(t.id));
// the scope changed (a limit, what was allowed): no new task starts before it is approved again. What runs goes on
const scopeOpen=s=>{const a=approval(s);return a.state!='none'&&a.changed.includes('scope')};
const mayStart=(t,s)=>!!t&&t.state!='done'&&t.state!='joined'&&!held(t,s)&&(t.state=='works'||!scopeOpen(s));
// done, but for a plan that is not the approved one any more: not joined before it was approved and checked again
const again=(t,s)=>t.state=='done'&&approval(s).stale.includes(t.id);
const loose=s=>s.tasks.filter(t=>t.state=='done'&&!t.commits);
function mayJoin(s){const a=approval(s);if(!s.tasks.length||s.tasks.some(t=>t.state!='done'))return 'Not all tasks are done.';if(a.state!='valid')return 'A part of the plan has to be approved first.';if(loose(s).length)return 'Work of Codex is not committed yet.';return ''}
function mayLand(s){if(s.phase!='result'||!s.joined)return 'Nothing is joined yet.';if(approval(s).state!='valid')return 'A part of the plan has to be approved first.';if(s.joined.target!=s.git.target)return `It was joined for ${s.joined.target}, and now goes to ${s.git.target}. It has to be joined and checked again.`;if(s.joined.tip!=s.git.tip)return `${s.git.target} has moved since it was joined. It has to be joined and checked again.`;if(s.joined.plan!=planRev(s).id)return 'The plan changed since it was joined. It has to be joined and checked again.';return ''}
// What a request of a seat may read. Who is known only by its own word gets what both have been shown, and no more
function visibleTo(s,seat){const known=s.seats[seat]&&s.seats[seat].sure!='typed'&&!s.seats[seat].gone;return {rows:s.phase=='alone'?[]:s.rows,turns:s.phase=='alone'?[]:s.turns,evidence:s.ev.filter(e=>!e.private||known&&e.by==seat),tasks:s.tasks,notes:s.notes.filter(n=>n.shared||known&&n.to==seat),sealed:known&&s.sealed[seat]?[seat]:[]}}
// Agents read the memory of a project only if the project AND the company behind the agent were allowed, and never while sealed
const mayRecall=(grant,agent,s)=>!!(grant&&grant.project&&grant[{a:'anthropic',b:'openai'}[agent]]&&!(s&&(s.phase=='alone'||s.seats[agent]&&s.seats[agent].sure=='typed')));
const mayWake=(s,n=1)=>!s.paused&&s.wake.ok&&s.wake.used+n<=s.wake.limit;
// One page of an inbox. What was seen and waits for an answer is named beside the page and takes no place in it
function inbox(box,ack,size=12){const I=box.items,o=box.open;if(o&&ack==o.id){I.forEach(i=>{if(o.ids.includes(i.id)&&i.state=='delivered')i.state=i.need=='read'?'completed':'acknowledged'});box.open=null}
  if(!box.open){const f=I.filter(i=>i.state=='available'||i.state=='delivered'),due=f.filter(i=>i.need!='read'),rest=f.filter(i=>i.need=='read'),keep=Math.min(rest.length,Math.ceil(size/4)),l=[...due.slice(0,size-keep),...rest];l.length=Math.min(l.length,size);if(l.length<size)l.push(...due.slice(size-keep,size-keep+size-l.length));l.forEach(i=>i.state='delivered');box.open=l.length?{id:'pg_'+(box.n=(box.n||0)+1),ids:l.map(i=>i.id)}:null}
  const ids=box.open?box.open.ids:[],w=I.filter(i=>i.state=='acknowledged');return {page:box.open&&box.open.id,items:ids.map(x=>I.find(i=>i.id==x)),more:I.filter(i=>i.state=='available').length,still:w.slice(0,12).map(i=>i.id),due:w.length+I.filter(i=>i.need!='read'&&(i.state=='available'||i.state=='delivered')).length}}
// A commit for a seat: the approved contents on top of the approved parent. What else is staged or changed stays as it is
function commitOnly(tree,ok){if(tree.parent!=ok.parent)return {refused:'parent_moved',tree};const head={...tree.head},index={...tree.index};for(const [p,c] of Object.entries(ok.files)){const free=index[p]===tree.head[p]||index[p]===c;if(c===null)delete head[p];else head[p]=c;if(free){if(c===null)delete index[p];else index[p]=c}}return {commit:head,tree:{...tree,head,index,work:tree.work}}}
