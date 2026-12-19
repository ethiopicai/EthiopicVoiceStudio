import test from 'node:test';
import assert from 'node:assert/strict';
import {existsSync,mkdtempSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {createServer} from 'vite';
import {chromium} from 'playwright-core';

const executable=process.env.CHROME_PATH||'/Applications/Google Chrome.app/Contents/MacOS/Google Chrome';
test('Send to dismisses on outside interaction and Escape, without losing transfer actions',{
  skip:!existsSync(executable),timeout:45000
},async()=>{
  const cacheDir=mkdtempSync(join(tmpdir(),'ethiopic-send-menu-'));
  const server=await createServer({root:fileURLToPath(new URL('..',import.meta.url)),cacheDir,
    server:{host:'127.0.0.1',port:0,strictPort:false,open:false}});
  await server.listen();
  const browser=await chromium.launch({executablePath:executable,headless:true});
  try{
    const page=await browser.newPage({viewport:{width:1100,height:1000}});
    const errors=[];page.on('pageerror',error=>errors.push(error.message));
    await page.goto(server.resolvedUrls.local[0]+'tests/fixtures/recording-actions.html');
    // Locate the actual shared component, irrespective of its container's ARIA role.
    const card=page.getByRole('region',{name:'First recording card'});
    const trigger=card.getByLabel('Send first recording to another tool');
    const options=card.locator('.send-options');
    const second=page.getByLabel('Send second recording to another tool');
    await trigger.click();await options.waitFor({state:'visible'});
    await page.locator('#outside-text').click();
    await options.waitFor({state:'hidden',timeout:2000});

    // Capture-phase dismissal must work even when an outside control stops bubbling.
    await trigger.click();await options.waitFor({state:'visible'});
    await page.locator('#outside-action').click();await options.waitFor({state:'hidden'});
    assert.equal(await page.locator('#outside-action').evaluate(e=>e===document.activeElement),true);

    await trigger.click();await options.waitFor({state:'visible'});
    await trigger.click();await options.waitFor({state:'hidden'});
    await trigger.focus();await page.keyboard.press('Enter');await options.waitFor({state:'visible'});
    await page.keyboard.press('Tab');
    assert.equal(await options.getByRole('button',{name:'Voice Cleanup',exact:true}).evaluate(e=>e===document.activeElement),true);
    assert.equal(await options.isVisible(),true,'moving focus within the menu keeps it open');
    await page.keyboard.press('Escape');await options.waitFor({state:'hidden'});
    assert.equal(await trigger.evaluate(e=>e===document.activeElement),true,'Escape returns focus to Send to');

    await page.keyboard.press('Space');await options.waitFor({state:'visible'});
    await page.locator('#after').focus();await options.waitFor({state:'hidden'});
    assert.equal(await page.locator('#after').evaluate(e=>e===document.activeElement),true,'outside focus is not stolen');
    await trigger.click();await options.waitFor({state:'visible'});
    await page.locator('#before').focus();await options.waitFor({state:'hidden'});
    await trigger.focus();await page.keyboard.press('Enter');await page.keyboard.press('Shift+Tab');
    await options.waitFor({state:'hidden'});

    await trigger.click();await options.waitFor({state:'visible'});
    await second.click();await options.waitFor({state:'hidden'});
    const secondOptions=second.locator('..').locator('.send-options');
    await secondOptions.waitFor({state:'visible'});
    await secondOptions.getByRole('button',{name:'Voice Editing',exact:true}).click();
    await secondOptions.waitFor({state:'hidden'});
    const transfers=await page.evaluate(()=>window.recordingActionsFixture.transfers);
    assert.equal(transfers.length,1);
    assert.deepEqual({...transfers[0],id:0},{id:0,target:'infilling',input:{kind:'transcript',id:'second-recording'}});

    await trigger.click();await options.waitFor({state:'visible'});
    await page.evaluate(()=>window.recordingActionsFixture.disable());await options.waitFor({state:'hidden'});
    assert.equal(await trigger.getAttribute('aria-disabled'),'true');
    await trigger.click();assert.equal(await options.isVisible(),false,'disabled menu cannot reopen');
    await page.evaluate(()=>window.recordingActionsFixture.enable());
    await trigger.click();await options.waitFor({state:'visible'});
    await page.evaluate(()=>window.recordingActionsFixture.remove());
    await page.locator('#after').click();
    assert.deepEqual(errors,[],'removing an open card cleans up its dismissal behavior');

    const touch=await browser.newContext({viewport:{width:650,height:900},hasTouch:true});
    const touchPage=await touch.newPage();await touchPage.goto(server.resolvedUrls.local[0]+'tests/fixtures/recording-actions.html');
    const touchTrigger=touchPage.getByLabel('Send first recording to another tool');
    await touchTrigger.tap();
    const touchOptions=touchTrigger.locator('..').locator('.send-options');await touchOptions.waitFor({state:'visible'});
    await touchPage.locator('#outside-text').tap();await touchOptions.waitFor({state:'hidden'});
    await touch.close();
  }finally{await browser.close();await server.close();rmSync(cacheDir,{recursive:true,force:true});}
});
