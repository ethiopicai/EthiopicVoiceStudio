import test from 'node:test';
import assert from 'node:assert/strict';
import {existsSync} from 'node:fs';
import {fileURLToPath} from 'node:url';
import {preview} from 'vite';
import {chromium} from 'playwright-core';
import {seedDictation} from './dictation-fixture.mjs';
const executable=process.env.CHROME_PATH||'/Applications/Google Chrome.app/Contents/MacOS/Google Chrome';

test('interface language changes across workspaces, survives reload and preserves transcript contents',{skip:!existsSync(executable)},async()=>{
  const server=await preview({root:fileURLToPath(new URL('..',import.meta.url)),preview:{host:'127.0.0.1',port:0,open:false}});
  const browser=await chromium.launch({executablePath:executable,headless:true,args:['--use-fake-device-for-media-stream','--use-fake-ui-for-media-stream']});
  try{
    const page=await browser.newPage({viewport:{width:1100,height:780}});
    page.setDefaultTimeout(5000);
    const errors=[];page.on('pageerror',e=>errors.push(e.message));
    await page.addInitScript(seedDictation,1);
    await page.goto(server.resolvedUrls.local[0]);
    await page.locator('.language').click();
    await page.getByRole('button',{name:'መነሻ',exact:true}).waitFor();
    assert.equal(await page.locator('html').getAttribute('lang'),'am');
    await page.getByRole('button',{name:'በድምጽ መጻፍ',exact:true}).click();
    const card=page.locator('[data-transcript-id="old-1"]');
    await card.waitFor();
    const original=await card.locator('.timed-transcript').textContent();
    await card.getByRole('button',{name:'ጽሑፍ ቅዳ',exact:true}).waitFor();
    await page.reload();
    await page.getByRole('button',{name:'በድምጽ መጻፍ',exact:true}).click();
    await card.waitFor();
    assert.equal(await card.locator('.timed-transcript').textContent(),original);
    await page.getByRole('button',{name:'ቅንብሮች',exact:true}).click();
    const language=page.locator('#studio-language');await language.waitFor();
    assert.equal(await language.inputValue(),'am');
    await language.selectOption('en');
    await page.getByRole('button',{name:'Dictation',exact:true}).waitFor();
    assert.equal(await page.locator('html').getAttribute('lang'),'en');
    await page.reload();
    await page.getByRole('button',{name:'Dictation',exact:true}).click();
    await card.waitFor();
    await card.getByRole('button',{name:'Copy text',exact:true}).waitFor();
    assert.equal(await card.locator('.timed-transcript').textContent(),original);
    // A failed local save must never pretend the language changed.
    await page.evaluate(()=>{Storage.prototype.setItem=()=>{throw Error('full');};});
    await page.locator('.language').click();
    await page.getByRole('alert').filter({hasText:'Could not save the interface language.'}).waitFor();
    assert.equal(await page.locator('html').getAttribute('lang'),'en');
    await page.getByRole('button',{name:'Dictation',exact:true}).waitFor();
    assert.deepEqual(errors,[]);
  }finally{await browser.close();await new Promise((resolve,reject)=>server.httpServer.close(e=>e?reject(e):resolve()));}
});


test('switching language during dictation keeps capture alive and never translates a user script',{skip:!existsSync(executable)},async()=>{
  const server=await preview({root:fileURLToPath(new URL('..',import.meta.url)),preview:{host:'127.0.0.1',port:0,open:false}});
  const browser=await chromium.launch({executablePath:executable,headless:true,args:['--use-fake-device-for-media-stream','--use-fake-ui-for-media-stream']});
  try{
    const page=await browser.newPage({viewport:{width:1100,height:780}});
    page.setDefaultTimeout(8000);
    await page.addInitScript(seedDictation,0);
    await page.goto(server.resolvedUrls.local[0]);
    await page.getByRole('button',{name:'Dictation',exact:true}).click();
    await page.getByRole('button',{name:'Start recording',exact:true}).click();
    await page.locator('.partial').filter({hasText:'first-tail'}).waitFor();
    const requests=await page.evaluate(()=>window.calls.filter(c=>c==='start_dictation'||c==='cancel_dictation').length);
    await page.locator('.language').click();
    await page.getByRole('button',{name:'ቀረጻ አቁም',exact:true}).waitFor();
    assert.equal(await page.evaluate(()=>window.calls.filter(c=>c==='start_dictation'||c==='cancel_dictation').length),requests);
    assert.equal(await page.evaluate(()=>window.microphoneTracks.some(t=>t.readyState==='live')),true);
    await page.getByRole('button',{name:'ቀረጻ አቁም',exact:true}).click();
    const card=page.locator('[data-transcript-id="live-1"]');await card.waitFor();
    await card.getByRole('button',{name:'ጽሑፍ ቅዳ',exact:true}).click();
    assert.equal(await page.evaluate(()=>window.clipboard),'fixed last-word-live-1');
    await page.getByRole('button',{name:'ጽሑፍ ወደ ድምጽ',exact:true}).click();
    const script=page.locator('#voice-script');await script.fill('Home Settings Voice ሰላም');
    await page.locator('.language').click();
    assert.equal(await script.inputValue(),'Home Settings Voice ሰላም');
    await page.locator('.language').click();
    assert.equal(await script.inputValue(),'Home Settings Voice ሰላም');
  }finally{await browser.close();await new Promise((resolve,reject)=>server.httpServer.close(e=>e?reject(e):resolve()));}
});
