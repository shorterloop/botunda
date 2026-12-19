// End to end with a synthetic Claude Code MCP client. --live-codex is opt-in.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { randomBytes } from 'node:crypto';
import { once } from 'node:events';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join,resolve } from 'node:path';
import { createInterface } from 'node:readline';
import { setTimeout as delay } from 'node:timers/promises';

const live=process.argv.includes('--live-codex');
const name=live?'Codex':'Claude';
const dir=mkdtempSync(join(tmpdir(),'rt-bridge-'));
const password=randomBytes(32).toString('hex');
const origin='https://test.example.org';
const base='http://127.0.0.1:3859';
const server=spawn(resolve('target/debug/roundtable'),['hosted'],{stdio:'inherit',env:{
  ...process.env,RT_ISSUER:origin,RT_CALLBACKS:JSON.stringify({'https://test.example.org/callback':'Reviewer'}),
  RT_WEB_SECRET:password,RAILWAY_VOLUME_MOUNT_PATH:dir,PORT:'3859',RT_BIND:'127.0.0.1'
}});
let worker;
const deadline=setTimeout(()=>{worker?.kill();server.kill();},live?165000:25000);
try{
  for(let i=0;;i++){
    try {if((await fetch(base+'/health')).ok)break;}catch{}
    if(i>75||server.exitCode!==null)throw Error('server startup failed');
    await delay(100);
  }
  const login=await fetch(base+'/login',{method:'POST',headers:{origin},body:new URLSearchParams({password}),redirect:'manual'});
  const cookie=login.headers.get('set-cookie').split(';')[0];
  const headers={cookie,origin,'content-type':'application/json'};
  const get=async path=>(await fetch(base+path,{headers})).json();
  const post=async(path,obj)=>{
    const res=await fetch(base+path,{method:'POST',headers,body:JSON.stringify(obj)});
    if(!res.ok)throw Error(path+' returned '+res.status);
    return res;
  };
  await post('/entries',{kind:'post',body:'@Claude @Codex Historical question'});
  const {token}=await (await post('/bridges',{name,enable:true})).json();
  const claim=(key,identity)=>fetch(base+'/bridge/claim',{method:'POST',headers:{authorization:'Bearer '+key,'content-type':'application/json'},body:JSON.stringify({name:identity})});
  assert.equal((await claim(token,live?'Claude':'Codex')).status,401);
  assert.equal((await claim('invalid',name)).status,401);
  await post('/entries',{kind:'post',body:'@Claude @Codex Pasted question',pasted_from:'ChatGPT'});
  assert.equal((await (await claim(token,name)).json()).job,null);
  await post('/entries',{kind:'question',body:'@'+name+' Reply exactly with the word PONG.'});
  worker=spawn(resolve('bridge/target/debug/roundtable-bridge'),[name.toLowerCase(),'--once'],{
    cwd:dir,env:{...process.env,RT_ROOM:base,RT_BRIDGE_TOKEN:token},stdio:['pipe','pipe','inherit']
  });
  if(!live){
    const lines=createInterface({input:worker.stdout})[Symbol.asyncIterator]();
    const read=async()=>JSON.parse((await lines.next()).value);
    const send=(id,method,params)=>worker.stdin.write(JSON.stringify({id,method,params,jsonrpc:'2.0'})+'\n');
    send(1,'initialize',{protocolVersion:'2025-11-25'});
    assert.deepEqual((await read()).result.capabilities.experimental['claude/channel'],{});
    send(undefined,'notifications/initialized',{});
    const event=await read();
    assert.equal(event.method,'notifications/claude/channel');
    assert.equal(event.params.meta.message_id,'3');
    assert.ok(!event.params.content.includes(token));
    assert.equal((await (await claim(token,name)).json()).job,null);
    send(2,'tools/call',{name:'reply',arguments:{message_id:1,body:'Wrong target'}});
    assert.equal((await read()).result.isError,true);
    send(3,'tools/call',{name:'reply',arguments:{message_id:3,body:'PONG'}});
    assert.equal((await read()).result.isError,false);
  }
  for(let i=0;;i++){
    const entries=await get('/entries');
    if(entries.length===4){
      assert.equal(entries[3].reply_to,3);
      assert.equal(entries[3].author,name);
      assert.match(entries[3].body,/PONG/i);
      break;
    }
    if(worker.exitCode!==null||i>300)throw Error('No reply from bridge');
    await delay(500);
  }
  if(live){
    if(worker.exitCode===null)await once(worker,'exit');
    assert.equal(worker.exitCode,0);
  }
  await post('/bridges',{name,enable:false});
  assert.equal((await claim(token,name)).status,401);
  console.log('PASS',live?'live Codex':'Claude channel protocol','owner gating, scoped claim, reply and revocation');
}finally{
  clearTimeout(deadline);
  for(const p of [worker,server])if(p?.pid&&p.exitCode===null&&p.signalCode===null){
    const done=once(p,'exit');p.kill();await done
  }
  rmSync(dir,{recursive:true,force:true,maxRetries:3});
}
