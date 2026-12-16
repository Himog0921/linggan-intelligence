import { PUBLIC_BROWSER_ORIGIN } from './browserConfig.js';

// Local collectors persist their observations before reaching this delivery boundary.
// Station tasks always use their original task spec and receipt chain.
export async function dispatchCapture(taskSpec, send, {
  publicBuild = Boolean(PUBLIC_BROWSER_ORIGIN), sync,
} = {}) {
  if (taskSpec?.source === 'scheduled') return send();
  if (!publicBuild) {
    const enabled = sync ?? (await chrome.storage.local.get('manualDelivery')).manualDelivery;
    if (enabled === true) {
      try {
        return await send();
      } catch (error) {
        return { delivery: 'rejected', message: String(error?.message || error) };
      }
    }
  }
  return { delivery: 'local' };
}
