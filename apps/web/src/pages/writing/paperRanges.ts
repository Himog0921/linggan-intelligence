import type { Paragraph } from './api';
import type { Cursor } from './draftFlow';

export type Span = {id:string; start:number; end:number};
export type PaperFields = Map<string, Span & {field:HTMLTextAreaElement}>;
export type Run = {key:string; index:number; paragraphs:Paragraph[]; text:string; spans:Span[]};

// A source is an editing boundary. Hiding a source must also remove its text
// from the browser's undo stack, clipboard selection and command context.
export function textRuns(rows:Paragraph[], separators:ReadonlyMap<string,string>) {
  const runs:Run[] = [];
  for(const [index,p] of rows.entries()){
    const last=runs.at(-1);
    if(!last || p.material_id || last.paragraphs[0]!.material_id) {
      const key=p.material_id ? 'source:'+p.id : 'body:'+(rows[index-1]?.id ?? '');
      runs.push({key,index,paragraphs:[p],text:p.text,spans:[{id:p.id,start:0,end:p.text.length}]});
    } else {
      last.text+=separators.get(p.id) ?? '\n\n';
      last.paragraphs.push(p);
      last.spans.push({id:p.id,start:last.text.length,end:last.text.length+p.text.length});
      last.text+=p.text;
    }
  }
  return runs;
}

// Keep the exact native value during editing, including single newlines and
// pasted blank lines. The API stores paragraphs, not layout separators.
export function changedRun(run:Run, value:string){
  const previous=run.paragraphs;
  const lines=value.split(/(\n(?:[ \t\u3000]*\n)*)/);
  const texts=lines.filter((_,i)=>i%2===0);
  let head=0,tail=0;
  while(head<texts.length && previous[head]?.text===texts[head])head++;
  while(tail<Math.min(previous.length,texts.length)-head &&
    previous[previous.length-1-tail]!.text===texts[texts.length-1-tail])tail++;
  const rows=texts.map((text,i):Paragraph=>{
    if(i<head)return previous[i]!;
    if(i>=texts.length-tail)return previous[i+previous.length-texts.length]!;
    // Keep the anchor for the edited paragraph. New lines get independent
    // identities so existing notes never silently move to an unrelated line.
    if(i===head && head<previous.length-tail)return {...previous[i]!,text};
    return {id:crypto.randomUUID(),material_id:null,text};
  });
  const separators=new Map<string,string>();
  for(let i=1;i<rows.length;i++)separators.set(rows[i]!.id,lines[2*i-1]!);
  return {rows,separators};
}

export function atOffset(spans:Span[], offset:number) {
  for(let i=spans.length-1;i>=0;i--)if(spans[i]!.start<=offset)return spans[i]!;
  return spans[0]!;
}
export function toCursor(spans:Span[], start:number, end=start, direction?:HTMLTextAreaElement['selectionDirection']):Cursor {
  const a=atOffset(spans,start), b=atOffset(spans,end);
  return {id:a.id,start:start-a.start,end:end-b.start,endId:a===b?undefined:b.id,direction};
}

export function restoreRange(fields:PaperFields, cursor:Cursor, preventScroll=false) {
  const from=fields.get(cursor.id), to=fields.get(cursor.endId??cursor.id);
  if(!from||!to||from.field!==to.field)return;
  from.field.focus({preventScroll});
  from.field.setSelectionRange(from.start+cursor.start,to.start+cursor.end,cursor.direction);
}

export function selectParagraph(fields:PaperFields,id:string,match?:string) {
  const part=fields.get(id);
  if(!part)return;
  const text=part.field.value.slice(part.start,part.end);
  const index=match ? text.indexOf(match) : -1;
  restoreRange(fields,{id,start:Math.max(0,index),end:index<0?text.length:index+match!.length},true);
  const anchor=part.field.ownerDocument.getElementById('writing-paragraph-'+id);
  (anchor??part.field).scrollIntoView?.({block:'center'});
}
