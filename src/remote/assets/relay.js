// The phone's end of the relay channel (specs/relay.md §4): Noise NNpsk0_25519_AESGCM_SHA256 as
// initiator over WebCrypto, plus the stream opening and the transport plaintext framing.
(() => {
  "use strict";

  const PROTOCOL = "Noise_NNpsk0_25519_AESGCM_SHA256";
  const PROLOGUE = "helm-relay-v1";
  const MAX_MESSAGE = 65535;
  const TAG_BYTES = 16;
  const KEY_BYTES = 32;
  const ID_BYTES = 16;
  const MAX_PLAINTEXT = MAX_MESSAGE - TAG_BYTES;
  const TEXT = 0;
  const BINARY = 1;
  const TEXT_FRAGMENT = 2;
  const SESSION = 1;
  const PAIRING = 2;
  const EMPTY = new Uint8Array(0);

  const subtle = globalThis.crypto.subtle;
  const encoder = new TextEncoder();

  const concat = (...parts) => {
    const out = new Uint8Array(parts.reduce((total, part) => total + part.length, 0));
    let at = 0;
    for (const part of parts) {
      out.set(part, at);
      at += part.length;
    }
    return out;
  };

  const sha256 = async (bytes) => new Uint8Array(await subtle.digest("SHA-256", bytes));

  const hmac = async (key, bytes) => {
    const hmacKey = await subtle.importKey("raw", key, { name: "HMAC", hash: "SHA-256" }, false, ["sign"]);
    return new Uint8Array(await subtle.sign("HMAC", hmacKey, bytes));
  };

  async function hkdf(chainingKey, inputKeyMaterial, count) {
    const tempKey = await hmac(chainingKey, inputKeyMaterial);
    const outputs = [];
    let previous = EMPTY;
    for (let index = 1; index <= count; index++) {
      previous = await hmac(tempKey, concat(previous, Uint8Array.of(index)));
      outputs.push(previous);
    }
    return outputs;
  }

  const aesKey = (raw) => subtle.importKey("raw", raw, "AES-GCM", false, ["encrypt", "decrypt"]);

  const nonce = (counter) => {
    const iv = new Uint8Array(12);
    new DataView(iv.buffer).setBigUint64(4, counter);
    return iv;
  };

  const seal = async (key, counter, ad, plaintext) =>
    new Uint8Array(await subtle.encrypt({ name: "AES-GCM", iv: nonce(counter), additionalData: ad }, key, plaintext));

  const open = async (key, counter, ad, ciphertext) =>
    new Uint8Array(await subtle.decrypt({ name: "AES-GCM", iv: nonce(counter), additionalData: ad }, key, ciphertext));

  async function ephemeralKeys(fixed) {
    if (fixed) {
      const jwk = { kty: "OKP", crv: "X25519", d: encodeBase64url(fixed.privateKey), x: encodeBase64url(fixed.publicKey) };
      const privateKey = await subtle.importKey("jwk", jwk, { name: "X25519" }, false, ["deriveBits"]);
      return { privateKey, publicKey: fixed.publicKey };
    }
    const pair = await subtle.generateKey({ name: "X25519" }, false, ["deriveBits"]);
    return { privateKey: pair.privateKey, publicKey: new Uint8Array(await subtle.exportKey("raw", pair.publicKey)) };
  }

  async function dh(privateKey, publicBytes) {
    const remote = await subtle.importKey("raw", publicBytes, { name: "X25519" }, false, []);
    return new Uint8Array(await subtle.deriveBits({ name: "X25519", public: remote }, privateKey, 256));
  }

  // WebCrypto may settle out of order: chaining keeps nonces in call order, and a failure poisons the rest.
  function inOrder(key, crypt) {
    let counter = 0n;
    let tail = Promise.resolve();
    return (bytes) => (tail = tail.then(() => crypt(key, counter++, EMPTY, bytes)));
  }

  function initiator({ psk, prologue, ephemeral }) {
    let h = encoder.encode(PROTOCOL);
    let chainingKey = h;
    let key = null;
    let counter = 0n;
    let ownEphemeral = null;
    let transportKeys = null;

    const mixHash = async (bytes) => {
      h = await sha256(concat(h, bytes));
    };
    const mixKey = async (inputKeyMaterial) => {
      const [nextChainingKey, nextKey] = await hkdf(chainingKey, inputKeyMaterial, 2);
      chainingKey = nextChainingKey;
      key = await aesKey(nextKey);
      counter = 0n;
    };
    const mixKeyAndHash = async (inputKeyMaterial) => {
      const [nextChainingKey, hashed, nextKey] = await hkdf(chainingKey, inputKeyMaterial, 3);
      chainingKey = nextChainingKey;
      await mixHash(hashed);
      key = await aesKey(nextKey);
      counter = 0n;
    };
    const encryptAndHash = async (plaintext) => {
      const ciphertext = await seal(key, counter++, h, plaintext);
      await mixHash(ciphertext);
      return ciphertext;
    };
    const decryptAndHash = async (ciphertext) => {
      const plaintext = await open(key, counter++, h, ciphertext);
      await mixHash(ciphertext);
      return plaintext;
    };

    return {
      async writeMessage1(payload = EMPTY) {
        ownEphemeral = await ephemeralKeys(ephemeral);
        await mixHash(prologue);
        await mixKeyAndHash(psk);
        await mixHash(ownEphemeral.publicKey);
        await mixKey(ownEphemeral.publicKey);
        return concat(ownEphemeral.publicKey, await encryptAndHash(payload));
      },
      async readMessage2(message) {
        if (message.length < KEY_BYTES + TAG_BYTES) throw new Error("noise: message 2 too short");
        const remoteEphemeral = message.subarray(0, KEY_BYTES);
        await mixHash(remoteEphemeral);
        await mixKey(remoteEphemeral);
        await mixKey(await dh(ownEphemeral.privateKey, remoteEphemeral));
        const payload = await decryptAndHash(message.subarray(KEY_BYTES));
        const [sendKey, receiveKey] = await hkdf(chainingKey, EMPTY, 2);
        transportKeys = { send: await aesKey(sendKey), receive: await aesKey(receiveKey) };
        return payload;
      },
      transport() {
        if (!transportKeys) throw new Error("noise: handshake not finished");
        const sealNext = inOrder(transportKeys.send, seal);
        return {
          encrypt(plaintext) {
            if (plaintext.length > MAX_PLAINTEXT) return Promise.reject(new RangeError("noise: plaintext too long"));
            return sealNext(plaintext);
          },
          decrypt: inOrder(transportKeys.receive, open),
        };
      },
    };
  }

  const frame = (kind, payload) => concat(Uint8Array.of(kind), payload);

  function unframe(plaintext) {
    if (!plaintext.length) throw new Error("relay: empty frame");
    return { kind: plaintext[0], payload: plaintext.subarray(1) };
  }

  function textFrames(text) {
    const bytes = encoder.encode(text);
    const pieceBytes = MAX_PLAINTEXT - 1;
    const frames = [];
    let at = 0;
    for (; bytes.length - at > pieceBytes; at += pieceBytes) {
      frames.push(frame(TEXT_FRAGMENT, bytes.subarray(at, at + pieceBytes)));
    }
    frames.push(frame(TEXT, bytes.subarray(at)));
    return frames;
  }

  function reader() {
    const decoder = new TextDecoder("utf-8", { fatal: true });
    let pieces = [];
    return {
      push(plaintext) {
        const { kind, payload } = unframe(plaintext);
        if (kind === BINARY) return { binary: payload };
        if (kind === TEXT_FRAGMENT) {
          pieces.push(payload);
          return null;
        }
        if (kind !== TEXT) throw new Error(`relay: unknown frame kind ${kind}`);
        const text = decoder.decode(concat(...pieces, payload));
        pieces = [];
        return { text };
      },
    };
  }

  function checkId(id) {
    if (id.length !== ID_BYTES) throw new RangeError(`relay: an id is ${ID_BYTES} bytes`);
  }

  function opening(kind, id, message1) {
    if (kind !== SESSION && kind !== PAIRING) throw new RangeError(`relay: unknown opening kind ${kind}`);
    checkId(id);
    return concat(Uint8Array.of(kind), id, message1);
  }

  function prologue(roomIdHex, id) {
    checkId(id);
    return concat(encoder.encode(PROLOGUE), encoder.encode(roomIdHex), id);
  }

  function encodeBase64url(bytes) {
    return btoa(String.fromCharCode(...bytes)).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
  }

  function decodeBase64url(text) {
    return Uint8Array.from(atob(text.replace(/-/g, "+").replace(/_/g, "/")), (char) => char.charCodeAt(0));
  }

  globalThis.HelmNoise = Object.freeze({
    TEXT,
    BINARY,
    TEXT_FRAGMENT,
    SESSION,
    PAIRING,
    MAX_PLAINTEXT,
    initiator,
    frame,
    unframe,
    textFrames,
    reader,
    opening,
    prologue,
    encodeBase64url,
    decodeBase64url,
  });
})();
