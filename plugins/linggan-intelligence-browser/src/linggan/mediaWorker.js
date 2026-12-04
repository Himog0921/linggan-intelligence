import { PUBLIC_BROWSER_ORIGIN } from './browserConfig.js';
import { browserConnection } from './browserConnection.js';
import { localMediaOutbox, localProducerOutbox } from './localProducerOutbox.js';
import { flushMediaOutboxInExecutionContext } from './mediaTransferRuntime.js';
import { registerMediaWorkerPort } from './mediaWorkerChannel.js';
const mediaOutbox = {
  dueById: (...args) => localMediaOutbox.dueById(...args),
  due: (...args) => localMediaOutbox.due(...args),
  markInFlight: (...args) => localMediaOutbox.markInFlight(...args),
  acknowledge: (...args) => localMediaOutbox.acknowledge(...args),
  retry: (...args) => localMediaOutbox.retry(...args),
  checkpointUploadSession: (...args) => localMediaOutbox.checkpointUploadSession(...args),
  terminal: (...args) => localMediaOutbox.terminal(...args),
  producerDependency: (submissionId) => localProducerOutbox.get(submissionId),
};

registerMediaWorkerPort({
  runtime: chrome.runtime,
  processMedia: async ({ preferredUploadId, installationCredential }) => flushMediaOutboxInExecutionContext({
    outbox: mediaOutbox,
    preferredUploadId,
    installKey: PUBLIC_BROWSER_ORIGIN ? (await browserConnection())?.installKey : undefined,
    installationCredential,
  }),
});
