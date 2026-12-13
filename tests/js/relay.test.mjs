import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import "../../src/remote/assets/relay.js";

const noise = globalThis.HelmNoise;
const vectors = JSON.parse(readFileSync(new URL("./noise_vectors.json", import.meta.url), "utf8"));
const bytes = (hex) => Uint8Array.from(hex.match(/../g) ?? [], (pair) => parseInt(pair, 16));
const hex = (data) => Buffer.from(data).toString("hex");

function phone() {
  return noise.initiator({
    psk: bytes(vectors.psk),
    prologue: bytes(vectors.prologue),
    ephemeral: {
      privateKey: bytes(vectors.initiator_ephemeral.private),
      publicKey: bytes(vectors.initiator_ephemeral.public),
    },
  });
}

async function paired() {
  const handshake = phone();
  await handshake.writeMessage1(bytes(vectors.message1.payload));
  await handshake.readMessage2(bytes(vectors.message2.bytes));
  return handshake.transport();
}

function tampered(data, at) {
  const copy = Uint8Array.from(data);
  copy[at] ^= 1;
  return copy;
}

test("message 1 is byte-identical to snow's, message 2 yields its payload", async () => {
  const handshake = phone();
  assert.equal(hex(await handshake.writeMessage1(bytes(vectors.message1.payload))), vectors.message1.bytes);
  assert.equal(hex(await handshake.readMessage2(bytes(vectors.message2.bytes))), vectors.message2.payload);
});

test("transport encrypts like snow and decrypts snow's messages", async () => {
  const transport = await paired();
  for (const { plaintext, ciphertext } of vectors.phone_to_mac) {
    assert.equal(hex(await transport.encrypt(bytes(plaintext))), ciphertext);
  }
  for (const { plaintext, ciphertext } of vectors.mac_to_phone) {
    assert.equal(hex(await transport.decrypt(bytes(ciphertext))), plaintext);
  }
});

test("concurrent encryptions settle in nonce order", async () => {
  const transport = await paired();
  const sealed = await Promise.all(vectors.phone_to_mac.map(({ plaintext }) => transport.encrypt(bytes(plaintext))));
  assert.deepEqual(sealed.map(hex), vectors.phone_to_mac.map(({ ciphertext }) => ciphertext));
});

test("a tampered message 2 is rejected", async () => {
  const handshake = phone();
  await handshake.writeMessage1();
  const message2 = bytes(vectors.message2.bytes);
  await assert.rejects(handshake.readMessage2(tampered(message2, message2.length - 1)));
  assert.throws(() => handshake.transport());
});

test("a tampered transport frame is rejected, and the channel stays dead", async () => {
  const transport = await paired();
  const [first, second] = vectors.mac_to_phone.map(({ ciphertext }) => bytes(ciphertext));
  await assert.rejects(transport.decrypt(tampered(first, 3)));
  await assert.rejects(transport.decrypt(second));
});

test("a replayed or skipped frame is rejected", async () => {
  const replay = await paired();
  const [first, second] = vectors.mac_to_phone.map(({ ciphertext }) => bytes(ciphertext));
  await replay.decrypt(first);
  await assert.rejects(replay.decrypt(first));

  const skip = await paired();
  await assert.rejects(skip.decrypt(second));
});

test("a plaintext past one Noise message is refused", async () => {
  const transport = await paired();
  await assert.rejects(transport.encrypt(new Uint8Array(noise.MAX_PLAINTEXT + 1)), RangeError);
  assert.equal((await transport.encrypt(new Uint8Array(noise.MAX_PLAINTEXT))).length, 65535);
});

test("frame and unframe carry the kind byte", () => {
  const plaintext = noise.frame(noise.BINARY, Uint8Array.of(9, 8));
  assert.deepEqual(plaintext, Uint8Array.of(1, 9, 8));
  assert.deepEqual(noise.unframe(plaintext), { kind: noise.BINARY, payload: Uint8Array.of(9, 8) });
  assert.throws(() => noise.unframe(new Uint8Array(0)));
});

test("a long text splits into fragments that read back as one text", () => {
  const text = "✓".repeat(70 * 1024);
  const frames = noise.textFrames(text);
  assert.equal(frames.length, 4);
  assert.notEqual((noise.MAX_PLAINTEXT - 1) % 3, 0, "a piece boundary cuts a 3-byte character");
  assert.ok(frames.every((plaintext) => plaintext.length <= noise.MAX_PLAINTEXT));
  assert.deepEqual(frames.map((plaintext) => plaintext[0]), [...frames.slice(1).map(() => noise.TEXT_FRAGMENT), noise.TEXT]);

  const reader = noise.reader();
  const results = frames.map((plaintext) => reader.push(plaintext));
  assert.deepEqual(results.slice(0, -1), frames.slice(1).map(() => null));
  assert.deepEqual(results.at(-1), { text });
});

test("a short text is one final frame, and binary passes through the reader", () => {
  assert.deepEqual(noise.textFrames("{}"), [Uint8Array.of(noise.TEXT, 0x7b, 0x7d)]);
  assert.deepEqual(noise.textFrames(""), [Uint8Array.of(noise.TEXT)]);
  const reader = noise.reader();
  assert.deepEqual(reader.push(Uint8Array.of(noise.BINARY, 5)), { binary: Uint8Array.of(5) });
  assert.deepEqual(reader.push(noise.textFrames("{}")[0]), { text: "{}" });
  assert.throws(() => reader.push(Uint8Array.of(7)));
});

test("opening and prologue match helm-relay's layout", async () => {
  const id = bytes(vectors.id);
  assert.equal(hex(noise.prologue(vectors.room_id, id)), vectors.prologue);
  assert.equal(hex(noise.opening(noise.PAIRING, id, bytes(vectors.message1.bytes))), vectors.pairing_opening);
  assert.throws(() => noise.opening(3, id, new Uint8Array(0)), RangeError);
  assert.throws(() => noise.prologue(vectors.room_id, id.subarray(1)), RangeError);
});

test("base64url round-trips without padding", () => {
  const data = Uint8Array.of(0xfb, 0xff, 0xbf, 0x00, 0x3e);
  assert.equal(noise.encodeBase64url(data), "-_-_AD4");
  assert.deepEqual(noise.decodeBase64url("-_-_AD4"), data);
  assert.throws(() => noise.decodeBase64url("a*b"));
});
