export function unwrapCompatResponseData(result, fallback) {
  if (result && typeof result === 'object' && !Array.isArray(result)) {
    if (Object.prototype.hasOwnProperty.call(result, 'data')) {
      return result.data;
    }
    if (typeof result.success === 'boolean') {
      return fallback;
    }
  }
  return result;
}
