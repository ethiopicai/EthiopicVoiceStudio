<script lang="ts">
  import {uiText} from './interface-language.js';
  import {onMount} from 'svelte';
  import {preferences,savePreferences,microphoneConstraints} from './preferences.js';
  import {dictationStartupMessage} from './dictation-startup.js';
  import FnShortcutSettings from './FnShortcutSettings.svelte';
  import BugReport from './BugReport.svelte';
  import NoiseReductionControl from './NoiseReductionControl.svelte';
  let {platform=''}:{platform?:string}=$props();
  let devices=$state<MediaDeviceInfo[]>([]),loading=$state(false),granting=$state(false),error=$state(''),defaultName=$state('');
  let alive=true;
  const selected=$derived(devices.find(d=>d.deviceId===$preferences.microphoneId));
  const labelsHidden=$derived(!devices.length||devices.every(d=>!d.label));
  async function refresh(){
    if(loading||!navigator.mediaDevices?.enumerateDevices)return;loading=true;
    try{const next=await navigator.mediaDevices.enumerateDevices();if(alive){devices=next.filter(d=>d.kind==='audioinput'&&d.deviceId&&d.deviceId!=='default');defaultName=next.find(d=>d.kind==='audioinput'&&d.deviceId==='default')?.label??'';}}
    catch{if(alive)error='Microphones could not be listed. Check microphone access and try again.';}
    finally{if(alive)loading=false;}
  }
  async function allowMicrophone(){
    if(granting)return;granting=true;error='';let stream:MediaStream|null=null;
    try{stream=await navigator.mediaDevices.getUserMedia(microphoneConstraints($preferences.microphoneId));await refresh();}
    catch(cause){if(alive)error=dictationStartupMessage(cause,'microphone',platform);}
    finally{stream?.getTracks().forEach(track=>track.stop());if(alive)granting=false;}
  }
  function microphoneChanged(event:Event){
    const input=event.currentTarget as HTMLSelectElement;error='';
    try{savePreferences({microphoneId:input.value});}catch{input.value=$preferences.microphoneId;error='Could not save the microphone setting. Try again.';}
  }
  function themeChanged(event:Event){
    const input=event.currentTarget as HTMLSelectElement;error='';
    try{savePreferences({theme:input.value as 'system'|'light'|'dark'});}catch{input.value=$preferences.theme;error='Could not save the theme setting. Try again.';}
  }
  function languageChanged(event:Event){
    const input=event.currentTarget as HTMLSelectElement;error='';
    try{savePreferences({language:input.value as 'en'|'am'});}
    catch{input.value=$preferences.language;error='Could not save the interface language. Try again.';}
  }
  onMount(()=>{void refresh();const changed=()=>void refresh();navigator.mediaDevices?.addEventListener('devicechange',changed);return()=>{alive=false;navigator.mediaDevices?.removeEventListener('devicechange',changed);};});
</script>

<section class="card general-settings" aria-label={$uiText("General settings")}>
  <h2>{$uiText("General")}</h2>
  <div class="setting-row"><div><label for="studio-microphone">{$uiText("Microphone")}</label><p>{selected?.label||($preferences.microphoneId?$uiText('Selected microphone'):defaultName||$uiText('System default (recommended)'))}</p><small>{$uiText("Used for your next recording.")}</small></div>
    <div class="setting-control"><select id="studio-microphone" aria-label={$uiText("Microphone")} value={$preferences.microphoneId} onchange={microphoneChanged} disabled={granting}><option value="">{$uiText("System default (recommended)")}</option>{#if $preferences.microphoneId&&!selected}<option value={$preferences.microphoneId}>{$uiText("Previously selected microphone · unavailable")}</option>{/if}{#each devices as device,i}<option value={device.deviceId}>{device.label||$uiText('Microphone {number}',{number:i+1})}</option>{/each}</select>
    {#if navigator.mediaDevices}<button class="settings-link" disabled={loading||granting} onclick={labelsHidden?allowMicrophone:refresh}>{granting?$uiText('Checking microphone access…'):labelsHidden?$uiText('Allow microphone access'):loading?$uiText('Checking microphones…'):$uiText('Refresh microphones')}</button>{:else}<small>{$uiText("Microphone access is unavailable in this window.")}</small>{/if}</div>
  </div>
  <div class="setting-row"><div><label for="studio-language">{$uiText('App language')}</label><p>{$uiText('Choose the language used for menus and controls.')}</p></div><div class="setting-control"><select id="studio-language" aria-label={$uiText('App language')} value={$preferences.language} onchange={languageChanged}><option value="en" lang="en">English</option><option value="am" lang="am">አማርኛ</option></select></div></div>
  <FnShortcutSettings/>
  <NoiseReductionControl details/>
  <div class="setting-row"><div><label for="studio-theme">{$uiText("Theme")}</label><p>{$uiText("Choose the appearance of the app.")}</p></div><div class="setting-control"><select id="studio-theme" aria-label={$uiText("Theme")} value={$preferences.theme} onchange={themeChanged}><option value="system">{$uiText("System")}</option><option value="light">{$uiText("Light")}</option><option value="dark">{$uiText("Dark")}</option></select></div></div>
  {#if error}<p class="settings-error" role="alert">{$uiText(error)}</p>{/if}
  <BugReport/>
  <div class="product-attribution" aria-labelledby="studio-attribution-title">
    <h3 id="studio-attribution-title">{$uiText("About Ethiopic Voice Studio")}</h3>
    <p>ethiopic.ai and Ethiopic Voice Studio are products of Qalat Technologies PLC (<span lang="am">ቃላት ቴክኖሎጂስ ኃ/የተ/የግ/ማህበር</span>).</p>
  </div>
</section>

<style>
.general-settings h2{font-size:21px;margin:0 0 8px}.setting-row{display:grid;grid-template-columns:minmax(0,1fr) minmax(200px,320px);align-items:center;gap:28px;padding:25px 0}.setting-row+.setting-row{border-top:1px solid var(--studio-tone-293449)}.setting-row label{font-size:15px;font-weight:600;color:inherit;margin:0 0 7px}.setting-row p{margin:0;font-size:13px;color:var(--studio-muted)}.setting-row small{display:block;font-size:11px;color:var(--studio-muted);margin-top:7px}.setting-control select{width:100%;padding:11px 14px;border:1px solid var(--studio-border);border-radius:10px;background:var(--studio-sidebar);color:var(--studio-text);font:inherit;font-size:13px}.settings-link{display:block;margin:8px 0 0 auto;background:transparent;padding:3px 0;color:var(--studio-tone-7be3bd);font-size:11px;font-weight:500;border-radius:3px}.settings-error{font-size:12px;color:var(--studio-tone-ffb2be);line-height:1.7}.setting-control select:focus-visible{outline:2px solid var(--studio-focus);outline-offset:3px}@media(max-width:750px){.setting-row{grid-template-columns:1fr;gap:16px}.setting-control{max-width:none}}
.settings-link:hover{background:transparent;text-decoration:underline}
.product-attribution{margin-top:24px;padding-top:20px;border-top:1px solid var(--studio-divider)}.product-attribution h3{margin:0 0 10px;font-size:14px}.product-attribution p{margin:0;font-size:12px;line-height:1.8;color:var(--studio-muted);overflow-wrap:break-word}
</style>
