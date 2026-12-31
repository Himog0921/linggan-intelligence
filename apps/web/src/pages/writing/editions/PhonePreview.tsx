import { useState } from 'react';
import { authorOrUnknown } from '../../../shared/formatting';
import { quantity } from '../../insights/model';
import type { Note } from '../../insights/api';
import type { Library } from '../library/useLibrary';
import { StudioIcon as Icon } from '../StudioIcon';
import { Preview } from './Preview';
import type { Art } from './graphics';
import s from './Editions.module.css';

function PeerCard({ note }: { note: Note }) {
  const [failed, setFailed] = useState(false);
  return <div className={s.xhsCard}>
    {!failed && note.cover
      ? <img src={note.cover} alt={note.title || '同行封面'} onError={() => setFailed(true)} />
      : <div className={s.missing}>封面暂不可用</div>}
    <div className={s.xhsCardBody}>
      <div className={s.xhsCardTitle}>{note.title || '标题待补'}</div>
      <div className={s.xhsCardFoot}><span>同行参考</span><span title={quantity(note.likes, true) ?? undefined}>♡ {quantity(note.likes)}</span></div>
    </div>
  </div>;
}

function Discovery({ title, account, library, cover }: { title: string; account?: string; library?: Library; cover: Art }) {
  const feed = library?.feed;
  const peers = feed?.notes.filter(n => !n.own && n.cover).slice(0, 3) ?? [];
  return <>
    <div className={s.xhsFeedPhone}>
      <div className={s.xhsFeedTop}><span>关注</span><b>发现</b><span>附近</span></div>
      <div className={s.xhsFeedGrid}>
        <div className={s.xhsCard + ' ' + s.mine}>
          <span className={s.mineTag}>我的封面</span>
          <Preview art={cover} />
          <div className={s.xhsCardBody}>
            <div className={s.xhsCardTitle}>{title || '未填标题'}</div>
            <div className={s.xhsCardFoot}><span>{authorOrUnknown(account)}</span><span>♡ 测眼缘</span></div>
          </div>
        </div>
        {peers.map(note => <PeerCard key={note.ref + note.evaluation} note={note} />)}
      </div>
      {peers.length < 3 && <p className={s.hint} role="status">
        {feed?.works.isFetching ? '正在读取同行作品…' : feed?.works.isError ? <>
          同行作品加载失败。<button className={s.text} onClick={() => void feed.works.refetch()}>重新读取</button>
        </> : feed?.works.hasNextPage ?
          <button className={s.text} onClick={() => void feed.works.fetchNextPage()}>继续查找有封面的同行作品</button>
          : '当前可见的同行封面不足三篇。'}
      </p>}
    </div>
    <p className={s.hint}>对比你的封面大字与标题，在双列信息流里够不够抓眼？</p>
  </>;
}

export function PhonePreview({ pages, title, body, tags, library, current, select }: {
  pages: (Art | null)[]; title: string; body: string; tags: string; library?: Library; current: number; select: (index: number) => void;
}) {
  const [mode, setMode] = useState<'detail' | 'feed'>('detail');
  const page = pages[current];
  const account = library?.account?.name;
  return <div className={s.previewleft}>
    <div className={s.previewToggle} role="group" aria-label="效果预览">
      <button aria-pressed={mode === 'detail'} onClick={() => setMode('detail')}><Icon name="phone" />笔记详情页</button>
      <button aria-pressed={mode === 'feed'} onClick={() => { library?.openFeed(true); setMode('feed'); }}><Icon name="grid" />发现页双列测眼缘</button>
    </div>
    {mode === 'detail' ? <article className={s.post}>
      <div className={s.author}><i>{account?.[0] || '·'}</i><span>{account || '待选账号'}</span><small>小红书 · 效果预览</small></div>
      <div className={s.postpic}>
        {pages.length > 1 && <button aria-label="上一张" onClick={() => select((current + pages.length - 1) % pages.length)}><Icon name="left" /></button>}
        {page ? <Preview art={page} /> : <div className={s.missing}>原段已不可用，请重新拆页或移除本页。</div>}
        {pages.length > 1 && <button aria-label="下一张" onClick={() => select((current + 1) % pages.length)}><Icon name="right" /></button>}
      </div>
      <div className={s.dots}>
        {pages.map((_, i) => <button key={i} aria-label={'第 ' + (i + 1) + ' 张'} aria-pressed={i === current} onClick={() => select(i)} />)}
      </div>
      <h3>{title || '（未填标题）'}</h3><p>{body || '（未填正文）'}</p>
      <div className={s.tagshow}>{tags}</div>
    </article> : <Discovery library={library} title={title} account={account} cover={pages[0]!} />}
  </div>;
}
