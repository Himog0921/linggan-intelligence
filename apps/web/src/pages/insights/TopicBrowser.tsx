import { useCallback, useLayoutEffect, useRef, useState } from 'react';
import { useInfiniteQuery, useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useTeamSession } from '../../app/useTeamSession';
import { ActionButton } from '../../shared/ActionButton';
import { decode, obj, str } from '../../shared/decode';
import { EmptyState } from '../../shared/EmptyState';
import { InlineNotice } from '../../shared/InlineNotice';
import { IntelligenceIcon } from '../../shared/IntelligenceIcon';
import { failure, status } from './api';
import { TopicReview } from './TopicReview';
import { bookmarkTopic, readTopic, readTopics, type TopicScope, type TopicSummary } from './topicsApi';
import s from './TopicBrowser.module.css';

type Props = TopicScope & {
  selected: string | null; collection?: boolean;
  openTopic: (topic: string) => void; closeTopic: () => void;
  browseAll: () => void; returnToOriginal?: () => void;
  openSource: (profile: string) => void; lost: (error: Error) => void;
};

export function TopicBrowser(props: Props) {
  const session = useTeamSession(['insights-topics', props.domain]);
  const code = status(session.error);
  const { lost } = props;
  useLayoutEffect(() => {
    if (code === 401 && session.error) lost(session.error);
  }, [code, lost, session.error]);
  let member: string | null = null;
  if (session.isSuccess) {
    try { member = decode(session.data, row => str(obj(row, 'member'), 'ref')); }
    catch { /* Show the same unavailable state as a failed session read. */ }
  }
  if (session.isPending) return <p className={s.muted} role="status">正在核对选题访问权限…</p>;
  if (!member) return <InlineNotice action={code === 401 ? <a href="/login">重新登录</a> :
    <ActionButton onClick={() => void session.refetch()}>重试</ActionButton>}>
    暂时无法核对选题访问权限。
  </InlineNotice>;
  return <Topics key={JSON.stringify([member, props.domain])} member={member} {...props}/>;
}

function Topics({ member, domain, profile, selected, openTopic, closeTopic, browseAll, returnToOriginal, openSource, lost, collection = false }:
  Props & { member: string }) {
  const client = useQueryClient();
  const [saved, setSaved] = useState(collection);
  const [listGeneration, setListGeneration] = useState(0);
  const [notice, setNotice] = useState<{ topic: string; message: string } | null>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const lastTopic = useRef<string | null>(null);
  const wasSelected = useRef(false);
  const base = ['insights', 'topics', member, domain] as const;
  const key = [...base, 'list', profile, saved, listGeneration] as const;
  const [search, setSearch] = useState('');
  const list = useInfiniteQuery({
    queryKey: key, queryFn: ({ pageParam, signal }) => readTopics({ domain, profile }, saved, pageParam, signal),
    initialPageParam: null as string | null, getNextPageParam: page => page.next,
    retry: false, gcTime: 0, networkMode: 'always', refetchInterval: 60000,
  });
  const pageStale = [403, 404, 409, 422].some(code => status(list.error) === code);
  const items = list.data && !pageStale ? list.data.pages.flatMap(page => page.items) : [];
  const needle = search.trim().toLowerCase();
  const displayed = items.filter(topic => (!saved || topic.bookmarked) &&
    [topic.decision, topic.scope, topic.reader, topic.scene].some(text => text.toLowerCase().includes(needle)));
  const active = selected ?? displayed[0]?.ref;
  const topicKey = [...base, 'detail', active] as const;
  const detail = useQuery({
    queryKey: topicKey, queryFn: ({ signal }) => readTopic(active!, domain, signal),
    enabled: !!active, retry: false, gcTime: 0, networkMode: 'always', refetchInterval: 60000,
  });

  useLayoutEffect(() => {
    if (selected) {
      lastTopic.current = selected;
      wasSelected.current = true;
      return;
    }
    if (!wasSelected.current || list.isPending) return;
    wasSelected.current = false;
    const trigger = Array.from(document.querySelectorAll<HTMLButtonElement>('[data-topic-choice]'))
      .find(button => button.dataset.topicChoice === lastTopic.current);
    (trigger ?? heading.current)?.focus();
  }, [list.isPending, selected]);

  const sessionLost = status(list.error) === 401 ? list.error : status(detail.error) === 401 ? detail.error : null;
  useLayoutEffect(() => { if (sessionLost) lost(sessionLost); }, [lost, sessionLost]);

  const bookmark = useMutation({
    mutationFn: bookmarkTopic, networkMode: 'always',
    onSuccess: (bookmarked, topic) => {
      client.setQueryData<typeof detail.data>([...base, 'detail', topic.ref], data =>
        data ? { ...data, bookmarked } : undefined);
      client.setQueriesData<typeof list.data>({ queryKey: [...base, 'list'] }, data => data && {
        ...data, pages: data.pages.map(page => ({
          ...page, items: page.items.map(item => item.ref === topic.ref ? { ...item, bookmarked } : item),
        })),
      });
      setNotice({ topic: topic.ref, message: bookmarked ? '已加入本人选题收藏。' : '已取消本人选题收藏。' });
      void client.invalidateQueries({ queryKey: [...base, 'list'] });
    },
    onError: (error, topic) => {
      if (status(error) === 401) lost(error);
      if ([403, 404, 409].some(code => status(error) === code)) {
        void client.invalidateQueries({ queryKey: base });
      }
      setNotice({ topic: topic.ref, message: failure(error) });
    },
  });

  function toggle(topic: TopicSummary) {
    setNotice(null);
    bookmark.mutate(topic);
  }
  const refresh = useCallback(() => {
    void client.invalidateQueries({ queryKey: ['insights', 'topics', member, domain] });
  }, [client, member, domain]);
  const reportAccess = useCallback((error: Error) => {
    if (status(error) === 401) lost(error);
    else if ([403, 404, 409].some(code => status(error) === code)) refresh();
  }, [lost, refresh]);

  if (sessionLost) return null;
  const showRail = !selected || !!list.data;
  return <section className={s.browser}>
    <div className={showRail && active ? s.split : undefined} data-selected={!!selected}>
      {showRail && <aside className={s.rail}>
        <header className={s.intro}>
          <div>
            <h2 ref={heading} tabIndex={-1}>{profile ? '这篇作品的相关选题' : '选题'}</h2>
            <p>从研究中找切口，选好讲法和材料后开个人写案。</p>
          </div>
          <div className={s.toolbar}>
            {!selected && returnToOriginal && <ActionButton variant="quiet" onClick={returnToOriginal}>返回原作</ActionButton>}
            {profile && <ActionButton variant="quiet" onClick={browseAll}>浏览本领域选题</ActionButton>}
            {!collection && <ActionButton aria-pressed={saved} variant={saved ? 'ink' : 'outline'} disabled={bookmark.isPending}
              onClick={() => { setNotice(null); setSaved(value => !value); if (selected) closeTopic(); }}>我的选题收藏</ActionButton>}
          </div>
        </header>
        <input type="search" aria-label="搜索已读选题" placeholder="搜索已读选题、读者或场景"
          className={s.search} value={search} onChange={event => setSearch(event.target.value)}/>
        {list.isPending && <p className={s.muted} role="status">正在读取选题…</p>}
        {list.isError && <InlineNotice action={<ActionButton onClick={() => {
          if (pageStale) setListGeneration(value => value + 1);
          else if (list.isFetchNextPageError) void list.fetchNextPage();
          else void list.refetch();
        }}>{pageStale ? '刷新选题首屏' : '重试选题'}</ActionButton>}>{failure(list.error)}</InlineNotice>}
        {notice && notice.topic !== active && <InlineNotice>{notice.message}</InlineNotice>}
        {list.isSuccess && !!needle && !displayed.length && <p className={s.muted}>已读选题中暂无匹配结果。</p>}
        {list.isSuccess && !needle && !displayed.length && !list.hasNextPage && <EmptyState kind="no_material"
          title={saved ? '当前范围没有本人选题收藏' : profile ? '这篇作品暂无可查看的选题' : '当前领域暂无可查看的选题'}
          action={saved ? <ActionButton onClick={() => setSaved(false)}>浏览选题</ActionButton>
            : profile ? <ActionButton onClick={browseAll}>浏览本领域选题</ActionButton> : undefined}/>}
        <ul className={s.grid}>
          {displayed.map(topic => <li key={topic.ref} className={s.card} data-active={active === topic.ref}>
            <span className={s.muted}>{topic.status === 'archived' ? '已归档' : topic.onHold ? '暂缓动笔' :
              topic.leadSource === 'reader' ? '读者原话' : topic.leadSource === 'original' ? '原作' : '研究选题'}</span>
            <h3><button type="button" data-topic-choice={topic.ref}
              aria-label={selected === topic.ref ? '当前选题《' + topic.decision + '》' : undefined}
              aria-current={active === topic.ref ? 'true' : undefined} className={s.cardLink} onClick={() => {
              setNotice(null); openTopic(topic.ref);
            }}>{topic.decision}</button></h3>
            <p>{topic.scene}</p>
            <div className={s.cardActions}>
              <ActionButton size="compact" variant="quiet" aria-label={`${topic.bookmarked ? '取消收藏选题' : '收藏选题'}《${topic.decision}》`}
                aria-pressed={topic.bookmarked} busy={bookmark.isPending && bookmark.variables?.ref === topic.ref}
                disabled={bookmark.isPending} onClick={() => toggle(topic)}>
                {topic.bookmarked ? '已收藏' : '收藏'}
              </ActionButton>
            </div>
          </li>)}
        </ul>
        {!list.isError && list.hasNextPage && <ActionButton busy={list.isFetchingNextPage}
          onClick={() => void list.fetchNextPage()}>继续浏览选题</ActionButton>}
      </aside>}
      {active && <div className={s.reading}>
        {selected && <nav className={s.toolbar} aria-label="选题导航">
          <ActionButton variant="quiet" size="compact" onClick={closeTopic}><IntelligenceIcon name="prev" size={16}/>返回选题列表</ActionButton>
          {returnToOriginal && <ActionButton variant="quiet" size="compact" onClick={returnToOriginal}>返回原作</ActionButton>}
        </nav>}
        {detail.isPending && <p className={s.muted} role="status">正在读取选题…</p>}
        {detail.isError && <InlineNotice action={<ActionButton onClick={() => void detail.refetch()}>重新核对</ActionButton>}>
          {failure(detail.error)}
        </InlineNotice>}
        {detail.data && !detail.isError && <TopicReview key={active} topic={detail.data} member={member} focused={!!selected}
          mark={() => toggle(detail.data)} marking={bookmark.isPending} notice={notice?.topic === active ? notice.message : null}
          openSource={openSource} openTopic={openTopic} onLost={reportAccess} refresh={refresh}/>}
      </div>}
    </div>
  </section>;
}
