import test from 'node:test';
import assert from 'node:assert/strict';
import {existsSync,mkdtempSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {createServer} from 'vite';
import {chromium} from 'playwright-core';
const executable=process.env.CHROME_PATH||'/Applications/Google Chrome.app/Contents/MacOS/Google Chrome';

test('saved waveform previews avoid full decoding and timed word playback stops at the span end',{skip:!existsSync(executable)},async()=>{
  const cacheDir=mkdtempSync(join(tmpdir(),'studio-preview-wave-'));
  const server=await createServer({root:fileURLToPath(new URL('..',import.meta.url)),cacheDir,server:{host:'127.0.0.1',port:0,open:false}});await server.listen();
  const browser=await chromium.launch({executablePath:executable,headless:true,args:['--mute-audio']});
  try{
    const page=await browser.newPage();const errors=[];page.on('pageerror',e=>errors.push(e.message));
    await page.goto(`${server.resolvedUrls.local[0]}tests/fixtures/waveform-preview.html`);
    await page.locator('.waveform-track svg').waitFor();
    assert.equal(await page.locator('.waveform-track line:not(.playhead)').count(),240);
    await page.getByRole('button',{name:'Play selected word',exact:true}).click();
    await page.waitForFunction(()=>window.previewFixture.positions.some(p=>p.playing));
    await page.waitForFunction(()=>window.previewFixture.positions.at(-1)?.seconds===.5&&!window.previewFixture.positions.at(-1)?.playing);
    const stopped=await page.locator('audio').evaluate(audio=>({paused:audio.paused,time:audio.currentTime}));
    assert.equal(stopped.paused,true);assert.ok(stopped.time>=.5&&stopped.time<.6);
    assert.equal(await page.evaluate(()=>window.previewFixture.decodes),0);assert.deepEqual(errors,[]);
  }finally{await browser.close();await server.close();rmSync(cacheDir,{recursive:true,force:true});}
});
