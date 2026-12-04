import assert from 'node:assert/strict';
import test from 'node:test';
import 'fake-indexeddb/auto';

globalThis.__LINGGAN_PUBLIC_BROWSER_ORIGIN__ = 'https://intelligence.lingganboom.fun';
const { pairBrowser } = await import('../src/linggan/browserConnection.js');
const { flushMediaOutboxInExecutionContext } = await import('../src/linggan/mediaTransferRuntime.js');

test('a public media response with an unreadable receipt retries the original session', async (context) => {
  const calls = [];
  let responseLost = true;
  const ref = crypto.randomUUID();
  context.mock.method(globalThis, 'fetch', async (url) => {
    const pathname = new URL(url).pathname;
    calls.push(pathname);
    if (pathname.endsWith('/pair')) {
      return Response.json({ installationRef: crypto.randomUUID(), stationRef: crypto.randomUUID() });
    }
    assert.equal(pathname, `/api/browser/v1/media-uploads/${ref}/finalize`);
    if (responseLost) {
      responseLost = false;
      return new Response('', { status: 200 });
    }
    return Response.json({ materialization_ref: crypto.randomUUID(), blob_sha256: 'a'.repeat(64) });
  });
  assert.equal((await pairBrowser('a'.repeat(64), { pluginVersion: '0.8.67', capabilities: [] })).success, true);
  const seen = [];
  const outbox = {
    async due() { return [{ uploadId: 'media-one', serverWorkRef: crypto.randomUUID(), claimGeneration: 1, uploadSessionRef: ref }]; },
    async markInFlight() {},
    async retry(_, reason) { seen.push(reason); },
    async acknowledge(_, receipt) { seen.push(receipt.materialization_ref); },
    async terminal() { assert.fail('An unreadable response is recoverable'); },
  };
  await flushMediaOutboxInExecutionContext({ outbox });
  await flushMediaOutboxInExecutionContext({ outbox });
  assert.equal(seen[0], 'media_upload_receipt_unconfirmed');
  assert.match(seen[1], /^[0-9a-f-]{36}$/);
  assert.deepEqual(calls.slice(1), Array(2).fill(`/api/browser/v1/media-uploads/${ref}/finalize`));
});
