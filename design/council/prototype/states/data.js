// Representative data. No number here was measured.
const esc=s=>s.replace(/&/g,'&amp;').replace(/</g,'&lt;');
const P=[ // the plan of scenario A
 ['agree','Ids of findings never change'],['agree','The channel the phone has'],['dispute','What is sent'],['part','How many changes may wait'],
 ['dispute','Who wins when both changed it'],['open','What a refused change looks like'],['b','Only send when reconnecting'],['but','Old phones keep working'],['a','Waiting changes survive a restart']];
const plan=(...ch)=>P.map((r,i)=>{const c=ch.find(c=>c[0]==i);return c?[c[1],c[2]||r[1]]:r});
const AGREED=plan([2,'but'],[3,'agree'],[4,'agree'],[5,'over'],[6,'agree'],[7,'agree'],[8,'agree']);
const SEALED=[['sealed','']];
const who=(l,n,m,s)=>`<div class="who"><b class="${l}">${n}</b><span>${m}</span><span>${s||''}</span></div>`;
const pane=(l,name,model,state,body,{foc=false,typed='',title=''}={})=>`<section class="pane ${foc?'':'quiet'}" aria-label="${name}" ${title}>${who(l,name,model,state)}<pre>${body}</pre><div class="in ${foc?'':'off'}">› ${typed}<span></span></div></section>`;
const CL=(b,o={})=>pane('A','Claude Code','Opus 5.6',o.st||'',b,o), CX=(b,o={})=>pane('B','Codex','GPT-6.2 Sol',o.st||'',b,o);
const a1=`<span class="D">●</span> Read(src/app/remote/findings.rs)
  <span class="D">⎿  166 lines</span>
<span class="D">●</span> Search("fn finding_")
  <span class="D">⎿  14 matches in 6 files</span>

The phone asks the Mac for each act and waits for
the answer. Without a connection there is nothing
to wait for, so what it did has to be kept as
something the Mac can carry out later.

<span class="D">●</span> Read(crates/nyx-review/src/reviewer.rs)
  <span class="D">⎿  FindingId { by, id }</span>

Ids are chosen once by the reviewer and stay. That
is enough to send single operations.
`;
const b1=`<span class="D">•</span> Ran rg -n "Findings" crates/nyx-remote/src
  <span class="D">└ 31 lines</span>
<span class="D">•</span> Read topic.rs, request.rs, latest.rs

Findings already go to the phone as a whole, latest
only. The other direction could work the same way:
the phone keeps its copy, and both compare versions
when they meet.

<span class="D">•</span> Ran cargo test -p nyx-remote latest
  <span class="D">└ 9 passed</span>
`;
const a2=a1+`
<span class="M">●</span> nyx council propose
  <span class="D">⎿  sealed. 6 claims. The other participant is not
     told.</span>
<span class="M">●</span> nyx council wait
  <span class="D">⎿  waiting…</span>`;
const b2=b1+`
<span class="D">•</span> Working through what happens when two phones
  come back at the same time…`;
const a3=a1+`
<span class="M">●</span> nyx council inbox
  <span class="D">⎿  d3 needs an answer</span>

It is right that a phone which missed one answer
would drift without anyone noticing. My answer to
each operation does not cover a crash in between.

<span class="M">●</span> nyx council say d3 --kind concede
  <span class="D">⎿  ok  seq 38, next: the other participant</span>`;
const b3=b1+`
<span class="M">•</span> nyx council inbox
  <span class="D">└ d3: a counter, cites b.1</span>

Two phones that were both away: the second to come
back writes over the first. I have no answer to
that with whole reviews. How often does it happen?

<span class="M">•</span> nyx council say d3 --kind question
  <span class="D">└ ok  seq 40</span>`;
const t=(l,who,kind,text,cite='',as=false)=>`<div class="turn ${l}${as?' as':''}"><div><b class="${l=='p'?'M':l.toUpperCase()}">${who}</b> ${kind}</div><p>${text}</p>${cite?`<span class="cite">${cite}</span>`:''}</div>`;
const field=(to,text,cls='',n='')=>`<div class="field ${cls}" ${n?`data-n="${n}"`:''}><span class="to">${to}</span><span class="t">${text}</span><kbd>Fn</kbd><kbd>↩</kbd></div>`;
const k=x=>`<kbd>${x}</kbd>`,btn=(x,key,go='',at='')=>`<button class="btn ${go}" ${at}>${x} ${key?k(key):''}</button>`;
const TOPIC={
 0:['Ids of findings never change','agreed, revision 1',t('a','Claude Code','claim','FindingId is the reviewer and the id it chose itself. Nothing in the store changes it.','crates/nyx-review/src/reviewer.rs')+t('b','Codex','claim','The same. A repeated add with another text is a new revision of the same id.')],
 1:['The channel the phone has','agreed, revision 1',t('b','Codex','claim','The paired, encrypted channel. A new feature name, so old phones are not sent it.','crates/nyx-remote/src/wire.rs')],
 2:['What is sent','disputed, 4 turns',t('b','Codex','counters','With operations, a phone that missed one drifts for ever. Nothing in your proposal would notice.','to claim a.1')+t('a','Claude Code','concedes','True. Answering each one does not cover a crash between the two.','to claim b.3')+t('a','Claude Code','counters','A whole review overwrites. Two phones were away, both change something, and the second to return wins everything.','to claim b.1')+t('b','Codex','asks','How often does that happen?')],
 3:['How many changes may wait','agreed in part',t('a','Claude Code','claim','At most 500. After that the phone says so.')+t('b','Codex','claim','A limit, yes. But of bytes, since a note can be long.')],
 4:['Who wins when both changed it','disputed: one of you thinks you agree',t('a','Claude Code','claim','The last change wins: the last one to <b>arrive</b>.')+t('b','Codex','claim','The last change wins: the last one to be <b>made</b>.')],
 5:['What a refused change looks like','open',t('a','Claude Code','asks you','This is a question of taste. Neither of us has evidence.')],
 6:['Only send when reconnecting','only Codex',t('b','Codex','claim','No timer on the phone. It sends when the link is back, and when something is written.')],
 7:['Old phones keep working','agreed, 1 concern',t('b','Codex','signs, with a concern','Agreed. But nothing tests it. It should become a test with a phone that does not name the feature.')],
 8:['Waiting changes survive a restart','only Claude',t('a','Claude Code','claim','A small file, written before the change is shown.')]};
