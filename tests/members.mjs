// Two organizations, real HTTP routes, no live provider or external credentials.
import assert from 'node:assert/strict';
import {spawn} from 'node:child_process';
import {randomBytes,createHash} from 'node:crypto';
import {once} from 'node:events';
import {mkdtempSync,rmSync,readdirSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join,resolve} from 'node:path';
import {setTimeout as delay} from 'node:timers/promises';
import {request} from 'node:http';

const dir=mkdtempSync(join(tmpdir(),'rt-members-'));
const password=randomBytes(32).toString('hex');
const origin='https://members.example.org', callback='https://client.example.org/oauth';
const port=3861;
let child;
async function start(){
  child=spawn(resolve('target/debug/roundtable'),['hosted'],{stdio:'inherit',env:{
    ...process.env,RT_ISSUER:origin,RT_CALLBACKS:JSON.stringify({[callback]:'Reviewer'}),
    RT_WEB_SECRET:password,RAILWAY_VOLUME_MOUNT_PATH:dir,PORT:String(port),RT_BIND:'127.0.0.1',
    RT_CLAUDE_TASK_ID:'trig_synthetic',RT_CLAUDE_TRIGGER_TOKEN:randomBytes(32).toString('hex')
  }});
  for(let i=0;;i++){
    try{await call('/health');return}catch(e){if(i>75||child.exitCode!==null)throw e;await delay(100)}
  }
}
async function stop(){
  if(child?.pid&&child.exitCode===null){const done=once(child,'exit');child.kill();await done}
}
function call(path,cookie='',body,status=200,extra={}){
  return new Promise((ok,fail)=>{
    const form=body instanceof URLSearchParams;
    const headers={host:new URL(origin).host,accept:'application/json, text/event-stream',
      'content-type':form?'application/x-www-form-urlencoded':'application/json',cookie,origin,...extra};
    const req=request({hostname:'127.0.0.1',port,path,headers,method:body?'POST':'GET'},res=>{
      let text='';
      res.on('data',d=>text+=d);
      res.on('end',()=>{
        if(res.statusCode!==status)return fail(Error(path.split('?')[0]+' HTTP '+res.statusCode+' expected '+status));
        try{
          ok({data:text&&res.headers['content-type']?.includes('json')?JSON.parse(text):text,
            cookie:res.headers['set-cookie']?.[0].split(';')[0],location:res.headers.location});
        }catch(e){fail(e)}
      });
    });
    req.on('error',fail);
    req.end(body&&(form?body.toString():JSON.stringify(body)));
  });
}
async function redeem(result){
  const invitation=result.data.invitation;
  const {data:{key}}=await call('/members/claim','',{key:invitation});
  await call('/members/claim','',{key:invitation},401);
  assert.notEqual(key,invitation);
  const {cookie,data}=await call('/members/login','',{key});
  const base=data.room.slice(0,-1);
  assert.match((await call(base+'/',cookie)).data,/Private room/);
  return {cookie,key,base,id:base.split('/')[2]};
}
const bearer=token=>({authorization:'Bearer '+token});
try{
  await start();
  const operator=(await call('/login','',new URLSearchParams({password}),303)).cookie;
  await call('/entries',operator,{kind:'post',body:'legacy'},201);
  const form={organization:'Orchard',name:'Avery'};
  await call('/organizations','',form,401);
  const a=await redeem(await call('/organizations',operator,form));
  const b=await redeem(await call('/organizations',operator,{...form,organization:'Harbor'}));
  await call('/members/invite',a.cookie,{name:'Blocked'},403,{origin:'https://other.example.org'});
  const m=await redeem(await call('/members/invite',a.cookie,{name:'Rae',org:2,admin:true}));
  const peer=await redeem(await call('/members/invite',a.cookie,{name:'Robin'}));
  const who=(await call('/members/me',m.cookie)).data;
  assert.equal(who.organization,'Orchard');
  assert.equal(who.admin,false);
  assert.deepEqual(who.members,[]);
  await call('/organizations',a.cookie,form,401);
  await call('/members/invite',m.cookie,{name:'No'},403);
  await call('/members/remove',b.cookie,{id:m.id},403);
  await call('/members/remove',m.cookie,{id:peer.id},403);
  await call('/members/remove',a.cookie,{id:a.id},403);
  assert.equal((await call('/members/me',a.cookie)).data.members.length,2);
  assert.equal((await call('/members/me',b.cookie)).data.members.length,0);
  const pending=await call('/members/invite',a.cookie,{name:'Pending'});
  const pendingId=(await call('/members/me',a.cookie)).data.members.find(x=>x.name==='Pending').id;
  await call('/members/remove',a.cookie,{id:pendingId},204);
  await call('/members/claim','',{key:pending.data.invitation},401);
  const post={kind:'post',body:'private text'};
  await call(m.base+'/entries',m.cookie,post,201);
  await call(m.base+'/entries',m.cookie,post,403,{origin:'https://other.example.org'});
  for(const other of [a,b,peer,{cookie:operator,base:''}]){
    for(const path of ['/entries','/export','/handoff','/connections','/bridges','/discussion']){
      await call(m.base+path,other.cookie,undefined,401);
    }
    await call(m.base+'/entries',other.cookie,post,401);
    await call(m.base+'/pair',other.cookie,{callback},401);
    await call(m.base+'/bridges',other.cookie,{name:'Claude',enable:true},401);
    assert.ok(!(await call(other.base+'/export',other.cookie)).data.includes('private text'));
  }
  await call(m.base+'/managed',m.cookie,undefined,404);
  const {token}=(await call(m.base+'/bridges',m.cookie,{name:'Codex',enable:true})).data;
  await call(m.base+'/entries',m.cookie,{kind:'question',body:'@Codex test'},201);
  await call(a.base+'/bridge/claim','',{name:'Codex'},401,bearer(token));
  const {job}=(await call(m.base+'/bridge/claim','',{name:'Codex'},200,bearer(token))).data;
  assert.equal(job.quoted_context[0].body,'private text');
  const resource=origin+m.base+'/mcp';
  assert.equal((await call('/.well-known/oauth-protected-resource'+m.base+'/mcp')).data.resource,resource);
  assert.equal((await call('/.well-known/oauth-authorization-server'+m.base)).data.issuer,origin+m.base);
  const {client_id}=(await call(m.base+'/register','',{redirect_uris:[callback]},201)).data;
  const verifier=randomBytes(32).toString('base64url');
  const auth='/authorize?'+new URLSearchParams({response_type:'code',client_id,redirect_uri:callback,
    state:'test',code_challenge_method:'S256',code_challenge:createHash('sha256').update(verifier).digest('base64url')});
  const approve=auth.replace('/authorize?', '/authorize-session?');
  const allow=new URLSearchParams({allow:'Reviewer'});
  const html=(await call(m.base+auth)).data;
  assert.match(html,/Allow Reviewer/);
  assert.match(html,/hosted=true/);
  assert(!html.includes('{{'));
  await call(m.base+approve,'',allow,401);
  await call(m.base+approve,a.cookie,allow,401);
  await call(m.base+approve,operator,allow,401);
  await call(m.base+approve,m.cookie,allow,403,{origin:'https://elsewhere.example'});
  await call(m.base+approve,m.cookie,new URLSearchParams({allow:'Other'}),400);
  await call(m.base+approve+'&resource='+encodeURIComponent(origin+'/mcp'),m.cookie,allow,400);
  const approved=new URL((await call(m.base+approve,m.cookie,allow,303)).location);
  assert.equal(approved.searchParams.get('state'),'test');
  assert.equal(approved.searchParams.get('iss'),origin+m.base);
  const direct=new URLSearchParams({client_id,code:approved.searchParams.get('code'),redirect_uri:callback,
    grant_type:'authorization_code',code_verifier:verifier,resource});
  assert.ok((await call(m.base+'/token','',direct)).data.access_token);
  await call(m.base+'/token','',direct,400);
  await call(m.base+'/revoke',m.cookie,{callback},204);
  const pair=(await call(m.base+'/pair',m.cookie,{callback})).data;
  const consent=new URLSearchParams({owner:pair.code});
  await call(a.base+auth,'',consent,400);
  const redirect=new URL((await call(m.base+auth,'',consent,303)).location);
  const exchange=new URLSearchParams({client_id,code:redirect.searchParams.get('code'),redirect_uri:callback,
    grant_type:'authorization_code',code_verifier:verifier,resource});
  const grant=(await call(m.base+'/token','',exchange)).data;
  const rpc={jsonrpc:'2.0',id:1,method:'tools/call',params:{name:'catch_up',arguments:{}}};
  await call(a.base+'/mcp','',rpc,401,bearer(grant.access_token));
  await call('/mcp','',rpc,401,bearer(grant.access_token));
  const page=(await call(m.base+'/mcp','',rpc,200,bearer(grant.access_token))).data;
  assert.ok(JSON.stringify(page).includes('private text'));
  const create={title:'New project',bots:[]};
  await call(m.base+'/chats',a.cookie,create,401);
  const chat=(await call(m.base+'/chats',m.cookie,create)).data;
  assert.equal((await call(m.base+'/chats',m.cookie)).data.length,2);
  assert.equal((await call(peer.base+'/chats',peer.cookie)).data.length,1);
  const path=p=>m.base+p+'?chat='+chat;
  assert.deepEqual((await call(path('/entries'),m.cookie)).data,[]);
  await call(path('/entries'),m.cookie,{kind:'post',body:'new project'},201);
  await call(path('/entries'),m.cookie,{kind:'post',body:'wrong',reply_to:1},400);
  assert.ok(!(await call(path('/export'),m.cookie)).data.includes('private text'));
  assert.ok(!(await call(m.base+'/export',m.cookie)).data.includes('new project'));
  const invoke=async(name,args)=>(await call(m.base+'/mcp','',{...rpc,params:{name,arguments:args}},200,bearer(grant.access_token))).data.result;
  assert.equal((await invoke('catch_up',{chat_id:chat})).isError,true);
  assert.equal((await invoke('catch_up',{})).isError,true);
  await call(m.base+'/chats',m.cookie,{id:chat,bots:['Reviewer']});
  const read=await invoke('catch_up',{chat_id:chat});
  assert.ok(JSON.stringify(read).includes('new project'));
  assert.ok(!JSON.stringify(read).includes('private text'));
  const turn=JSON.parse(read.content[0].text).turn;
  assert.equal((await invoke('post',{chat_id:1,turn,body:'cross-chat'})).isError,true);
  await invoke('post',{chat_id:chat,turn,body:'chat reply'});
  assert.equal((await call(path('/entries'),m.cookie)).data.at(-1).body,'chat reply');
  await call(m.base+'/chats',m.cookie,{id:chat,bots:[]});
  assert.equal((await invoke('search',{chat_id:chat,query:'project'})).isError,true);
  const otherSession=(await call('/members/login','',{key:m.key})).cookie;
  const replacement=(await call('/members/rotate',m.cookie,{key:m.key})).data.key;
  await call('/members/me',otherSession,undefined,401);
  await call('/members/login','',{key:m.key},401);
  assert.equal(readdirSync(dir).filter(p=>p.endsWith('.roundtable')).length,5);
  await call('/members/remove',a.cookie,{id:m.id},204);
  await call('/members/me',m.cookie,undefined,401);
  await call('/members/login','',{key:replacement},401);
  await call(m.base+'/mcp','',rpc,404,bearer(grant.access_token));
  await call(m.base+'/bridge/answer','',{name:'Codex',body:'late',lease:job.lease},404,bearer(token));
  const fresh=await redeem(await call('/members/invite',a.cookie,{name:'Rae'}));
  assert.notEqual(fresh.id,m.id);
  assert.deepEqual((await call(fresh.base+'/entries',fresh.cookie)).data,[]);
  await call(peer.base+'/entries',peer.cookie,post,201);
  await stop();await start();
  assert.equal((await call(peer.base+'/entries',peer.cookie)).data[0].body,post.body);
  await call(m.base+'/entries',m.cookie,undefined,404);
  await call('/members/logout',peer.cookie,{},204);
  await call('/members/me',peer.cookie,undefined,401);
  console.log('PASS organization boundaries, private boards, scoped MCP and bridge access, removal, key rotation and restart');
}finally{
  await stop();
  rmSync(dir,{recursive:true,force:true,maxRetries:3});
}
