#!/usr/bin/env node
// Regression tests of the simulated coordinator. Needs Node only:  node prototype/regression.cjs [folder of the parts]
// They test the rules of the design as the prototype has them. No code of NyX is tested.
const fs=require('fs'),path=require('path'),vm=require('vm'),assert=require('assert');
const dir=process.argv[2]||path.join(__dirname,'live');
const src=['sim.js','memory.js','script.js'].map(f=>fs.readFileSync(path.join(dir,f),'utf8')).join('\n');
function world(){const c=vm.createContext({console,setTimeout:()=>0,clearTimeout(){}});
  vm.runInContext(`const ui={};let draw=()=>{};${src}`,c);c.$=x=>vm.runInContext(x,c);return c}
// a Council with a chain of decisions d1 <- d2 <- d3, one apart (d9), and tasks on them; all signed and approved
const SETUP=`J='T';EV=[];emit('created',{title:'First',mode:'Build',phase:'talk'});SEATS.forEach(seat=>emit('seat',{seat}));
  var agree=(row,who=SEATS)=>who.forEach(seat=>emit('stand',{seat,row,say:'agree'}));
  [['d1',[]],['d2',['d1']],['d3',['d2']],['d9',[]]].forEach(([id,dep])=>{emit('row',{id,title:id,text:'text of '+id,dep});agree(id)});
  [['t1',['d1'],[],'a','src/a'],['t3',['d3'],[],'b','src/b'],['t4',[],['t3'],'b','src/c'],['t9',['d9'],[],'a','docs']].forEach(([id,of,needs,owner,area])=>emit('task',{id,title:id,of,needs,owner,area,state:'ready'}));
  emit('checks',{list:['cargo test']});
  var ok=()=>{const p=planRev(S0());emit('approve',{id:p.id,parts:p.parts,phase:'build'})};ok();
  var A=()=>approval(S0()),H=()=>S0().tasks.filter(t=>held(t,S0())).map(t=>t.id).join(),W=id=>word(S0().rows.find(r=>r.id==id))[0],R=id=>S0().rows.find(r=>r.id==id)`;
const tests=[],test=(issue,name,f)=>tests.push([issue,name,f]);
const on=(f)=>{const w=world();w.$(SETUP);return f(x=>w.$(x))};
const eq=(a,b)=>assert.deepStrictEqual(JSON.parse(JSON.stringify(a??null)),b);

test(0,'the plan of the test is approved and nothing is held',$=>{eq($('A().state'),'valid');eq($('H()'),'')});
test(1,'a new objective ends the approval of every part',$=>{$("emit('objective',{text:'Second'})");eq($('A().state'),'stale');eq($("Object.keys(A().p.parts).filter(k=>k!='target'&&!A().changed.includes(k))"),[]);eq($('H()'),'t1,t3,t4,t9')});
test(1,'an old approval does not come back with the old words of the objective',$=>{$("emit('objective',{text:'Second'});emit('objective',{text:'First'})");eq($('A().state'),'stale')});
test(1,'who signed stays, and has to confirm; then the person approves again',$=>{$("emit('objective',{text:'Second'})");eq($("[W('d1'),R('d1').stance.a.say,settled(R('d1'))]"),['part','agree',false]);eq($("approve()"),'open');$("['d1','d2','d3','d9'].forEach(r=>agree(r))");eq($("[settled(R('d1')),A().state]"),[true,'stale']);$('ok()');eq($("[A().state,H()]"),['valid',''])});
test(1,'what the person decided only the person confirms',$=>{$("emit('rule',{row:'d9'});ok();emit('objective',{text:'Second'});agree('d9')");eq($("settled(R('d9'))"),false);$("emit('rule',{row:'d9'})");eq($("settled(R('d9'))"),true)});
test(1,'a sealed proposal for the old objective is not revealed as one for the new',$=>{$("emit('sealed',{seat:'a'});emit('objective',{text:'Second'})");eq($('S0().sealed'),{})});
test(2,'a new wording reaches what rests on it, at any depth, and nothing else',$=>{$("emit('reword',{row:'d1',text:'other',by:'a'});agree('d1')");eq($("['d1','d2','d3','d9'].map(d=>settled(R(d)))"),[true,false,false,true]);eq($("A().changed.sort()"),['d1','d2','d3','t1','t3','t4']);eq($('H()'),'t1,t3,t4')});
test(2,'reopening holds tasks at any depth, and the same words again let them go',$=>{$("emit('reopen',{row:'d1',why:'x'})");eq($('H()'),'t1,t3,t4');eq($('A().waits.sort()'),['d1','d2','d3','t1','t3','t4']);eq($('A().changed'),[]);$("agree('d1')");eq($("[H(),A().state]"),['','valid'])});
test(2,'a shaken decision holds them as well',$=>{$("emit('shaken',{row:'d2',why:'test failed'})");eq($('H()'),'t3,t4')});
test(2,'a held task neither starts nor ends, another one does',$=>{$("emit('reopen',{row:'d1',why:'x'});emit('task',{id:'t3',state:'works'});emit('task',{id:'t9',state:'works'})");eq($("S0().tasks.map(t=>t.state)"),['ready','ready','ready','works'])});
test(2,'a done task whose ground changed is not joined',$=>{$("SEATS.length;['t1','t3','t4','t9'].forEach(id=>emit('task',{id,state:'done',commits:1}))");eq($('mayJoin(S0())'),'');$("emit('reword',{row:'d2',text:'other',by:'a'});agree('d2');agree('d3')");eq($("[again(S0().tasks[1],S0()),again(S0().tasks[3],S0()),mayJoin(S0())!='']"),[true,false,true])});
test(2,'a circle does not hang',$=>{$("emit('row',{id:'x',title:'x',text:'x',dep:['y']});emit('row',{id:'y',title:'y',text:'y',dep:['x']})");eq($("typeof planRev(S0()).id"),'string')});
test(3,'one yes and one abstention are not agreement',$=>{$("emit('reword',{row:'d9',text:'n',by:'a'});agree('d9',['a']);emit('stand',{seat:'b',row:'d9',say:'abstain'})");eq($("[W('d9'),settled(R('d9')),approve()]"),['part',false,'open'])});
test(3,'two abstentions are open; with a decision of the person it is theirs, not agreed',$=>{$("emit('reword',{row:'d9',text:'n',by:'a'});SEATS.forEach(seat=>emit('stand',{seat,row:'d9',say:'abstain'}))");eq($("W('d9')"),'open');$("emit('rule',{row:'d9'})");eq($("W('d9')"),'me');$("agree('d9',['a'])");eq($("W('d9')"),'me')});
test(3,'an abstention does not close a reopened point',$=>{$("emit('reopen',{row:'d9',why:'x'});agree('d9',['a']);emit('stand',{seat:'b',row:'d9',say:'abstain'})");eq($("settled(R('d9'))"),false)});
const SECRET=`emit('note',{id:'w1',to:'b',text:'SECRET whisper'});emit('sealed',{seat:'b'});emit('evidence',{id:'e1',by:'b',private:true,title:'SECRET file',rows:[]});emit('evidence',{id:'e2',by:'a',title:'shared',rows:[]});`;
test(4,'known by its own word only: no whisper, no sealed answer, no private evidence',$=>{$(SECRET);assert($("JSON.stringify(visibleTo(S0(),'b'))").includes('SECRET'));$("emit('sure',{seat:'b',sure:'typed'})");const v=$("visibleTo(S0(),'b')");assert(!JSON.stringify(v).includes('SECRET'));eq(v.sealed,[]);eq(v.evidence.map(e=>e.id),['e2']);assert(v.rows.length==4)});
test(4,'the other seat and a seat that does not exist see none of it',$=>{$(SECRET);for(const x of ['a','z'])assert(!$(`JSON.stringify(visibleTo(S0(),'${x}'))`).includes('SECRET'))});
test(4,'its signature waits for the person, and is not counted before',$=>{$("emit('reword',{row:'d9',text:'n',by:'a'});agree('d9',['a']);emit('sure',{seat:'b',sure:'typed'});agree('d9',['b'])");eq($("[settled(R('d9')),S0().unsure.length]"),[false,1]);$("vouch(S0().unsure[0].id,true)");eq($("[settled(R('d9')),S0().unsure.length]"),[true,0])});
test(4,'a private word is not sent to who is not known',$=>{$("emit('sure',{seat:'b',sure:'typed'});ui.br='main';ui.to='b';send('hello','b')");eq($('S0().notes.length'),0)});
test(5,'the target moved in no file of the plan: the approval holds, and it is joined again',$=>{$("['t1','t3','t4','t9'].forEach(id=>emit('task',{id,state:'done',commits:1}));emit('joined');emit('phase',{to:'result'})");eq($('mayLand(S0())'),'');$("emit('moved',{tip:'aaaa',files:['README.md']})");eq($("[A().state,mayLand(S0())!='']"),['valid',true]);$("emit('joined')");eq($('mayLand(S0())'),'')});
test(5,'moved in files of a task: that task and what needs it, no other',$=>{$("emit('moved',{tip:'aaaa',files:['src/b/x.rs']})");eq($('A().changed.sort()'),['t3','t4']);eq($('H()'),'t3,t4')});
test(5,'rewritten: nothing of the approval holds',$=>{$("emit('moved',{tip:'aaaa',rewritten:true})");eq($('H()'),'t1,t3,t4,t9');assert($("A().changed.includes('target')&&A().changed.includes('checks')"))});
test(5,'another branch to land on: building goes on, joining and landing do not',$=>{$("emit('target',{name:'release',contains:true})");eq($('A().changed'),['target']);eq($('H()'),'');$("['t1','t3','t4','t9'].forEach(id=>emit('task',{id,state:'done',commits:1}))");assert($('mayJoin(S0())')!='')});
test(5,'another branch that does not have the base: all of it',$=>{$("emit('target',{name:'old',contains:false})");eq($('H()'),'t1,t3,t4,t9')});
test(6,'a commit has the approved contents only; staged and unstaged work stays',$=>{const r=$("commitOnly({parent:'p',head:{a:'1',b:'1',c:'1',d:'1'},index:{a:'1',b:'staged',c:'1',d:'1',n:'new'},work:{a:'3',b:'staged',c:'dirty',n:'new',u:'untracked'}},{parent:'p',files:{a:'2',d:null}})");eq(r.commit,{a:'2',b:'1',c:'1'});eq(r.tree.index,{a:'2',b:'staged',c:'1',n:'new'});eq(r.tree.work,{a:'3',b:'staged',c:'dirty',n:'new',u:'untracked'})});
test(6,'other contents staged in the same file stay staged',$=>{const r=$("commitOnly({parent:'p',head:{a:'1'},index:{a:'mine'},work:{a:'mine'}},{parent:'p',files:{a:'2'}})");eq(r.commit,{a:'2'});eq(r.tree.index,{a:'mine'})});
test(6,'nothing is committed on another parent than the approved one',$=>eq($("commitOnly({parent:'q',head:{},index:{},work:{}},{parent:'p',files:{a:'2'}}).refused"),'parent_moved'));
test(6,'off unless it was turned on for this Council',$=>eq($('S0().commits'),false));
const BOX=(n,need)=>`Array.from({length:${n}},(_,i)=>({id:'${need[0]}'+(i+1),need:'${need}',state:'available'}))`;
test(7,'30 open questions do not keep a later item away',$=>{$(`var box={items:[...${BOX(30,'answer')},...${BOX(5,'read')}]},p=inbox(box),seen=[],n=0;while(p.page&&n++<20){seen.push(...p.items.map(i=>i.id));p=inbox(box,p.page)}`);eq($('[seen.length,new Set(seen).size,p.due,p.page,p.still.length]'),[35,35,30,null,12]);$("box.items.push({id:'late',need:'answer',state:'available'});p=inbox(box)");eq($('p.items.map(i=>i.id)'),['late'])});
test(7,'each page has room for what only has to be read',$=>{$(`var box={items:[...${BOX(30,'sign')},...${BOX(5,'read')}]},p=inbox(box)`);eq($("[p.items.length,p.items.filter(i=>i.need=='read').length]"),[12,3])});
test(7,'without an ack the same page comes again, and nothing is lost',$=>{$(`var box={items:${BOX(20,'answer')}},p=inbox(box),q=inbox(box,'pg_other')`);eq($('[p.page==q.page,p.items.length==q.items.length,q.more]'),[true,true,8])});
const D='decision';
test(D,'memory needs the project and the company, each by itself is not enough',$=>{eq($("[{},{project:true},{anthropic:true},{project:true,openai:true},{project:true,anthropic:true}].map(g=>mayRecall(g,'a'))"),[false,false,false,false,true]);eq($("mayRecall({project:true,anthropic:true},'a',{phase:'alone',seats:{}})"),false)});
test(D,'waking needs consent and ends at its limit',$=>{eq($('mayWake(S0())'),true);$("emit('wake',{limit:1});emit('rung',{seat:'a'})");eq($('mayWake(S0())'),false);$("emit('wake',{limit:5,ok:false})");eq($('mayWake(S0())'),false)});
test(D,'at the limit the news waits, and is not lost',$=>{$("ui.news=null;emit('wake',{limit:0});var ran=0;bell(['a'],()=>ran++)");eq($('[ran,ui.news.length]'),[0,1])});

const W='2.1 wake';
test(W,'one limit for the whole Council, in every branch',$=>{$("emit('wake',{limit:1});emit('fork',{id:'f1',at:EV.length});var n=0;bell(['a'],()=>n++,'main');bell(['b'],()=>n++,'f1')");eq($("[n,S0('f1').wake.used,S0().wake.used,ui.news.length]"),[1,1,1,1])});
test(W,'requests from three branches at once get what is left, in the order they came',$=>{$("ui.news=null;emit('wake',{limit:2});emit('fork',{id:'f1',at:EV.length});emit('fork',{id:'f2',at:EV.length});var got=[];bell(['a'],()=>got.push('f2'),'f2');bell(['a','b'],()=>got.push('main'),'main');bell(['b'],()=>got.push('f1'),'f1');bell(['a'],()=>got.push('late'),'main')");eq($("[got,ui.news.map(n=>n.br),S0('f2').wake.used]"),[['f2','f1'],['main','main'],2])});
test(W,'consent taken back in one branch ends waking in all, also in one made from the past',$=>{$("var past=EV.length-3;emit('fork',{id:'f1',at:EV.length});emit('wake',{ok:false},'f1');emit('fork',{id:'old',at:past});var n=0;['main','f1','old'].forEach(b=>bell(['b'],()=>n++,b))");eq($("[n,mayWake(S0('old')),ui.news.length]"),[0,false,3]);$("emit('wake',{ok:true});bell(['b'],()=>n++,'old')");eq($('n'),1)});
test(W,'a paused Council wakes nobody in any branch, and does again when it goes on',$=>{$("emit('fork',{id:'f1',at:EV.length});emit('paused');var n=0;bell(['a'],()=>n++,'f1');bell(['a'],()=>n++,'main')");eq($("[n,S0('f1').paused,S0('f1').wake.used]"),[0,true,0]);$("emit('resumed',{},'f1');bell(['a'],()=>n++,'main')");eq($('[n,S0().paused]'),[1,false])});
test(W,'looking at the past shows the consent of then and changes nothing',$=>{$("var at=EV.length;emit('wake',{ok:false});var len=EV.length,then=fold(EV,'main',at).wake.ok");eq($("[then,S0().wake.ok,EV.length==len]"),[true,false,true])});
test(W,'a used wake changes no approval',$=>{$("var n=0;bell(['a','b'],()=>n++)");eq($("[n,S0().wake.used,A().state,A().changed]"),[1,2,'valid',[]])});
test(W,'a changed limit: no new task starts and nothing is joined, what runs goes on; approved again it starts',$=>{$("emit('task',{id:'t9',state:'works'});emit('wake',{limit:40});emit('task',{id:'t1',state:'works'});emit('task',{id:'t9',state:'done',commits:1})");eq($("[A().state,A().changed,H(),S0().tasks.map(t=>t.state)]"),['stale',['scope'],'',['ready','ready','ready','done']]);$("['t1','t3','t4'].forEach(id=>emit('task',{id,state:'done',commits:1}))");assert($('mayJoin(S0())')!='');eq($("S0().tasks[0].state"),'ready');$("ok();emit('task',{id:'t1',state:'works'})");eq($("[A().state,S0().tasks[0].state]"),['valid','works'])});
test(W,'consent is part of the scope too, and a limit in a branch counts for all',$=>{$("emit('fork',{id:'f1',at:EV.length});emit('wake',{limit:5},'f1')");eq($("[A().changed,S0().wake.limit]"),[['scope'],5]);$("ok();emit('wake',{ok:false})");eq($('A().changed'),['scope'])});

test('build','index.html is built from these parts',()=>{const h=fs.readFileSync(path.join(__dirname,'index.html'),'utf8');for(const f of ['sim.js','memory.js','script.js','app.js'])assert(h.includes(fs.readFileSync(path.join(dir,f),'utf8')),f+' is newer: run build.py')});

let bad=0;for(const [i,n,f] of tests){let e;try{on(f)}catch(x){e=x}if(e)bad++;console.log(`${e?'FAIL':'ok  '} ${String(i).padEnd(8)} ${n}${e?'\n       '+String(e.message).split('\n').slice(0,8).join(' ').slice(0,260):''}`)}
console.log(`\n${tests.length-bad} of ${tests.length} passed`);process.exit(bad?1:0);
