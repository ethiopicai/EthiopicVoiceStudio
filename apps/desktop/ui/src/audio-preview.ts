export type AudioPreview={channels:number;sampleRate:number;duration:number;peaks:{min:number;max:number}[]};
export type ImportedRecording={id:string;name:string;channels?:number;duration?:number;preview?:AudioPreview|null};
