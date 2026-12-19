import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { randomBytes,createHash } from 'node:crypto';
import { once } from 'node:events';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join,resolve } from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';

const dir=mkdtempSync(join(tmpdir(),'rt-hosted-'));
const password=randomBytes(32).toString('hex');
const origin='https://test.example.org';
const callback='https://client.example.org/callback';
const base='http://127.0.0.1:3858';
const child=spawn(resolve('target/debug/roundtable'),['hosted'],{stdio:'inherit',env:{
  ...process.env,RT_CLAUDE_TASK_ID:'trig_synthetic',RT_CLAUDE_TRIGGER_TOKEN:randomBytes(32).toString('hex'),RT_ISSUER:origin,RT_CALLBACKS:JSON.stringify({[callback]:'Reviewer'}),
  RT_WEB_SECRET:password,RAILWAY_VOLUME_MOUNT_PATH:dir,PORT:'3858',RT_BIND:'127.0.0.1'
}});
const request=(path,options={})=>fetch(base+path,{redirect:'manual',...options});
const login=value=>request('/login',{method:'POST',headers:{origin},body:new URLSearchParams({password:value})});
try{
  for(let i=0;;i++){
    try {if((await request('/health')).ok)break;}catch{}
    if(i>75||child.exitCode!==null)throw Error('server startup failed');
    await delay(100);
  }
  const loginPage=await (await request('/')).text();
  assert.match(loginPage,/Room password/);
  const scripts=[...loginPage.matchAll(/(?:src|href)="(\/ui\/[a-f0-9]{16}\/app\.(?:js|css))"/g)];
  assert.equal(scripts.length,2);
  for(const [,path] of scripts){
    const uncompressed=await request(path,{headers:{'accept-encoding':'identity'}});
    const compressed=await request(path,{headers:{'accept-encoding':'gzip'}});
    assert.equal(uncompressed.status,200);
    assert.equal(uncompressed.headers.get('content-encoding'),null);
    assert.equal(compressed.headers.get('content-encoding'),'gzip');
    assert.match(compressed.headers.get('cache-control'),/immutable/);
    const plain=await uncompressed.text();
    assert.ok(plain.length>1000);
    assert.ok(plain===await compressed.text());
  }
  assert.equal((await request('/ui/figtree.woff2')).headers.get('content-type'),'font/woff2');
  assert.match(await (await request('/ui/licenses')).text(),/Figtree/);
  for(const path of ['/entries','/export','/handoff','/connections','/managed','/discussion']){
    assert.equal((await request(path)).status,401);
  }
  for(const path of ['/pair','/revoke','/entries']){
    assert.equal((await request(path,{method:'POST',headers:{origin}})).status,401);
  }
  assert.equal((await login('wrong')).status,401);
  const auth=await login(password);
  assert.equal(auth.status,303);
  const setCookie=auth.headers.get('set-cookie');
  if(!['Secure','HttpOnly','SameSite=Strict','__Host-rt='].every(s=>setCookie.includes(s)))throw Error('unsafe cookie');
  const cookie=setCookie.split(';')[0];
  const headers={cookie,origin,'content-type':'application/json'};
  const approval='/authorize-session?'+new URLSearchParams({response_type:'code',client_id:createHash('sha256').update(callback).digest('base64url'),redirect_uri:callback,code_challenge_method:'S256',code_challenge:randomBytes(32).toString('base64url')});
  const allow={method:'POST',headers:{cookie,origin},body:new URLSearchParams({allow:'Reviewer'})};
  assert.equal((await request(approval,{...allow,headers:{origin}})).status,401);
  assert.equal((await request(approval,{...allow,headers:{cookie,origin:'https://elsewhere.example'}})).status,403);
  const approved=await request(approval,allow);
  assert.equal(approved.status,303);
  assert(approved.headers.get('location').startsWith(callback+'?code='));
  const cloud={method:'POST',headers,body:JSON.stringify({enable:'Claude',task:'trig_synthetic'})};
  assert.equal((await request('/managed',{...cloud,headers:{...headers,origin:'https://elsewhere.example'}})).status,403);
  assert.equal((await request('/managed',cloud)).status,200);
  assert.equal((await request('/managed',cloud)).status,409);
  assert.deepEqual(await (await request('/managed',{headers})).json(),{task:'trig_synthetic',enabled:true,remaining:6,last:'ready'});
  assert.equal((await request('/bridge/cloud/answer',{method:'POST',headers,body:JSON.stringify({body:'fake'})})).status,401);
  assert.equal((await request('/bridges',{method:'POST',headers,body:JSON.stringify({name:'Claude',enable:false})})).status,200);
  assert.equal((await (await request('/managed',{headers})).json()).enabled,false);
  assert.deepEqual(await (await request('/entries',{headers})).json(),[]);
  const post={method:'POST',headers,body:JSON.stringify({kind:'post',body:'Test message'})};
  assert.equal((await request('/entries',{...post,headers:{...headers,origin:'https://other.example.org'}})).status,403);
  assert.equal((await request('/entries',post)).status,201);
  assert.equal((await request('/pair',{method:'POST',headers,body:JSON.stringify({callback})})).status,200);
  assert.equal((await request('/mcp',{headers})).status,401);
  const send=(path,payload)=>request(path,{method:'POST',headers,body:JSON.stringify(payload)});
  const keys={};
  for(const name of ['Codex','Claude'])keys[name]=(await (await send('/bridges',{name,enable:true})).json()).token;
  const worker=(name,path,fields={})=>request('/bridge/'+path,{method:'POST',headers:{authorization:'Bearer '+keys[name],'content-type':'application/json'},body:JSON.stringify({name,...fields})});
  const question={kind:'question',mode:'review',body:'@Claude @Codex test'};
  assert.equal((await send('/entries',question)).status,201);
  for(const name of ['Codex','Claude']){
    const {job}=await (await worker(name,'claim')).json();
    assert.match(job.instructions,/review round 1\/2/);
    assert.equal((await worker(name,'answer',{lease:job.lease,body:'[challenge] test objection'})).status,200);
  }
  const state=await (await request('/discussion',{headers})).json();
  assert.equal(state.round,2);
  assert.equal(state.challenges.length,2);
  const {job}=await (await worker('Claude','claim')).json();
  assert.equal(job.question.body,question.body);
  assert.equal(job.quoted_context.filter(c=>c.body.includes('objection')).length,2);
  assert.equal((await request('/discussion',{method:'POST',headers:{...headers,origin:'https://other.example.org'},body:JSON.stringify(state.root)})).status,403);
  assert.equal((await send('/discussion',state.root)).status,204);
  assert.equal((await worker('Claude','answer',{lease:job.lease,body:'late'})).status,409);
  assert.equal((await (await worker('Codex','claim')).json()).job,null);
  assert.equal((await request('/logout',{method:'POST',headers})).status,303);
  assert.equal((await request('/entries',{headers})).status,401);
  console.log('PASS hosted sign-in, owner controls, origin checks, MCP isolation and logout');
}finally{
  if(child.exitCode===null){const done=once(child,'exit');child.kill();await done}
  rmSync(dir,{recursive:true,force:true,maxRetries:3});
}
