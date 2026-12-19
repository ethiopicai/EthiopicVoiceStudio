import {derived} from 'svelte/store';
import {preferences} from './preferences.js';
import amharic from './interface-am.json' with {type:'json'};

/** Translate interface copy only. Never pass user scripts, transcripts, filenames or model identifiers here.
 * @param {string} text
 * @param {'en'|'am'} language
 * @param {Record<string,string|number>} [values]
 */
export function translateInterface(text,language,values={}){
  const catalog=/** @type {Record<string,string>} */(amharic);
  const translated=language==='am'&&Object.hasOwn(catalog,text)?catalog[text]:text;
  return translated.replace(/\{([a-zA-Z]+)\}/g,(token,key)=>Object.hasOwn(values,key)?String(values[key]):token);
}

// Every component subscribes to this store, so switching never remounts an active
// workspace or interrupts audio, drafts, recording, or background model jobs.
export const uiText=derived(preferences,value=>
  /** @param {string} text @param {Record<string,string|number>} [values] */
  (text,values)=>translateInterface(text,value.language,values));
