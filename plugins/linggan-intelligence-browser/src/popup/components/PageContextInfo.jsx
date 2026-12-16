import React from 'react';

export default function PageContextInfo({ scene, hint, capabilities }) {
  const available = capabilities.canCollectPrimary || capabilities.canCollectSecondary || capabilities.canBatchNotes;
  return (
    <div className="context-section">
      <div className="context-card">
        <p className="context-scene">{scene}</p>
        {!available && <p className="context-hint">{hint}</p>}
      </div>
    </div>
  );
}
