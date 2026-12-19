<script>
  import RecordingActions from '../../src/RecordingActions.svelte';
  import {pendingRecordingTransfer} from '../../src/recording-transfer.js';
  let disabled=$state(false),visible=$state(true);
  const transfers=[];
  pendingRecordingTransfer.subscribe(value=>{if(value)transfers.push(value);});
  window.recordingActionsFixture={transfers,disable:()=>disabled=true,enable:()=>disabled=false,remove:()=>visible=false};
</script>

<main>
  <button id="before">Before the cards</button>
  {#if visible}
    <section aria-label="First recording card">
      <RecordingActions source={{kind:'transcript',id:'first-recording'}} label="first recording" owner="dictation" {disabled}/>
      <p id="outside-text">Transcript text outside the dropdown.</p>
      <button id="outside-action" onpointerdown={event=>event.stopPropagation()}>Play recording</button>
    </section>
  {/if}
  <section aria-label="Second recording card">
    <RecordingActions source={{kind:'transcript',id:'second-recording'}} label="second recording" owner="dictation"/>
  </section>
  <button id="after">After the cards</button>
</main>

<style>
  main{padding:28px;max-width:650px}section{padding:18px;border:1px solid var(--studio-border);margin:16px 0;min-height:200px}#outside-text{margin-top:180px}button{padding:10px}
</style>
