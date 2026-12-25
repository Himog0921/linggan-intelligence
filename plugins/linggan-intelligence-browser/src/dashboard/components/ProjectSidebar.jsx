import React, { useState } from 'react';

export default function ProjectSidebar({
  projects = [],
  activeProject,
  smartFilter,
  counts = {},
  resumableRuns = [],
  onSelectProject,
  onSelectSmartFilter,
  onCreateProject,
  onDeleteProject,
  onDismissResume,
}) {
  const [newName, setNewName] = useState('');
  const [creating, setCreating] = useState(false);

  const handleSubmit = async (e) => {
    e.preventDefault();
    const trimmed = newName.trim();
    if (!trimmed || creating) return;
    setCreating(true);
    try {
      await onCreateProject(trimmed);
      setNewName('');
    } finally {
      setCreating(false);
    }
  };

  return (
    <aside className="ux-project-sidebar" aria-label="项目与视图">
      <div className="ux-sidebar-group">
        <div className="ux-sidebar-heading">视图</div>
        {[
          { id: 'all', label: '全部作品', count: counts.all },
          { id: 'high_collect', label: '高藏赞比', count: counts.highCollect },
          { id: 'high_comment', label: '高评赞比', count: counts.highComment },
          { id: 'comments_complete', label: '评论完整', count: counts.commentsComplete },
          { id: 'gaps', label: '有缺口', count: counts.gaps },
          { id: 'seed', label: '仅摘要', count: counts.seed },
          { id: 'pending_media', label: '待下媒体', count: counts.pendingMedia },
          { id: 'browse_radar', label: '浏览暂存箱', count: counts.radar },
        ].map((item) => (
          <button
            key={item.id}
            type="button"
            className={`ux-sidebar-item${smartFilter === item.id && activeProject === 'all' ? ' is-active' : ''}`}
            onClick={() => {
              onSelectProject('all');
              onSelectSmartFilter(item.id);
            }}
          >
            <span>{item.label}</span>
            <strong className="ux-num">{item.count ?? 0}</strong>
          </button>
        ))}
      </div>

      <div className="ux-sidebar-group">
        <div className="ux-sidebar-heading">项目</div>
        <button
          type="button"
          className={`ux-sidebar-item${activeProject === 'unassigned' ? ' is-active' : ''}`}
          onClick={() => {
            onSelectSmartFilter('all');
            onSelectProject('unassigned');
          }}
        >
          <span>未分组</span>
          <strong className="ux-num">{counts.unassigned ?? 0}</strong>
        </button>
        {projects.map((project) => (
          <div key={project.projectId} className={`ux-sidebar-item-row${activeProject === project.projectId ? ' is-active' : ''}`}>
            <button
              type="button"
              className="ux-sidebar-item-main"
              onClick={() => {
                onSelectSmartFilter('all');
                onSelectProject(project.projectId);
              }}
            >
              <span className="ux-project-dot" style={{ background: project.color || '#3bb8d8' }} />
              <span className="ux-sidebar-label">{project.name}</span>
              <strong className="ux-num">{counts.byProject?.[project.projectId] ?? 0}</strong>
            </button>
            <button
              type="button"
              className="ux-sidebar-del"
              title={`删除 ${project.name}`}
              onClick={() => onDeleteProject(project)}
            >
              ×
            </button>
          </div>
        ))}
        <form className="ux-sidebar-create" onSubmit={handleSubmit}>
          <input
            type="text"
            placeholder="新建项目…"
            value={newName}
            onChange={(e) => setNewName(e.target.value)}
            maxLength={40}
          />
          <button type="submit" disabled={!newName.trim() || creating}>+</button>
        </form>
      </div>

      {resumableRuns.length > 0 && (
        <div className="ux-sidebar-group">
          <div className="ux-sidebar-heading">断点 ({resumableRuns.length})</div>
          {resumableRuns.map((run) => (
            <div key={run.collectionRunId} className="ux-resume-card">
              <div className="ux-resume-title">
                {run.platform === 'douyin' ? '抖音' : '小红书'} · {run.taskType === 'batchComments' ? '批量评论' : '批量作品'}
              </div>
              <div className="ux-muted ux-num">剩 {run.remainingCount}/{run.totalCount}</div>
              <div className="ux-inline-row" style={{ marginTop: 6 }}>
                {run.pageUrl && (
                  <a className="toolbar-btn primary ux-mini-btn" href={run.pageUrl} target="_blank" rel="noopener noreferrer">
                    续采
                  </a>
                )}
                <button type="button" className="toolbar-btn ux-mini-btn" onClick={() => onDismissResume(run.collectionRunId)}>
                  放弃
                </button>
              </div>
            </div>
          ))}
        </div>
      )}
    </aside>
  );
}
