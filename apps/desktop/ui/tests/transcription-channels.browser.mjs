import test from 'node:test';
import assert from 'node:assert/strict';
import {existsSync} from 'node:fs';
import {fileURLToPath} from 'node:url';
import {preview} from 'vite';
import {chromium} from 'playwright-core';
const executable=process.env.CHROME_PATH||'/Applications/Google Chrome.app/Contents/MacOS/Google Chrome';

test('stereo and multichannel default to mix, allow a single channel, and mono needs no extra choice',{skip:!existsSync(executable)},async()=>{
  const server=await preview({root:fileURLToPath(new URL('..',import.meta.url)),preview:{host:'127.0.0.1',port:0,open:false}});
  const browser=await chromium.launch({executablePath:executable,headless:true});
  try{
    const page=await browser.newPage();const errors=[];page.on('pageerror',e=>errors.push(e.message));
    await page.addInitScript(()=>{
      window.started=[];window.saved=[];window.decoded=0;
      AudioContext.prototype.decodeAudioData=async()=>{window.decoded++;throw Error('Full-file decoding should not run');};
      window.__TAURI_INTERNALS__={invoke:async(command,args)=>{
        if(command==='get_asr_status')return {state:'ready',message:'Ready'};
        if(command==='get_fixture_progress')return {state:'idle',downloadedBytes:0,totalBytes:0};
        if(command==='get_active_transcription_job')return null;
        if(command==='list_transcripts')return window.saved;
        if(command==='list_transcription_recordings')return [{id:'stereo',name:'stereo.wav',channels:2},{id:'surround',name:'surround.wav',channels:6},{id:'mono',name:'mono.wav',channels:1}].filter(item=>!window.started.some(s=>s.audioId===item.id));
        if(command==='get_transcription_recording_audio')return {name:`${args.audioId}.wav`,bytes:[],mediaType:'audio/wav',preview:{channels:args.audioId==='stereo'?2:args.audioId==='surround'?6:1,sampleRate:48000,duration:1200,peaks:Array.from({length:240},()=>({min:-.1,max:.2}))}};
        if(command==='start_transcription'){window.started.push(args);const saved={id:`done-${args.audioId}`,source_recording_id:args.audioId,name:`${args.audioId}.wav`,model_version:'test-v1',revision:1,text:'done',words:[],corrections:[]};window.saved.push(saved);return {id:args.audioId,state:'completed',stage:'Saved',transcriptId:saved.id};}
        throw Error('Not part of channel fixture');
      }};
    });
    await page.goto(server.resolvedUrls.local[0]);
    await page.locator('button.nav-item[aria-label="Transcription"]').click();
    for(const [id,choice,options] of [['stereo','mix',3],['surround','4',7],['mono',null,0]]){
      const card=page.locator(`[data-recording-id="${id}"]`);
      await card.locator('.pending-card-heading').click();
      const start=card.getByRole('button',{name:'Transcribe recording',exact:true});
      if(choice!==null){
        assert.equal(await start.isEnabled(),true);
        const select=card.getByRole('combobox',{name:'Transcription audio'});
        assert.equal(await select.locator('option').count(),options);
        assert.equal(await select.inputValue(),'mix');
        if(choice!=='mix')await select.selectOption(choice);
      }else assert.equal(await card.getByRole('combobox').count(),0);
      assert.equal(await start.isEnabled(),true);
      await start.click();await card.waitFor({state:'detached'});
      assert.deepEqual(await page.evaluate(()=>window.started.at(-1)),{audioId:id,channelChoice:choice});
    }
    assert.equal(await page.evaluate(()=>window.decoded),0);
    assert.deepEqual(errors,[]);
  }finally{await browser.close();await new Promise(resolve=>server.httpServer.close(resolve));}
});
