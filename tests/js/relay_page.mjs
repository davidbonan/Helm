// The phone page's link opened on a QR's URL against a real relay (tests/it/relay_e2e.rs): prints `open` once its
// session is up, else `unpaired <reason>`. Node gives WebSocket and WebCrypto; the rest of the browser is shimmed.
const [, , pageUrl] = process.argv;
const TIMEOUT_MS = 10000;

globalThis.location = new URL(pageUrl);
globalThis.history = { replaceState() {} };
globalThis.document = { visibilityState: "visible", querySelector: () => null };
globalThis.indexedDB = memoryIndexedDb();

await import("../../src/remote/assets/relay.js");
await import("../../src/remote/assets/link.js");

const link = globalThis.HelmLink.open();
const finish = (outcome) => {
  console.log(outcome);
  process.exit(0);
};
link.onopen = () => finish("open");
link.onunpaired = (reason) => finish(`unpaired ${reason}`);
setTimeout(() => finish("timeout"), TIMEOUT_MS);
link.connect();

function memoryIndexedDb() {
  const records = new Map();
  const later = (callback) => setTimeout(callback, 0);
  const transaction = () => {
    const pending = {};
    const settle = (result) => {
      const request = { result };
      later(() => pending.oncomplete?.());
      return request;
    };
    pending.objectStore = () => ({
      get: (key) => settle(records.get(key)),
      put: (value, key) => settle(records.set(key, value) && key),
      delete: (key) => settle(records.delete(key) && undefined),
    });
    return pending;
  };
  const db = { createObjectStore() {}, transaction };
  return {
    open() {
      const request = { result: db };
      later(() => {
        request.onupgradeneeded?.();
        request.onsuccess?.();
      });
      return request;
    },
  };
}
