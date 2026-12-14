import test from 'node:test';
import assert from 'node:assert/strict';
import {existsSync} from 'node:fs';
import {fileURLToPath} from 'node:url';
import {preview} from 'vite';
import {chromium} from 'playwright-core';

const executable=process.env.CHROME_PATH||'/Applications/Google Chrome.app/Contents/MacOS/Google Chrome';
for(const os of ['macos','windows'])test(`${os}: choose tools and profile before approving downloads`,{skip:!existsSync(executable)},async()=>{
 const server=await preview({root:fileURLToPath(new URL('..',import.meta.url)),preview:{host:'127.0.0.1',port:0,open:false}});
 const browser=await chromium.launch({executablePath:executable,headless:true});
 try{
  const page=await browser.newPage({viewport:{width:1100,height:900}});
  await page.addInitScript(os=>{
   const defaultOptions={profile:'compact',recognition:true,speech:false};
   window.setup=JSON.parse(localStorage.getItem('setup-fixture')||'null')||{options:defaultOptions,state:'idle',stage:'Choose your tools.',ready:false};
   window.downloadRequests=[];window.quoted=[];
   const persist=()=>localStorage.setItem('setup-fixture',JSON.stringify(window.setup));
   window.completeSetup=()=>{Object.assign(window.setup,{ready:true,state:'installed',stage:'Your selected tools work offline.'});persist();window.dispatchEvent(new Event('studio-tools-changed'));};
   window.__TAURI_INTERNALS__={invoke:async(command,args={})=>{
    if(command==='get_setup_introduction')return false;
    if(command==='get_voice_setup')return {...window.setup,canInstall:true,requiresConsent:window.setup.options.speech,downloadedBytes:0,totalBytes:0,steps:[]};
    if(command==='set_voice_setup_options'){
     if(window.setup.state==='downloading')throw Error('Wait for setup');
     if(!args.options.recognition&&!args.options.speech)throw Error('Choose at least one tool');
     window.setup={...window.setup,options:args.options,ready:false,state:'idle'};persist();return;
    }
    if(command==='get_asset_download_plan'){
     const o=window.setup.options;window.quoted.push({...o});
     const multiplier=o.profile==='compact'?1:5;
     const items=[...(o.recognition?[{name:'recognition-pack',purpose:'Transcription and Dictation',bytes:100000000*multiplier}]:[]),...(o.speech?[{name:'speech-pack',purpose:'Text to Speech',bytes:200000000*multiplier}]:[])].map(item=>({...item,url:`https://huggingface.co/ethiopic/models/resolve/pin/${item.name}`}));
     return {kind:args.kind,id:JSON.stringify(o),title:'Selected voice tools',available:true,reason:'',downloadBytes:items.reduce((n,item)=>n+item.bytes,0),items};
    }
    if(command==='start_voice_setup'){
     if(args.approvedPlan!==JSON.stringify(window.setup.options))throw Error('Review changed choices');
     window.downloadRequests.push({command,args});window.setup.state='downloading';persist();return;
    }
    if(command==='pause_voice_setup'){window.setup.state='paused';persist();return;}
    if(command==='get_setup_plan')return {supported:true,hardware:{os,arch:os==='windows'?'x86_64':'aarch64',totalRamBytes:8*1024**3,freeRamBytes:4*1024**3,nvidia:[]},osVersion:'14',freeStorageBytes:100*1024**3,routing:{warnings:[]},features:[]};
    if(command==='get_asr_status')return {state:window.setup.ready?'ready':'not_installed'};
    if(command==='system_summary')return {os,arch:'aarch64',logicalCpus:4,totalMemoryBytes:8*1024**3};
    if(command==='get_asr_runtime_status')return {state:'unloaded'};
    if(command==='get_cleanup_status')return {state:'not_installed'};
    if(command.startsWith('get_active_'))return null;
    throw Error(`Outside test: ${command}`);
   }};
  },os);
  await page.goto(server.resolvedUrls.local[0]);
  const setup=page.getByRole('region',{name:'Voice tools setup',exact:true});await setup.waitFor();
  const profile=setup.getByRole('combobox',{name:'Download profile'});
  const recognition=setup.getByRole('checkbox',{name:/Transcription & Dictation/});
  const speech=setup.getByRole('checkbox',{name:/Text to Speech/});
  assert.equal(await profile.inputValue(),'compact');assert.equal(await recognition.isChecked(),true);assert.equal(await speech.isChecked(),false);
  await setup.getByRole('button',{name:'Download voice tools',exact:true}).click();
  const review=page.getByRole('dialog',{name:'Review your download'});
  await review.getByText('100.0 MB',{exact:true}).first().waitFor();
  assert.deepEqual(await page.evaluate(()=>window.downloadRequests),[],'review does not start a download');
  assert.equal(await review.getByText('Text to Speech',{exact:true}).count(),0);
  await review.getByRole('button',{name:'Not now',exact:true}).click();
  await profile.selectOption('hardware');await speech.check();
  await setup.getByRole('checkbox',{name:/I have permission/}).check();
  await setup.getByRole('button',{name:'Review download',exact:true}).click();
  await review.getByText('1.50 GB',{exact:true}).waitFor();
  await review.getByRole('button',{name:'Not now',exact:true}).click();
  await profile.selectOption('compact');await recognition.uncheck();
  await setup.getByRole('button',{name:'Review download',exact:true}).click();
  await review.getByText('200.0 MB',{exact:true}).first().waitFor();
  assert.equal(await review.getByText('Transcription and Dictation',{exact:true}).count(),0);
  await review.getByRole('button',{name:'Not now',exact:true}).click();
  await speech.uncheck();assert.equal(await setup.getByRole('button',{name:'Review download',exact:true}).isDisabled(),true);
  await recognition.check();
  await setup.getByRole('button',{name:'Review download',exact:true}).click();
  await review.getByRole('button',{name:'Download and set up',exact:true}).click();
  assert.equal(await profile.isDisabled(),true,'choices cannot change during setup');
  assert.equal(await page.evaluate(()=>window.downloadRequests.length),1);
  assert.deepEqual(await page.evaluate(()=>JSON.parse(window.downloadRequests[0].args.approvedPlan)),{profile:'compact',recognition:true,speech:false});
  await setup.getByRole('button',{name:'Pause download',exact:true}).click();
  await page.reload();await setup.waitFor();
  assert.equal(await profile.inputValue(),'compact');assert.equal(await speech.isChecked(),false,'paused setup keeps skipped tools');
  await page.evaluate(()=>window.completeSetup());
  await setup.getByRole('heading',{name:'Your voice tools are ready',exact:true}).waitFor();
  await page.getByRole('button',{name:'Home',exact:true}).click();
  assert.equal(await page.getByRole('region',{name:'Voice tools setup shortcut'}).count(),0,'omitted optional tools do not trigger setup warnings');
  assert.deepEqual(await page.evaluate(()=>window.downloadRequests),[],'restart does not download omitted tools');
 }finally{await browser.close();await new Promise(resolve=>server.httpServer.close(resolve));}
});
