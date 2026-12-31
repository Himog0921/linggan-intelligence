import { useIsMutating, useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { changeWritingAssets, getWritingAssets, type Asset, type AssetKey } from './assetsApi';
import { importLocalAssets } from './legacyAssets';

export function useWritingAssets(member?: string, domain?: string) {
  const client = useQueryClient();
  const queryKey = ['writing',member,'assets',domain] as const;
  const enabled = !!member && !!domain;
  const query = useQuery({
    queryKey, enabled, gcTime:0, retry:false,
    queryFn: async ({signal}) => {
      const current = await getWritingAssets(domain!,signal);
      signal.throwIfAborted();
      return importLocalAssets(member!,domain!,current);
    },
  });
  const mutation = useMutation({
    mutationKey: queryKey,
    mutationFn: async (command: { action:'put' | 'remove'; items:(Asset | AssetKey)[] }) => {
      await client.cancelQueries({queryKey});
      return changeWritingAssets(domain!,command.action,command.items);
    },
    onSuccess: items => client.setQueryData(queryKey,{items,importFailed:!!query.data?.importFailed}),
  });
  const busy = useIsMutating({mutationKey:queryKey}) > 0;
  async function save(action: 'put' | 'remove', items: (Asset | AssetKey)[]) {
    if (!enabled || busy || query.isPending) return false;
    try { await mutation.mutateAsync({action,items}); return true; }
    catch { return false; }
  }
  return {
    items:query.data?.items ?? [], isPending: enabled && query.isPending, error:query.isError, busy,
    importFailed:!!query.data?.importFailed, retry:() => { void query.refetch(); },
    put:(item:Asset) => save('put',[item]),
    putMany:(items:Asset[]) => save('put',items),
    remove:(kind:Asset['kind'],key:string) => save('remove',[{kind,key}]),
  };
}
