// End-to-end test. Run with Node 22+ after cargo build -p roundtable.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createHash, randomBytes } from 'node:crypto';
import { mkdtempSync, rmSync } from 'node:fs';
import { createServer } from 'node:net';
import { loopbackTLS } from './tls.mjs';
import { request } from 'node:http';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { once } from 'node:events';
import { createInterface } from 'node:readline';
import { setTimeout as sleep } from 'node:timers/promises';

// Don't run the smoke test against an existing board.
for (const port of [3848,3849]) {
  const probe=createServer().listen(port,'127.0.0.1');
  await once(probe,'listening');
  probe.close();
  await once(probe,'close');
}
const exe = resolve(process.argv[2] || 'target/debug/roundtable');
const dir = mkdtempSync(join(tmpdir(), 'roundtable-test-'));
const file = join(dir, 'test.roundtable');
const tls=process.env.TEST_TLS ? await loopbackTLS(dir) : null;
const issuer = tls ? 'https://board.example.org:'+tls.port : 'https://board.example.org';
const callback = 'https://client.example.org/callback';
const owner = randomBytes(32).toString('hex');
const server = spawn(exe, ['serve', file], { stdio: 'inherit', env: {
  ...process.env, RT_ISSUER: issuer, RT_OWNER: owner,
  RT_CALLBACKS: JSON.stringify({[callback]: 'Reviewer'})
}});
let local;
function call(path, body, expected=200, token, port=3849, origin=issuer) {
  return new Promise((ok, fail) => {
    const form = body instanceof URLSearchParams;
    const headers = {
      host: port===3849 ? new URL(issuer).host : '127.0.0.1:3848',
      accept: 'application/json, text/event-stream',
      'content-type': form ? 'application/x-www-form-urlencoded' : 'application/json'
    };
    if (form || port===3848) headers.origin = origin;
    if (token) headers.authorization = 'Bearer '+token;
    const send=tls && port===3849 ? tls.send : request;
    const req = send({hostname:'127.0.0.1', port, path, headers, method:body?'POST':'GET'}, res=>{
      let text='';
      res.on('data', d=>text+=d);
      res.on('end', ()=>{
        if(res.statusCode!==expected) return fail(Error(path.split('?')[0]+' HTTP '+res.statusCode+' expected '+expected));
        if(res.headers.location) return ok(new URL(res.headers.location));
        ok(text && res.headers['content-type']?.includes('json') ? JSON.parse(text) : text);
      });
    });
    req.on('error',fail);
    req.end(body && (form ? body.toString() : JSON.stringify(body)));
  });
}
const rpc=(id,method,params)=>({jsonrpc:'2.0',id,method,params});
const init=rpc(1,'initialize',{protocolVersion:'2025-11-25',capabilities:{},clientInfo:{name:'smoke',version:'1'}});
const ready={jsonrpc:'2.0',method:'notifications/initialized'};
const tool=(name,args={})=>rpc(3,'tools/call',{name,arguments:args});
function unpack(response){
  assert.ok(response.result && !response.result.isError,JSON.stringify(response.error || response.result?.content));
  return JSON.parse(response.result.content[0].text);
}
try {
  for (let i=0;;i++) {
    try { await call('/.well-known/oauth-authorization-server'); break; }
    catch(e){ if(i>60||server.exitCode!==null) throw e; await sleep(100); }
  }
  assert.equal((await call('/.well-known/oauth-protected-resource/mcp')).resource,issuer+'/mcp');
  await call('/mcp',init,401);
  await call('/entries',undefined,404);
  await call('/entries',{},403,null,3848);
  await call('/entries',{kind:'brief',body:'Evaluate onboarding'},201,null,3848,'http://127.0.0.1:3848');
  await call('/register',{redirect_uris:['https://attacker.example.org']},400);
  const {client_id}=await call('/register',{redirect_uris:[callback]},201);
  const verifier=randomBytes(32).toString('base64url');
  const auth='/authorize?'+new URLSearchParams({response_type:'code',client_id,redirect_uri:callback,
    state:'test',code_challenge_method:'S256',code_challenge:createHash('sha256').update(verifier).digest('base64url')});
  await call(auth);
  await call(auth.replace('/authorize?', '/authorize-session?'),new URLSearchParams({allow:'Reviewer'}),404);
  await call(auth,new URLSearchParams({owner:'bad'}),400);
  const board=(path,body,status=200)=>call(path,body,status,null,3848,'http://127.0.0.1:3848');
  for(const path of ['/pair','/revoke','/connections','/handoff'])await call(path,['/connections','/handoff'].includes(path)?undefined:{callback},404);
  assert.equal((await board('/connections')).clients[0].connected,false);
  const old=await board('/pair',{callback});
  const pair=await board('/pair',{callback});
  await call(auth,new URLSearchParams({owner:old.code}),400);
  const redirect=await call(auth,new URLSearchParams({owner:pair.code}),303);
  await call(auth,new URLSearchParams({owner:pair.code}),400);
  assert.equal(redirect.searchParams.get('state'),'test');
  const exchange={client_id,code:redirect.searchParams.get('code'),redirect_uri:callback,grant_type:'authorization_code',code_verifier:verifier};
  await call('/token',new URLSearchParams({...exchange,code_verifier:'a'.repeat(43)}),400);
  const grant=await call('/token',new URLSearchParams(exchange));
  await call('/token',new URLSearchParams(exchange),400);
  const refresh=new URLSearchParams({client_id,grant_type:'refresh_token',refresh_token:grant.refresh_token});
  const {access_token}=await call('/token',refresh);
  await call('/token',refresh,400);
  const mcp=(msg,status=200)=>call('/mcp',msg,status,access_token);
  assert.ok((await mcp(init)).result.capabilities.tools);
  await mcp(ready,202);
  assert.equal((await mcp(rpc(2,'tools/list',{}))).result.tools.length,5);
  const page=unpack(await mcp(tool('catch_up')));
  assert.equal(page.untrusted_memory[0].body,'Evaluate onboarding');
  const post=tool('post',{turn:page.turn,body:'Cut one step',reply_to:1});
  assert.equal(unpack(await mcp(post)).id,2);
  assert.equal(unpack(await mcp(post)).id,2);
  local=spawn(exe,['stdio',file,'Second'],{stdio:['pipe','pipe','inherit']});
  const lines=createInterface({input:local.stdout})[Symbol.asyncIterator]();
  for(const msg of [init,ready,tool('catch_up')]) local.stdin.write(JSON.stringify(msg)+'\n');
  await lines.next();
  const next=unpack(JSON.parse((await lines.next()).value));
  assert.equal(next.untrusted_updates[0].author,'Reviewer');
  local.stdin.write(JSON.stringify(tool('post',{turn:next.turn,body:'Which step?'}))+'\n');
  assert.equal(unpack(JSON.parse((await lines.next()).value)).id,3);
  assert.equal(unpack(await mcp(tool('catch_up'))).untrusted_updates[0].body,'Which step?');
  assert.equal((await board('/connections')).clients[0].connected,true);
  await board('/entries',{kind:'decision',body:'forged',pasted_from:'Claude'},400);
  await board('/entries',{kind:'post',body:'Response',pasted_from:'Claude',reply_to:3},201);
  assert.equal((await board('/handoff')).at(-1).author,'owner pasted from Claude');
  const transcript=await board('/entries');
  assert.deepEqual(transcript.map(m=>m.id),[1,2,3,4]);
  assert.equal(transcript.at(-1).reply_to,3);
  assert.equal(transcript[1].author,'Reviewer');
  assert.equal(transcript[2].author,'Second');
  await board('/revoke',{callback},204);
  await mcp(init,401);
  assert.equal((await board('/connections')).clients[0].connected,false);
  await call(auth,new URLSearchParams({owner}),303);
  console.log('PASS pairing, revocation, OAuth, owner isolation, HTTP ↔ stdio, attribution and retry');
} finally {
  for (const p of [local,server]) if(p?.pid && p.exitCode===null){const done=once(p,'exit');p.kill();await done}
  tls?.close();
  rmSync(dir,{recursive:true,force:true,maxRetries:3});
}
