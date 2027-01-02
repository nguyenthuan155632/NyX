// Run with node check-council-v2.cjs in this folder.
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const file = path.join(__dirname,'live/sim.js');
const results = vm.runInNewContext(fs.readFileSync(file,'utf8') + `
(() => {
  function fixture() {
    const state=fresh();
    let n=0;
    const emit=(k,d)=>put(state,{k,d,n:++n,t:n,br:'main'});
    emit('created',{title:'Example',mode:'Build'});
    for (const [id,dep] of [['A',[]],['B',['A']],['C',['B']],['D',[]]]) {
      emit('row',{id,dep,text:id});
      emit('rule',{row:id});
    }
    for (const id of ['C','D']) emit('task',{id:'T'+id,of:[id],owner:'a',state:'running'});
    emit('approve',planRev(state));
    return {state,emit};
  }
  const results=[];
  function check(label,expected,actual) {results.push({label,expected,actual});}
  const f=fixture();
  check('Unchanged plan','valid',approval(f.state).state);
  // Synthetic state change, independent of whether the UI exposes this action.
  f.state.objective++;
  check('New objective invalidates approval','stale',approval(f.state).state);
  const g=fixture();
  g.emit('reword',{row:'A',text:'updated A',by:'a'});
  check('Direct dependency B is stale',true,approval(g.state).stale.includes('B'));
  check('A -> B -> C holds task C',true,held(g.state.tasks[0],g.state));
  check('Unrelated task D continues',false,held(g.state.tasks[1],g.state));
  const s=fresh();
  put(s,{k:'row',n:1,d:{id:'r',text:'Shared decision'}});
  for(const [seat,say] of [['a','agree'],['b','abstain']])
    put(s,{k:'stand',n:s.at+1,d:{row:'r',seat,say}});
  check('Abstention is not unanimous agreement',false,word(s.rows[0],s)[0]==='agree');
  return results;
})()`, {}, {timeout:1000});
for (const {label,expected,actual} of results) {
  const pass=expected===actual;
  console.log(pass?'PASS':'FAIL',label,'expected',expected,'got',actual);
  if (!pass) process.exitCode=1;
}
