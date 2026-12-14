// The phone page's line to the Mac (specs/relay.md §8.2): on the LAN its WebSocket and HTTP routes, through the
// relay an end-to-end encrypted channel (relay.js). The page picks by path and talks to the link only.
(() => {
  "use strict";

  const RELAY_PATH = /^\/r\/([0-9a-f]+)\/?$/;
  const PAIRING_FRAGMENT = /^#p=([A-Za-z0-9_-]+)\.([A-Za-z0-9_-]+)$/;
  const VERSIONED_BASE = /\/_v\/([^/]+)\/$/;
  const RECONNECT_MS = 1500;
  // The Mac pings every 3 s: a socket silent for this long is dead, whatever its readyState says.
  const SILENT_MS = 10000;
  const SILENCE_CHECK_MS = 2000;
  const ID_BYTES = 16;
  const KEY_BYTES = 32;
  const REQ_BYTES = 4;
  // The Mac sends at most 4 MiB past the last acknowledgement.
  const ACK_EVERY = 1024 * 1024;
  const UPLOAD_CHUNK = 60 * 1024;
  const SEND_BUFFER = 1024 * 1024;
  const DRAIN_MS = 20;
  const REPLIES = new Set(["files", "file_head", "file_end", "uploaded", "error"]);
  const DB_NAME = "helm";
  const DEVICES = "devices";
  const RELOADED_KEY = "helm.reloadedFor";

  const failure = (status) => Object.assign(new Error(`request failed: ${status}`), { status });
  const isHidden = () => document.visibilityState === "hidden";
  const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

  const fromHex = (text) => Uint8Array.from(text.match(/../g) ?? [], (pair) => parseInt(pair, 16));

  function parsePairing(hash) {
    const match = PAIRING_FRAGMENT.exec(hash);
    if (!match) return null;
    try {
      const id = HelmNoise.decodeBase64url(match[1]);
      const key = HelmNoise.decodeBase64url(match[2]);
      return id.length === ID_BYTES && key.length === KEY_BYTES ? { id, key } : null;
    } catch (_) {
      return null;
    }
  }

  // A file arriving in chunks: what it holds so far, and when the Mac must hear how far it got.
  function incomingFile(contentType, size) {
    const parts = [];
    let received = 0;
    let acked = 0;
    return {
      size,
      get received() {
        return received;
      },
      // The count to acknowledge, or null while the last acknowledgement still covers it.
      push(bytes) {
        parts.push(bytes);
        received += bytes.length;
        if (received - acked < ACK_EVERY) return null;
        acked = received;
        return received;
      },
      blob: () => new Blob(parts, { type: contentType }),
    };
  }

  function splitChunk(payload) {
    const req = new DataView(payload.buffer, payload.byteOffset, REQ_BYTES).getUint32(0);
    return { req, bytes: payload.subarray(REQ_BYTES) };
  }

  function chunkFrame(req, bytes) {
    const frame = new Uint8Array(1 + REQ_BYTES + bytes.length);
    frame[0] = HelmNoise.BINARY;
    new DataView(frame.buffer).setUint32(1, req);
    frame.set(bytes, 1 + REQ_BYTES);
    return frame;
  }

  // LAN: today's WebSocket, `/files`, `/file` and `/upload` (specs/remote.md §6, §7.3, §7.5).
  function lanLink() {
    const link = { relay: false, onopen() {}, onmessage() {}, onclose() {}, onunpaired() {} };
    let socket = null;
    let heardAt = 0;

    function connect() {
      dropIfSilent();
      if (isHidden() || socket) return;
      const opened = new WebSocket(`ws://${location.host}/ws`);
      socket = opened;
      opened.onopen = () => {
        heardAt = Date.now();
        link.onopen();
      };
      opened.onmessage = (event) => {
        heardAt = Date.now();
        const message = JSON.parse(event.data);
        if (message.type === "ping") send({ type: "pong" });
        else link.onmessage(message);
      };
      opened.onclose = () => {
        if (socket === opened) drop();
      };
    }

    function drop() {
      socket.onclose = null;
      socket.close();
      socket = null;
      link.onclose("lost");
      if (isHidden()) return;
      checkAccess().then((granted) => {
        if (granted) setTimeout(connect, RECONNECT_MS);
        else link.onunpaired("unpaired");
      });
    }

    function dropIfSilent() {
      if (socket && socket.readyState === WebSocket.OPEN && Date.now() - heardAt > SILENT_MS) drop();
    }

    async function checkAccess() {
      try {
        const response = await fetch("/", { cache: "no-store" });
        return response.status !== 401;
      } catch (_) {
        return true;
      }
    }

    function send(message) {
      if (!socket || socket.readyState !== WebSocket.OPEN) return false;
      socket.send(JSON.stringify(message));
      return true;
    }

    function fileUrl(pane, target) {
      const [key, value] = "grant" in target ? ["grant", target.grant] : ["path", target.path];
      return `/file?pane=${pane}&${key}=${encodeURIComponent(value)}`;
    }

    async function listFiles(pane, path) {
      let response = null;
      try {
        response = await fetch(`/files?pane=${pane}&path=${encodeURIComponent(path)}`, { cache: "no-store" });
      } catch (_) { /* Mac unreachable */ }
      if (!response || !response.ok) throw failure(response ? response.status : 0);
      return response.json();
    }

    // XMLHttpRequest, not fetch: fetch reports no upload progress.
    function upload(pane, file, { onProgress } = {}) {
      return new Promise((resolve, reject) => {
        const request = new XMLHttpRequest();
        request.open("POST", `/upload?pane=${pane}&name=${encodeURIComponent(file.name)}`);
        request.upload.addEventListener("progress", (event) => {
          if (event.lengthComputable) onProgress?.(event.loaded / event.total);
        });
        request.addEventListener("load", () => {
          if (request.status === 200) resolve(JSON.parse(request.responseText));
          else reject(failure(request.status));
        });
        request.addEventListener("error", () => reject(failure(0)));
        request.send(file);
      });
    }

    setInterval(dropIfSilent, SILENCE_CHECK_MS);
    return Object.assign(link, {
      connect,
      close: () => socket && drop(),
      send,
      fileUrl,
      listFiles,
      upload,
    });
  }

  // The paired device of each room, by room id: its id and its current secret.
  function deviceStore() {
    const opened = new Promise((resolve, reject) => {
      const request = indexedDB.open(DB_NAME, 1);
      request.onupgradeneeded = () => request.result.createObjectStore(DEVICES);
      request.onsuccess = () => resolve(request.result);
      request.onerror = () => reject(request.error);
    });
    const run = (mode, act) => opened.then((db) => new Promise((resolve, reject) => {
      const transaction = db.transaction(DEVICES, mode);
      const request = act(transaction.objectStore(DEVICES));
      transaction.oncomplete = () => resolve(request.result);
      transaction.onerror = () => reject(transaction.error);
    }));
    return {
      load: (room) => run("readonly", (devices) => devices.get(room)),
      save: (room, device) => run("readwrite", (devices) => devices.put(device, room)),
      forget: (room) => run("readwrite", (devices) => devices.delete(room)),
    };
  }

  function closeReason(code, opened) {
    if (code === 4404) return "mac";
    if (code === 4429) return "busy";
    return opened ? "lost" : "relay";
  }

  // One socket to the relay: the opening and Noise handshake (specs/relay.md §4, §6.2), then frames both ways in
  // order. A refused handshake is the Mac's one byte `0` in place of message 2.
  function openChannel(room, { kind, id, psk }, events) {
    const scheme = location.protocol === "https:" ? "wss" : "ws";
    const socket = new WebSocket(`${scheme}://${location.host}/phone/${room}`);
    socket.binaryType = "arraybuffer";
    const handshake = HelmNoise.initiator({ psk, prologue: HelmNoise.prologue(room, id) });
    const reader = HelmNoise.reader();
    let transport = null;
    let opened = false;
    let ended = false;
    let inbox = Promise.resolve();

    const end = (reason) => {
      if (ended) return;
      ended = true;
      socket.onclose = null;
      socket.onmessage = null;
      socket.close();
      events.close(reason);
    };

    async function take(bytes) {
      if (transport) return deliver(reader.push(await transport.decrypt(bytes)));
      if (bytes.length === 1 && bytes[0] === 0) return end("refused");
      await handshake.readMessage2(bytes);
      transport = handshake.transport();
      events.open();
    }

    function deliver(read) {
      if (read?.text !== undefined) events.message(JSON.parse(read.text));
      else if (read?.binary) events.chunk(splitChunk(read.binary));
    }

    function seal(plaintext) {
      return transport.encrypt(plaintext).then((message) => {
        if (socket.readyState === WebSocket.OPEN) socket.send(message);
      }, () => end("lost"));
    }

    socket.onopen = () => {
      opened = true;
      handshake.writeMessage1().then((message1) => {
        if (socket.readyState === WebSocket.OPEN) socket.send(HelmNoise.opening(kind, id, message1));
      });
    };
    socket.onmessage = (event) => {
      const bytes = new Uint8Array(event.data);
      inbox = inbox.then(() => take(bytes)).catch(() => end("lost"));
    };
    // Decryption is async: the frames that came before the close are delivered first (the Mac closes right after `paired`).
    socket.onclose = (event) => {
      inbox = inbox.then(() => end(closeReason(event.code, opened)));
    };

    return {
      isOpen: () => transport !== null && socket.readyState === WebSocket.OPEN,
      sendText: (text) => Promise.all(HelmNoise.textFrames(text).map(seal)),
      sendBinary: seal,
      buffered: () => socket.bufferedAmount,
      close: () => end("lost"),
    };
  }

  // The QR's pairing (specs/relay.md §5.2): `hello` answered by the device id and first secret.
  function pair(room, code, pageVersion) {
    return new Promise((resolve, reject) => {
      const channel = openChannel(room, { kind: HelmNoise.PAIRING, id: code.id, psk: code.key }, {
        open: () => channel.sendText(JSON.stringify({ type: "hello", user_agent: navigator.userAgent, page_version: pageVersion })),
        message(message) {
          if (message.type !== "paired") return;
          resolve({ id: fromHex(message.device_id), secret: fromHex(message.secret) });
          channel.close();
        },
        chunk() {},
        close: reject,
      });
    });
  }

  // The fragment never stays in the address bar nor in the history.
  function takePairing() {
    const code = parsePairing(location.hash);
    if (location.hash.startsWith("#p=")) history.replaceState(null, "", location.pathname + location.search);
    return code;
  }

  // Relay: the same messages, HTTP routes become requests numbered by `req` (specs/relay.md §7).
  function relayLink(room, pageVersion) {
    const link = { relay: true, onopen() {}, onmessage() {}, onclose() {}, onunpaired() {} };
    const store = deviceStore();
    const pending = new Map();
    let pairing = takePairing();
    let device = null;
    let channel = null;
    let starting = false;
    let heardAt = 0;
    let nextReq = 1;

    function connect() {
      dropIfSilent();
      if (isHidden() || channel || starting) return;
      starting = true;
      start().finally(() => {
        starting = false;
      });
    }

    async function start() {
      if (pairing && !(await pairOnce())) return;
      device ??= await store.load(room).catch(() => null);
      if (!device) return link.onunpaired("unpaired");
      channel = openChannel(room, { kind: HelmNoise.SESSION, id: device.id, psk: device.secret }, {
        open: opened,
        message: receive,
        chunk: receiveChunk,
        close: lost,
      });
    }

    async function pairOnce() {
      try {
        device = await pair(room, pairing, pageVersion);
      } catch (reason) {
        if (reason === "refused") {
          pairing = null;
          link.onunpaired("expired");
        } else {
          link.onclose(reason);
          retry();
        }
        return false;
      }
      pairing = null;
      await store.save(room, device).catch(() => {});
      return true;
    }

    function opened() {
      heardAt = Date.now();
      link.onopen();
    }

    function lost(reason) {
      channel = null;
      for (const [req, request] of pending) {
        pending.delete(req);
        request.fail(failure(0));
      }
      if (reason === "refused") {
        device = null;
        store.forget(room).catch(() => {});
        link.onclose("lost");
        return link.onunpaired("revoked");
      }
      link.onclose(reason);
      retry();
    }

    function retry() {
      if (!isHidden()) setTimeout(connect, RECONNECT_MS);
    }

    function dropIfSilent() {
      if (channel?.isOpen() && Date.now() - heardAt > SILENT_MS) channel.close();
    }

    function receive(message) {
      heardAt = Date.now();
      if (REPLIES.has(message.type)) return answer(message);
      switch (message.type) {
        case "ping": send({ type: "pong" }); break;
        case "rekey": rekey(fromHex(message.secret)); break;
        case "version": followVersion(message.version); break;
        default: link.onmessage(message);
      }
    }

    function rekey(secret) {
      device = { ...device, secret };
      store.save(room, device).catch(() => {});
    }

    // Once per version: a relay lacking the Mac's page would serve this one again, forever.
    function followVersion(version) {
      if (!pageVersion || version === pageVersion) return;
      try {
        if (sessionStorage.getItem(RELOADED_KEY) === version) return;
        sessionStorage.setItem(RELOADED_KEY, version);
      } catch (_) {
        return;
      }
      location.reload();
    }

    function answer(reply) {
      const request = pending.get(reply.req);
      if (!request) return;
      if (reply.type !== "error") return request.answer(reply);
      pending.delete(reply.req);
      request.fail(failure(reply.status));
    }

    function receiveChunk({ req, bytes }) {
      heardAt = Date.now();
      pending.get(req)?.chunk(bytes);
    }

    function send(message) {
      if (!channel?.isOpen()) return false;
      channel.sendText(JSON.stringify(message));
      return true;
    }

    // Sent with its `req`; `null` when the channel is down.
    function request(message, handlers) {
      const req = nextReq++;
      pending.set(req, { chunk() {}, ...handlers });
      if (send({ ...message, req })) return req;
      pending.delete(req);
      handlers.fail(failure(0));
      return null;
    }

    function listFiles(pane, path) {
      return new Promise((resolve, reject) => {
        const req = request({ type: "files", pane, path }, {
          answer(reply) {
            pending.delete(req);
            resolve({ entries: reply.entries, total: reply.total });
          },
          fail: reject,
        });
      });
    }

    function loadFile(pane, target, { onProgress, signal } = {}) {
      return new Promise((resolve, reject) => {
        let file = null;
        const req = request({ type: "file", pane, ...target }, {
          answer(reply) {
            if (reply.type === "file_head") {
              file = incomingFile(reply.content_type, reply.size);
              return;
            }
            pending.delete(req);
            resolve(file.blob());
          },
          chunk(bytes) {
            const received = file.push(bytes);
            if (received !== null) send({ type: "file_ack", req, received });
            onProgress?.(file.received / file.size);
          },
          fail: reject,
        });
        signal?.addEventListener("abort", () => {
          if (!pending.delete(req)) return;
          send({ type: "cancel", req });
          reject(signal.reason);
        }, { once: true });
      });
    }

    function upload(pane, file, { onProgress } = {}) {
      return new Promise((resolve, reject) => {
        const req = request({ type: "upload", pane, name: file.name, size: file.size }, {
          answer(reply) {
            pending.delete(req);
            resolve({ name: reply.name });
          },
          fail: reject,
        });
        if (req !== null) sendChunks(req, file, onProgress).catch(() => giveUp(req));
      });
    }

    function giveUp(req) {
      const request = pending.get(req);
      if (!request) return;
      pending.delete(req);
      send({ type: "cancel", req });
      request.fail(failure(0));
    }

    // At most SEND_BUFFER queued in the socket: a large file never sits whole in memory twice.
    async function sendChunks(req, file, onProgress) {
      const sending = channel;
      for (let at = 0; at < file.size && pending.has(req); at += UPLOAD_CHUNK) {
        const bytes = new Uint8Array(await file.slice(at, at + UPLOAD_CHUNK).arrayBuffer());
        if (channel !== sending) return;
        await sending.sendBinary(chunkFrame(req, bytes));
        while (sending.buffered() > SEND_BUFFER && channel === sending) await wait(DRAIN_MS);
        onProgress?.((at + bytes.length) / file.size);
      }
      if (channel === sending && pending.has(req)) send({ type: "upload_end", req });
    }

    setInterval(dropIfSilent, SILENCE_CHECK_MS);
    return Object.assign(link, {
      connect,
      close: () => channel?.close(),
      send,
      listFiles,
      loadFile,
      upload,
    });
  }

  function pageVersion() {
    const base = document.querySelector("base")?.getAttribute("href") ?? "";
    return VERSIONED_BASE.exec(base)?.[1] ?? null;
  }

  function open() {
    const room = RELAY_PATH.exec(location.pathname)?.[1];
    return room ? relayLink(room, pageVersion()) : lanLink();
  }

  globalThis.HelmLink = Object.freeze({ open, parsePairing, incomingFile, splitChunk, chunkFrame });
})();
