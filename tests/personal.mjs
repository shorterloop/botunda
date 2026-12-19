// Real HTTP routes with a synthetic challenge. No live provider credentials.
import {DatabaseSync} from 'node:sqlite';
import assert from 'node:assert/strict';
import {spawn} from 'node:child_process';
import {randomBytes,createHash} from 'node:crypto';
import {once} from 'node:events';
import {mkdtempSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join,resolve} from 'node:path';
import {setTimeout as delay} from 'node:timers/promises';
import {request} from 'node:http';

const dir=mkdtempSync(join(tmpdir(),'rt-members-'));
const password=randomBytes(32).toString('hex');
const origin='https://members.example.org', callback='https://client.example.org/oauth';
const port=3863;
const agentKey=randomBytes(32).toString('base64url');
let child;
async function start(){
  child=spawn(resolve('target/debug/roundtable'),['hosted'],{stdio:'inherit',env:{
    ...process.env,RT_ISSUER:origin,RT_PUBLIC_SIGNUP:'1',RT_AGENT_KEY:agentKey,RT_GITHUB_CLIENT_ID:'test',RT_GITHUB_CLIENT_SECRET:'fixture',RT_CALLBACKS:JSON.stringify({[callback]:'Reviewer'}),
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
function call(path,cookie='',body,status=200,extra={},method=body?'POST':'GET'){
  return new Promise((ok,fail)=>{
    const form=body instanceof URLSearchParams;
    const headers={host:new URL(origin).host,accept:'application/json, text/event-stream',
      'content-type':form?'application/x-www-form-urlencoded':'application/json',cookie,origin,...extra};
    const req=request({hostname:'127.0.0.1',port,path,headers,method},res=>{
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
try{
 await start();
 assert.match((await call('/')).data,/Create your account/);
 assert.deepEqual((await call('/auth/providers')).data,['github']);
 const url=new URL((await call('/auth/github/start','',undefined,303)).location);
 assert.equal(url.host,'github.com');
 assert.equal(url.searchParams.get('code_challenge_method'),'S256');
 await call('/auth/github/callback?state=bad&code=x','',undefined,403);
 const form={username:'Example',password};
 await call('/signup','',form,403,{origin:'https://other.example.org'});
 await call('/signup','',{...form,password:'weak'},400);
 const a=await call('/signup','',form);
 const b=await call('/signup','',{...form,username:'person2'});
 await call('/signup','',{...form,username:'example'},409);
 const room=a.data.room;
 assert.deepEqual((await call('/members/me',a.cookie)).data,{personal:true,name:'example',room});
 await call('/members/invite',a.cookie,{name:'test'},403);
 await call(room+'entries',a.cookie,{kind:'post',body:'private text'},201);
 await call(room+'entries',b.cookie,undefined,401);
 assert.doesNotMatch(JSON.stringify((await call(b.data.room+'entries',b.cookie)).data),/private text/);
 const approval=room+'authorize-session?'+new URLSearchParams({response_type:'code',client_id:createHash('sha256').update(callback).digest('base64url'),redirect_uri:callback,code_challenge_method:'S256',code_challenge:randomBytes(32).toString('base64url')});
 const allow=new URLSearchParams({allow:'Reviewer'});
 await call(approval,b.cookie,allow,401);
 await call(approval,a.cookie,allow,303);
 await call(approval.replace(room,'/'),a.cookie,allow,401);
 assert.equal((await call(room+'cloud',a.cookie)).data.state,'off');
 await call(room+'cloud',b.cookie,undefined,403);
 await call(room+'cloud',b.cookie,{},403);
 await call(room+'cloud',a.cookie,{task:'https://evil.example.org',token:password},400);
 await call(room+'bridge/cloud/answer','',{body:'PONG'},401,{authorization:'Bearer '+'0'.repeat(32)});
 // Insert only a pending test without contacting the provider. The worker cannot
 // open this synthetic ciphertext and must never send a real request.
 const db=new DatabaseSync(join(dir,'organizations.db'));
 const lease=randomBytes(16).toString('hex');
 db.prepare("INSERT INTO routines VALUES(?, 'trig_12345',X'00',?,unixepoch()+600,'testing')")
   .run(room.split('/')[2],createHash('sha256').update(lease).digest('base64url'));
 db.close();
 const headers={authorization:'Bearer '+lease};
 await call(b.data.room+'bridge/cloud/answer','',{body:'PONG'},401,headers);
 await call(room+'bridge/cloud/answer','',{body:'PONG'},204,headers);
 assert.equal((await call(room+'cloud',a.cookie)).data.state,'connected');
 const pending=async()=> (await call(room+'bridges',a.cookie)).data.find(b=>b.name==='Claude').pending;
 await call(room+'entries',a.cookie,{kind:'post',body:'No mention here'},201);
 await call(room+'entries',a.cookie,{kind:'post',body:'@Claude pasted',pasted_from:'Claude'},201);
 await call(room+'entries',a.cookie,{kind:'note',body:'@Claude saved note'},201);
 assert.equal(await pending(),0);
 await call(room+'entries',a.cookie,{kind:'question',body:'@Claude review this'},201);
 assert.equal(await pending(),1);
 await call(room+'bridges',a.cookie,{name:'Claude',enable:true},409);
 await call(room+'cloud',b.cookie,undefined,403,{},'DELETE');
 await call(room+'cloud',a.cookie,undefined,204,{},'DELETE');
 await call(room+'bridge/cloud/answer','',{body:'PONG'},401,headers);
 await call(room+'bridges',a.cookie,{name:'Claude',enable:true});
 assert.equal((await call(room+'cloud',a.cookie)).data.state,'local');
 await call(room+'cloud',a.cookie,{},409);
 await call('/members/logout',a.cookie,{},204);
 await call(room+'entries',a.cookie,undefined,401);
 await stop();await start();
 await call('/signin','',{...form,password:password+'x'},401);
 const login=await call('/signin','',form);
 assert.equal(login.data.room,room);
 assert.match(JSON.stringify((await call(room+'entries',login.cookie)).data),/private text/);
 console.log('Personal registration, authentication, persistence and isolation passed');
}finally{await stop();rmSync(dir,{recursive:true,force:true})}
