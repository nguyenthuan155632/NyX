// Run in this folder with Node. Use the supplied V2.1 test harness and fixtures.
const fs=require('node:fs'),path=require('node:path'),vm=require('node:vm');
const dir=__dirname;
const h=fs.readFileSync(path.join(dir,'regression.cjs'),'utf8').split("test(0,")[0];
const run=vm.runInNewContext(h+'\non',{require,console,process:{argv:[]},__dirname:dir});
function check(label,code,expected){
  const got=run($=>$(code)),ok=JSON.stringify(got)===JSON.stringify(expected);
  console.log(ok?'PASS':'FAIL',label,got,'expected',expected);
  if(!ok)process.exitCode=1;
}
check('One wake total across branches',`
  emit('wake',{limit:1}); emit('fork',{id:'f1',at:EV.length});
  var calls=0; bell(['a'],()=>calls++,'main'); bell(['b'],()=>calls++,'f1'); calls`,1);
check('Budget change requires renewed approval before starting a task',`
  emit('wake',{limit:40});emit('task',{id:'t1',state:'works'});
  [A().state,S0().tasks.find(t=>t.id=='t1').state]`,['stale','ready']);
check('Revoking wake consent also affects existing branch',`
  emit('fork',{id:'f1',at:EV.length}); emit('wake',{ok:false});
  var calls=0; bell(['b'],()=>calls++,'f1');calls`,0);
