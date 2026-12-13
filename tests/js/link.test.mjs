import { test } from "node:test";
import assert from "node:assert/strict";
import "../../src/remote/assets/relay.js";
import "../../src/remote/assets/link.js";

const link = globalThis.HelmLink;
const noise = globalThis.HelmNoise;
const MIB = 1024 * 1024;

const filled = (length, value) => new Uint8Array(length).fill(value);

test("a QR fragment gives the pairing id and key", () => {
  const id = filled(16, 7);
  const key = filled(32, 9);
  const code = link.parsePairing(`#p=${noise.encodeBase64url(id)}.${noise.encodeBase64url(key)}`);
  assert.deepEqual(code, { id, key });
});

test("a fragment that is no pairing code gives nothing", () => {
  const id = noise.encodeBase64url(filled(16, 1));
  const shortKey = noise.encodeBase64url(filled(31, 1));
  for (const hash of ["", "#/pane/3", `#p=${id}`, `#p=${id}.${shortKey}`, `#p=${id}.a`, `#p=${id}.${id}!`]) {
    assert.equal(link.parsePairing(hash), null, hash);
  }
});

test("a chunk is the binary kind, then its req big-endian, then the bytes", () => {
  const frame = link.chunkFrame(0x01020304, Uint8Array.of(42, 43));
  assert.deepEqual([...frame], [noise.BINARY, 1, 2, 3, 4, 42, 43]);
  const { req, bytes } = link.splitChunk(frame.subarray(1));
  assert.equal(req, 0x01020304);
  assert.deepEqual([...bytes], [42, 43]);
});

test("a file is acknowledged once per MiB received, never more than one chunk late", () => {
  const chunk = filled(60 * 1024, 1);
  const file = link.incomingFile("image/png", 5 * MIB);
  let acked = 0;
  let acks = 0;
  while (file.received < file.size) {
    const received = file.push(chunk.subarray(0, Math.min(chunk.length, file.size - file.received)));
    assert.ok(file.received - acked < MIB + chunk.length);
    if (received === null) continue;
    assert.ok(received - acked >= MIB);
    acked = received;
    acks += 1;
  }
  assert.equal(acks, 4);
});

test("a file's chunks become one blob of its type, in order", async () => {
  const file = link.incomingFile("text/plain; charset=utf-8", 6);
  file.push(new TextEncoder().encode("hel"));
  file.push(new TextEncoder().encode("lo!"));
  const blob = file.blob();
  assert.equal(blob.type, "text/plain; charset=utf-8");
  assert.equal(await blob.text(), "hello!");
});
