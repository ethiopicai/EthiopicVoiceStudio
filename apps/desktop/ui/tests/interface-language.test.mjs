import test from 'node:test';
import assert from 'node:assert/strict';
import {get} from 'svelte/store';
import amharic from '../src/interface-am.json' with {type:'json'};
import {translateInterface,uiText} from '../src/interface-language.js';
import {preferences,readPreferences,savePreferences,validatePreferences,PREFERENCES_KEY} from '../src/preferences.js';

test('existing theme and microphone preferences migrate to English and accept only supported languages',()=>{
  assert.deepEqual(validatePreferences({theme:'dark',microphoneId:'usb'}),{theme:'dark',microphoneId:'usb',language:'en'});
  assert.deepEqual(readPreferences({getItem:()=>JSON.stringify({theme:'light',microphoneId:'mic',language:'am'})}),{theme:'light',microphoneId:'mic',language:'am'});
  for(const language of ['fr','AM','',null,{},['am']])assert.throws(()=>validatePreferences({theme:'dark',microphoneId:'',language}));
});
test('language changes are saved before subscribers see them and failed saves retain the last language',()=>{
  const before=get(preferences);let saved='';const storage={setItem:(key,value)=>{assert.equal(key,PREFERENCES_KEY);saved=value;}};
  try{
    savePreferences({language:'am'},storage);
    assert.equal(JSON.parse(saved).language,'am');assert.equal(get(uiText)('Home'),'መነሻ');
    assert.throws(()=>savePreferences({language:'en'},{setItem:()=>{throw Error('storage unavailable');}}));
    assert.equal(get(preferences).language,'am');assert.equal(get(uiText)('Copy text'),'ጽሑፍ ቅዳ');
    savePreferences({language:'en'},storage);assert.equal(get(uiText)('Home'),'Home');
  }finally{preferences.set(before);}
});
test('translation retains values verbatim and falls back for unknown or technical interface copy',()=>{
  assert.equal(translateInterface('Recording {number}','am',{number:7}),'ቀረጻ 7');
  assert.equal(translateInterface('Open card: {name}','am',{name:'Home <test>.wav'}),'ካርድ ክፈት፦ Home <test>.wav');
  assert.equal(translateInterface('my own phrase ሰላም','am'),'my own phrase ሰላም');
  assert.equal(translateInterface('Home','en'),'Home');
  assert.equal(translateInterface('toString','am'),'toString');
});
test('Amharic catalog has nonempty translations with matching interpolation placeholders',()=>{
  for(const [english,am] of Object.entries(amharic)){
    assert.equal(typeof am,'string');assert.ok(am.trim(),english);
    assert.deepEqual([...am.matchAll(/\{([a-zA-Z]+)\}/g)].map(m=>m[1]).sort(),[...english.matchAll(/\{([a-zA-Z]+)\}/g)].map(m=>m[1]).sort(),english);
  }
});
