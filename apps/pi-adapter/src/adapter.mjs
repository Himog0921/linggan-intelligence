import { pinnedSdkAvailable } from './sdk-version.mjs';
import { LIMITS, PROTOCOL, executionPolicy, completeSchema, structuredPayload, boundedPayload } from './execution.mjs';
import { emptyUsage, recordWireUsage } from './usage.mjs';
import { embed, EmbeddingError } from './embeddings.mjs';
import { connectionFailure, createConnection, observeFetch } from './connection-diagnostic.mjs';
import { Agent } from '@earendil-works/pi-agent-core';
import { createModels, createProvider } from '@earendil-works/pi-ai';
import { openAICompletionsApi } from '@earendil-works/pi-ai/api/openai-completions.lazy';
import { openAIResponsesApi } from '@earendil-works/pi-ai/api/openai-responses.lazy';
import { anthropicMessagesApi } from '@earendil-works/pi-ai/api/anthropic-messages.lazy';
import { pathToFileURL } from 'node:url';
import {
  bodyCompleted,
  classifyUnterminated,
  completeDiagnostic,
  createObservation,
  failed as failedDiagnostic,
  finishReasonForStopReason,
  observeSseLine,
  rejected,
  receivedChunk,
  requestSent,
  responseStarted,
  succeeded,
  terminalReceived,
} from './diagnostic.mjs';

const API = {'openai-completions':openAICompletionsApi, 'openai-responses':openAIResponsesApi, 'anthropic-messages':anthropicMessagesApi};
export const VERSION = PROTOCOL.wireVersion;
export const TOPIC_TRANSPORT_BYTE_LIMIT = LIMITS.legacyTopicRequestBytes;
const RESPONSE_BYTE_LIMIT = LIMITS.maxResponseBytes;
const SSE_BYTE_CEILING = LIMITS.maxStreamBytes;
// SSE envelopes repeat metadata per token, so wire bytes are not final text bytes.
// The finite allowance follows the authorized output budget, with a fixed ceiling.
export function sseByteLimit(maxOutputTokens) {
  return Math.min(SSE_BYTE_CEILING, LIMITS.baseStreamBytes + maxOutputTokens * LIMITS.streamBytesPerOutputToken);
}
const TOPIC_CONTRACTS = new Set(PROTOCOL.legacyTopicContracts);
class Rejected extends Error { constructor(code) { super(code); this.code=code; } }
const integer = (v,min,max) => Number.isSafeInteger(v) && v>=min && v<=max;
function topicPacket(r) {
  let packet;try{packet=JSON.parse(r.prompt);}catch{return null;}
  return TOPIC_CONTRACTS.has(packet?.contract)?packet:null;
}
// Reproducible estimate; actual provider usage settles the budget. Not a tokenizer bound.
// Keep the formula in sync with topic_map_research_analysis::estimate_input_tokens.
export function estimateTopicInputTokens(system,prompt) {
  const estimate=value=>{
    let total=0,asciiRun=0;
    for(const ch of value){
      if(/^[A-Za-z0-9]$/.test(ch))asciiRun++;
      else{total+=Math.ceil(asciiRun/3)+1;asciiRun=0;}
    }
    return total+Math.ceil(asciiRun/3);
  };
  return estimate(system)+estimate(prompt)+128;
}
function packetSchema(r) {
  let packet;try{packet=JSON.parse(r.prompt);}catch{return null;}
  if(!packet?.outputSchema || typeof packet.contract!=='string')return null;
  const topic=TOPIC_CONTRACTS.has(packet.contract),schema=packet.outputSchema;
  const legacyKnown=topic||/^comment-(?:research|study)\./.test(packet.contract);
  if(legacyKnown&&(!schema||schema.type!=='object'||!schema.properties||schema.additionalProperties!==false
    ||Buffer.byteLength(JSON.stringify(schema))>(topic?LIMITS.maxResponseSchemaBytes:LIMITS.legacyCommentSchemaBytes)
    ||(topic&&(!completeSchema(schema)||schema.properties.contract?.enum?.length!==1||schema.properties.contract.enum[0]!==packet.contract))))throw new Rejected('invalid_request');
  const name=packet.contract.replace(/^comment-research\.semantic\.(v\d+)\/problem-resolution$/,'comment_research_problem_resolution_$1');
  return {name:name.replace(/[^a-zA-Z0-9_-]/g,'_').replaceAll('-','_'),schema};
}

function validate(r) {
  if(!r || r.version!==VERSION || !['connect','discover','probe','analyze','analyze_image','embed'].includes(r.operation) || !API[r.api]
    || !integer(r.timeoutMs,100,LIMITS.maxTimeoutSeconds*1000) || !integer(r.maxOutputTokens,16,LIMITS.maxOutputTokens)
    || typeof r.apiKey!=='string' || r.apiKey.length>4096 || typeof r.baseUrl!=='string') throw new Rejected('invalid_request');
  let u;try{u=new URL(r.baseUrl);}catch{throw new Rejected('invalid_request');}
  if(u.username||u.password||u.search||u.hash||(r.localEndpoint===true&&!['127.0.0.1','localhost','[::1]'].includes(u.hostname))||!(u.protocol==='https:'||(r.localEndpoint===true&&u.protocol==='http:'&&['127.0.0.1','localhost','[::1]'].includes(u.hostname))))throw new Rejected('endpoint_rejected');
  if(!['connect','discover'].includes(r.operation)&&(!r.modelId||typeof r.modelId!=='string'||r.modelId.length>200||typeof r.prompt!=='string'||typeof r.system!=='string'))throw new Rejected('invalid_request');
  if(r.operation==='analyze_image'&&r.images===undefined)throw new Rejected('invalid_request');
  if(r.images!==undefined){
    if(!Array.isArray(r.images)||r.images.length===0||!r.execution||!['analyze','analyze_image'].includes(r.operation)
      ||(r.operation==='analyze_image'&&r.images.length!==1))throw new Rejected('invalid_request');
    for(const image of r.images){
      if(!image||typeof image.data!=='string'||image.data.length>10666668||!/^[A-Za-z0-9+/]*={0,2}$/.test(image.data))throw new Rejected('invalid_request');
      const bytes=Buffer.from(image.data,'base64');
      const magic=image.mimeType==='image/png'?bytes.subarray(0,8).equals(Buffer.from([137,80,78,71,13,10,26,10])):image.mimeType==='image/jpeg'?bytes.subarray(0,3).equals(Buffer.from([255,216,255])):image.mimeType==='image/webp'?bytes.subarray(0,4).toString()==='RIFF'&&bytes.subarray(8,12).toString()==='WEBP':false;
      if(!magic||bytes.length>8000000||bytes.toString('base64')!==image.data)throw new Rejected('invalid_request');
    }
  }
  return u;
}
function usageFrom(api,value,usage) {
  try { recordWireUsage(api,value,usage); }
  catch { throw new Rejected('provider_invalid_usage'); }
}

function providerFailure(status,url) {
  if(status>=300&&status<400)return 'provider_redirect_rejected';
  if(status===401||status===403)return 'authentication_failed';
  if(status===429)return 'provider_rate_limited';
  if(status===404)return url.pathname.endsWith('/models')?'catalog_unavailable':'provider_endpoint_not_found';
  if(status===400||status===422)return 'provider_request_rejected';
  if(status>=500)return 'provider_unavailable';
  return 'provider_failed';
}
function scopedFetch(base,signal,usage,failure,observation,maxOutputTokens,api) {
  let signalled=false;
  return async (input,init={}) => {
    let url;try{url=new URL(typeof input==='string'||input instanceof URL?input:input.url);}catch{throw new Rejected('endpoint_rejected');}
    const prefix=base.pathname.replace(/\/$/,'');
    if(url.origin!==base.origin||!(url.pathname===prefix||url.pathname.startsWith(prefix+'/')))throw new Rejected('endpoint_rejected');
    requestSent(observation);
    let response;try{
      const pending=observeFetch(observation.connection, () =>
        fetch(input,{...init,redirect:'manual',signal:AbortSignal.any([signal,...(init.signal?[init.signal]:[])])}));
      if(!signalled && process.env.LINGGAN_DISPATCH_SIGNAL==='1'){signalled=true;process.stderr.write('LGI_DISPATCH_STARTED\n');}
      response=await pending;
    }catch(error){
      connectionFailure(observation.connection,error);
      failure.code=signal.aborted?'provider_timeout':'provider_network_error';
      throw new Rejected(failure.code);
    }
    responseStarted(observation,response.status);
    if(!response.ok){failure.code=providerFailure(response.status,url);await response.body?.cancel();throw new Rejected(failure.code);}
    if(!response.body){bodyCompleted(observation);return response;}
    const sse=response.headers.get('content-type')?.split(';',1)[0].trim().toLowerCase()==='text/event-stream';
    const byteLimit=sse?sseByteLimit(maxOutputTokens):RESPONSE_BYTE_LIMIT;
    let buffer='';const decoder=new TextDecoder();
    const inspect=line=>observeSseLine(observation,line,usage,(value,usage)=>usageFrom(api,value,usage));
    const body=response.body.pipeThrough(new TransformStream({transform(chunk,controller){
      receivedChunk(observation,chunk.byteLength);
      if(observation.diagnostic.receivedBytes>byteLimit){observation.diagnostic.limitKind=sse?'sse_stream_token_budget':'response_bytes';failure.code='response_too_large';throw new Rejected(failure.code);}
      buffer+=decoder.decode(chunk,{stream:true});
      const lines=buffer.split(/\r?\n/);buffer=lines.pop()??'';
      for(const line of lines)inspect(line);
      controller.enqueue(chunk);
    },flush(){
      buffer+=decoder.decode();
      if(buffer)inspect(buffer);
      bodyCompleted(observation);
    }}));
    return new Response(body,{status:response.status,headers:response.headers});
  };
}
export async function execute(r, captureConnection = process.env.LINGGAN_CONNECTION_DIAGNOSTICS === '1') {
  let timer,agent,abort;const usage=emptyUsage();
  const started=Date.now();
  const observation=createObservation(captureConnection ? createConnection(started) : null),failure={code:null};
  const response=payload=>({...payload,diagnostic:completeDiagnostic(observation,usage,started)});
  try {
    if(!pinnedSdkAvailable())throw new Rejected('adapter_version_mismatch');
    const base=validate(r),topic=topicPacket(r);
    let policy;try{policy=executionPolicy(r);}catch{throw new Rejected('invalid_request');}
    const requestLimit=policy.qualified?LIMITS.maxRequestBytes:(topic?TOPIC_TRANSPORT_BYTE_LIMIT:LIMITS.legacyRequestBytes);
    if(Buffer.byteLength(JSON.stringify(r))>requestLimit)throw new Rejected('invalid_request');
    abort=new AbortController();
    timer=setTimeout(()=>{abort.abort();agent?.abort();},r.timeoutMs);
    const transport=scopedFetch(base,abort.signal,usage,failure,observation,r.maxOutputTokens,r.api);
    if(r.operation==='embed') {
      const result=await embed(r,base,transport,usage);usage.inputTokens=result.inputTokens;usage.outputTokens=0;
      succeeded(observation);
      return response({version:VERSION,ok:true,text:result.text,usage,elapsedMs:Date.now()-started});
    }
    if(r.operation==='connect'||r.operation==='discover') {
      const headers=r.api==='anthropic-messages'?{'x-api-key':r.apiKey,'anthropic-version':'2023-06-01'}:{Authorization:`Bearer ${r.apiKey}`};
      const result=await transport(base.href.replace(/\/$/,'')+(r.api==='anthropic-messages'?'/v1/models':'/models'),{headers});
      const payload=await result.json();
      if(!Array.isArray(payload.data))throw new Rejected('catalog_unavailable');
      const ids=payload.data.map(x=>x?.id).filter(id=>typeof id==='string'&&id.length<=200).slice(0,500);
      if(r.apiKey&&ids.some(id=>id.includes(r.apiKey)))throw new Rejected('secret_echo_rejected');
      succeeded(observation);
      return response({version:VERSION,ok:true,modelIds:ids,modelListOrigin:'ACCOUNT_ENDPOINT',usage,elapsedMs:Date.now()-started});
    }
    if(policy.qualified){
      // Conservative reserve per image, not measured provider token usage.
      if(estimateTopicInputTokens(r.system,r.prompt)+(r.images?.length??0)*1024>policy.inputTokenLimit)throw new Rejected('model_input_limit');
    }else if(topic){
      if(!integer(topic.inputTokenLimit,1024,LIMITS.legacyInputTokens))throw new Rejected('invalid_request');
      if(estimateTopicInputTokens(r.system,r.prompt)>topic.inputTokenLimit)throw new Rejected('model_input_limit');
    }else if(Buffer.byteLength(r.prompt)+Buffer.byteLength(r.system)+r.maxOutputTokens>LIMITS.legacyInputTokens)throw new Rejected('model_input_limit');
    // pi requires numeric price metadata internally; those placeholders never enter our ledger.
    const model={id:r.modelId,name:r.modelId,api:r.api,provider:'linggan-explicit',baseUrl:base.href,
      reasoning:policy.modelReasoning,thinkingLevelMap:policy.thinkingLevelMap,compat:policy.compat,
      input:r.images?.length?['text','image']:['text'],cost:{input:0,output:0,cacheRead:0,cacheWrite:0},
      contextWindow:policy.qualified?policy.contextWindow:(topic?topic.inputTokenLimit+r.maxOutputTokens:LIMITS.legacyInputTokens),maxTokens:r.maxOutputTokens};
    let outputFormat;try{outputFormat=structuredPayload(r,policy,packetSchema(r));}catch{throw new Rejected('invalid_request');}
    const onPayload=payload=>{
      try{return boundedPayload(r,policy,payload,outputFormat);}catch{throw new Rejected('invalid_request');}
    };
    const models=createModels();
    models.setProvider(createProvider({id:model.provider,baseUrl:base.href,models:[model],
      auth:{apiKey:{name:'Explicit connection',resolve:async()=>({auth:{apiKey:r.apiKey}})}},api:API[r.api]()}));
    agent=new Agent({initialState:{systemPrompt:r.system,model,tools:[]},
      streamFn:(m,c,o)=>models.streamSimple(m,c,{...o,signal:AbortSignal.any([abort.signal,...(o?.signal?[o.signal]:[])]),
        apiKey:r.apiKey,fetch:transport,onPayload,timeoutMs:r.timeoutMs,maxRetries:0,maxTokens:r.maxOutputTokens,reasoning:policy.reasoning,cacheRetention:'none'}),
      shouldStopAfterTurn:()=>true,beforeToolCall:()=>({block:true,reason:'No tools granted',terminate:true})});
    if(r.operation==='analyze'&&r.images?.length){
      await agent.prompt({role:'user',timestamp:Date.now(),content:[
        {type:'text',text:r.prompt},
        ...r.images.flatMap((image,index)=>[
          {type:'text',text:`inputCitationId=image_${index+1}; applies only to the next image. This is a fixed input identity, not a page number. Do not renumber by narrative order.`},
          {type:'image',data:image.data,mimeType:image.mimeType},
        ]),
      ]});
    }else{
      await agent.prompt(r.prompt,r.images?.map(image=>({type:'image',data:image.data,mimeType:image.mimeType})));
    }
    if(abort.signal.aborted||Date.now()-started>=r.timeoutMs)throw new Rejected('provider_timeout');
    const message=agent.state.messages.filter(m=>m.role==='assistant').at(-1);
    if(!message)throw new Rejected(failure.code||classifyUnterminated(observation));
    const finishReason=finishReasonForStopReason(message.stopReason);
    if(['stop','length','toolUse','tool_calls','content_filter'].includes(message.stopReason))terminalReceived(observation,finishReason);
    if(message.stopReason!=='stop') {
      if(failure.code)throw new Rejected(failure.code);
      if(observation.diagnostic.finishReason==='length'){observation.diagnostic.limitKind='output_tokens';throw new Rejected('output_limit');}
      if(observation.diagnostic.finishReason==='content_filter')throw new Rejected('provider_content_filtered');
      if(observation.diagnostic.finishReason==='tool_calls')throw new Rejected('unexpected_content');
      if(message.stopReason==='aborted')throw new Rejected('provider_timeout');
      throw new Rejected(classifyUnterminated(observation));
    }
    if(message.content.some(b=>b.type!=='text'&&!(policy.thinkingAllowed&&b.type==='thinking')))throw new Rejected('unexpected_content');
    if(usage.outputTokens!==null&&usage.outputTokens>r.maxOutputTokens){observation.diagnostic.limitKind='output_tokens';throw new Rejected('output_limit');}
    const text=message.content.filter(b=>b.type==='text').map(b=>b.text).join('');
    if(Buffer.byteLength(text)>LIMITS.maxTextBytes){observation.diagnostic.limitKind='final_text_bytes';throw new Rejected('response_too_large');}
    let normalized=text;try{normalized=JSON.stringify(JSON.parse(text));}catch{ /* business validation follows */ }
    if(r.apiKey&&(text.includes(r.apiKey)||normalized.includes(r.apiKey)))throw new Rejected('secret_echo_rejected');
    succeeded(observation,'stop');
    return response({version:VERSION,ok:true,text,usage,elapsedMs:Date.now()-started});
  } catch(error) {
    let code;
    if(r&&((abort?.signal.aborted===true)||Date.now()-started>=r.timeoutMs))code='provider_timeout';
    else if(error instanceof Rejected||error instanceof EmbeddingError)code=error.code;
    else code=classifyUnterminated(observation);
    if(['invalid_request','endpoint_rejected','model_input_limit','adapter_version_mismatch'].includes(code))rejected(observation);
    else failedDiagnostic(observation,code);
    return response({version:VERSION,ok:false,failureCode:code,usage,elapsedMs:Date.now()-started});
  } finally {clearTimeout(timer);agent?.abort();}
}

if(process.argv[1] && import.meta.url===pathToFileURL(process.argv[1]).href) {
  let bytes=0,chunks=[];
  try {
    for await(const chunk of process.stdin){bytes+=chunk.length;if(bytes>LIMITS.maxRequestBytes)throw new Error();chunks.push(chunk);}
    const request=JSON.parse(Buffer.concat(chunks).toString('utf8'));
    process.stdout.write(JSON.stringify(await execute(request))+'\n');
  } catch {process.stdout.write(JSON.stringify({version:VERSION,ok:false,failureCode:'invalid_request',usage:emptyUsage()})+'\n');}
}
