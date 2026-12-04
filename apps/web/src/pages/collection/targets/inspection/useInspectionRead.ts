import { useQuery } from '@tanstack/react-query';
import { ApiError,requestJson } from '../../../../shared/api';

export interface InspectionRead<T>{data:T|null;error:string|null;pending:boolean;stale:boolean;reload:()=>void}
/** Keys include the exact scope/cutoff. Old responses never populate a different selection. */
export function useInspectionRead<T>(path:string|null,decode:(value:unknown)=>T,freshContent=false):InspectionRead<T>{
  const query=useQuery({
    queryKey:['target-inspection',path],
    queryFn:({signal})=>requestJson(path??'',{signal}).then(decode),
    enabled:path!==null,retry:false,gcTime:0,
  });
  const error=query.error===null?null:query.error instanceof ApiError&&query.error.failure.kind==='http'&&query.error.failure.status===404
    ?'找不到这条记录，可能已不在当前领域内。'
    :query.error instanceof ApiError&&query.error.failure.kind==='http'&&query.error.failure.status===400
      ?'所选条件无效，请重新选择。'
      :'读取失败，请重试。';
  return {data:path===null||(freshContent&&(query.isFetching||error!==null))?null:query.data??null,error:path===null?null:error,
    pending:path!==null&&query.isFetching,stale:!freshContent&&error!==null&&query.data!==undefined,
    reload:()=>{void query.refetch();}};
}
