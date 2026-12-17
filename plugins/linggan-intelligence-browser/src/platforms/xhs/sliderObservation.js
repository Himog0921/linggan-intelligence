import { LINGGAN_RUNTIME_ACTION } from '../../linggan/runtimeActions.js';

// Share one event between the claim check and repeated checks during collection.
// Never infer an installation cooldown from note text or a generic login dialog.
let currentSlider = null;
export function xhsSliderObservation(doc) {
  const shown = selector => {
    const el = doc?.querySelector?.(selector);
    return el?.getBoundingClientRect?.().width > 0 && el.getBoundingClientRect().height > 0
      && (el.checkVisibility?.({ checkOpacity: true, checkVisibilityCSS: true }) ?? true);
  };
  if (!shown('img[alt="滑块验证码背景"]') || !shown('img[alt="拼图块"]')
      || !shown('[aria-label="拖动滑块"],button[title="拖动滑块"]')) {
    currentSlider = null;
    return null;
  }
  currentSlider ??= { riskSignalId: crypto.randomUUID(), detectorVersion: 'xhs-slider.v1' };
  return currentSlider;
}

export function stopForXhsSlider(doc, send = message => chrome.runtime.sendMessage(message)) {
  const event = xhsSliderObservation(doc);
  if (!event) return false;
  if (!event.sent) {
    event.sent = true;
    void Promise.resolve().then(() => send({
      action: LINGGAN_RUNTIME_ACTION.REPORT_XHS_SLIDER, riskSignalId: event.riskSignalId,
    })).catch(() => {});
  }
  return true;
}
