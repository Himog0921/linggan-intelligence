import type { Metric,MetricKey } from './inspectionApi';
export const metricLabels:Record<MetricKey,string>={likes:'点赞',comments:'评论',collects:'收藏',shares:'分享'};
export const ruleLabels:Record<string,string>={primary:'作者主页',latest:'最新发布',most_liked:'最多点赞',most_collected:'最多收藏',most_commented:'最多评论',comprehensive:'综合排序'};
export function ruleName(slot:string|null|undefined):string{return slot?ruleLabels[slot]??'其他规则':'未记录规则';}
export const discoveryLabels:Record<string,string>={new_in_library:'新入库',first_in_scope:'首次被该规则抓到',repeat:'再次出现',returned:'重新出现',not_observed_this_round:'本次未出现',first_scope_unconfirmed:'是否首次待确认',membership_unconfirmed:'待确认'};
export const reasonLabels:Record<string,string>={
  left_round_incomplete:'上次巡查没有完成',right_round_incomplete:'本次巡查没有完成',historical_rule_unknown:'早期巡查没有记录规则',different_rules:'两次巡查用的规则不同',execution_conditions_changed:'两次巡查的设置不同',observation_account_changed:'两次巡查用的账号不同',observation_account_unknown:'无法确认两次巡查的账号',observation_order_unknown:'两次记录的时间先后无法确定',comparison_scope_truncated:'作品太多，只对比了一部分',metric_not_observed:'有一次没取到数据',metric_precision_insufficient:'平台只给了约数，无法精确对比',no_observation_near_24_hours:'没有发布后 24 小时左右的数据',qualified_publication_time_missing:'缺少发布时间',work_not_readable_in_scope:'这篇作品当前不可读取',
};
export function reason(code:string):string{return reasonLabels[code]??'暂时无法对比';}
export function moment(value:string|null):string {
  if(value===null)return '—';
  if(/^\d{4}-\d{2}-\d{2} \d{2}:\d{2}$/.test(value))return value;
  const date=new Date(value);if(!Number.isFinite(date.valueOf()))return '—';
  const parts=new Intl.DateTimeFormat('zh-CN',{timeZone:'Asia/Shanghai',year:'numeric',month:'2-digit',day:'2-digit',hour:'2-digit',minute:'2-digit',hourCycle:'h23'}).formatToParts(date);
  const p=(type:string)=>parts.find(item=>item.type===type)?.value??'';
  return `${p('year')}-${p('month')}-${p('day')} ${p('hour')}:${p('minute')}`;
}
export function number(value:number|null):string{return value===null?'—':new Intl.NumberFormat('zh-CN',{maximumFractionDigits:1}).format(value);}
export function metricValue(metric:Metric):string{return metric.state==='known'?number(metric.value):'未取得';}
export function duration(seconds:number|null):string{if(seconds===null)return '—';const minutes=Math.round(seconds/60);if(minutes<60)return `${minutes} 分钟`;const hours=Math.floor(minutes/60);if(hours>=48&&hours%24===0)return `${hours/24} 天`;return `${hours} 小时${minutes%60?` ${minutes%60} 分钟`:''}`;}
export function age(metric:Metric,published:number|null):string{if(published===null||metric.observedEpochMs===null||metric.observedEpochMs<published)return '';return `发布后 ${duration((metric.observedEpochMs-published)/1000)}`;}
export function sourceName(value:string):string{return ({discovery_search:'关键词搜索',profile_discovery:'作者主页',content_detail:'作品详情',detail:'作品详情',discovery:'发现页'} as Record<string,string>)[value]??'其他来源';}
