(function (emit, scriptInfo, nativeUtil) {
    "use strict";
    // Port of ListenFree's source-host event boundary. The Rust parent brokers
    // every external operation; the JS child has no private account or OS API.
    const root = globalThis;
    const parse = JSON.parse.bind(JSON);
    const stringify = JSON.stringify.bind(JSON);
    const resolve = Promise.resolve.bind(Promise);
    const reject = Promise.reject.bind(Promise);
    const handlers = Object.create(null);
    const requests = new Map();
    const timers = new Map();
    const intervals = new Map();
    let sequence = 0, active = null, initialized = false, alertSent = false;
    // The trusted parent drains the current JS turn before finalizing a
    // callback exception. Background timer/request chains retain their own
    // origin; they never borrow the song that happens to be resolving now.
    let turnOwner = null, failedOwner = null, failedBeforeInit = false;
    function noteCallbackFailure(owner) {
        if (owner === null) {
            if (!initialized) failedBeforeInit = true;
        } else if (active === owner) failedOwner = owner;
    }
    const currentOwner = () => active === turnOwner ? turnOwner : null;
    const events = Object.freeze({request: "request", inited: "inited", updateAlert: "updateAlert"});
    const fail = (id, code) => emit(stringify({type:"error", id, code}));
    function send(packet) { emit(stringify(packet)); }
    function finish(id, value, ok) {
        if (active !== id) return;
        cancelOwned(id);
        active = null;
        if (!ok) return fail(id, "script_rejected");
        if (typeof value === "undefined") return fail(id, "undefined_result");
        try { send({type:"result", id, value}); } catch (_) { fail(id, "invalid_result"); }
    }
    function cancelOwned(owner) {
        for (const [id, item] of requests) {
            if (item.owner === owner) { requests.delete(id); send({type:"http_cancel", id}); }
        }
        for (const [id, item] of intervals) {
            if (item.owner === owner) { intervals.delete(id); }
        }
        for (const [id, item] of timers) {
            if (item.owner === owner) { timers.delete(id); send({type:"timer_cancel", id}); }
        }
    }
    root.window = root;
    root.self = root;
    root.global = root;
    root.console = Object.freeze(Object.fromEntries(
        ["log","info","warn","error","debug","trace","time","timeLog","timeEnd",
         "clear","assert","count","countReset","dir","dirxml","table","group",
         "groupCollapsed","groupEnd","profile","profileEnd","timeStamp"].map(n=>[n,()=>{}])));
    root.setTimeout = (callback, delay, ...args) => {
        if (typeof callback !== "function" || timers.size >= 64) throw new Error("timer limit");
        const id = "t" + (++sequence);
        const ms = Math.max(0, Math.min(60000, Math.trunc(Number(delay) || 0)));
        timers.set(id, {owner:currentOwner(), callback, args, interval:null});
        send({type:"timer_set", id, delay_ms:ms});
        return id;
    };
    const clearAnyTimer = id => {
        const entry = intervals.get(id);
        if (entry) {
            intervals.delete(id);
            if (entry.timerId && timers.delete(entry.timerId)) send({type:"timer_cancel", id:entry.timerId});
            return;
        }
        if (timers.delete(id)) send({type:"timer_cancel", id});
    };
    root.clearTimeout = clearAnyTimer;
    root.setInterval = (callback, delay, ...args) => {
        if (typeof callback !== "function" || timers.size >= 64 || intervals.size >= 64) throw new Error("timer limit");
        const owner = currentOwner();
        const handle = "i" + (++sequence);
        const ms = Math.max(10, Math.min(60000, Math.trunc(Number(delay) || 0)));
        const tid = "t" + (++sequence);
        intervals.set(handle, {owner, callback, args, ms, timerId:tid});
        timers.set(tid, {owner, callback, args, interval:handle});
        send({type:"timer_set", id:tid, delay_ms:ms});
        return handle;
    };
    root.clearInterval = clearAnyTimer;
    if (typeof root.queueMicrotask !== "function") {
        root.queueMicrotask = cb => {
            if (typeof cb !== "function") throw new TypeError("callback must be a function");
            resolve().then(() => cb());
        };
    }
    if (typeof root.TextEncoder !== "function") {
        root.TextEncoder = class TextEncoder {
            get encoding() { return "utf-8"; }
            encode(input = "") {
                const buf = root.Buffer.from(String(input), "utf8");
                return new Uint8Array(buf.buffer, buf.byteOffset, buf.byteLength);
            }
            encodeInto(source, destination) {
                const str = String(source);
                const encoded = this.encode(str);
                if (encoded.length <= destination.length) {
                    destination.set(encoded);
                    return { read: str.length, written: encoded.length };
                }
                let written = 0, read = 0;
                for (const ch of str) {
                    const bytes = this.encode(ch);
                    if (written + bytes.length > destination.length) break;
                    destination.set(bytes, written);
                    written += bytes.length;
                    read += ch.length;
                }
                return { read, written };
            }
        };
    }
    if (typeof root.TextDecoder !== "function") {
        root.TextDecoder = class TextDecoder {
            constructor(label = "utf-8", options = {}) {
                const norm = String(label || "utf-8").trim().toLowerCase();
                if (norm !== "utf-8" && norm !== "utf8" && norm !== "unicode-1-1-utf-8") {
                    throw new RangeError("unsupported encoding");
                }
                this.encoding = "utf-8";
                this.fatal = Boolean(options && options.fatal);
                this.ignoreBOM = Boolean(options && options.ignoreBOM);
            }
            decode(input) {
                if (input == null) return "";
                let buf;
                if (root.Buffer.isBuffer(input)) {
                    buf = input;
                } else if (ArrayBuffer.isView(input)) {
                    buf = root.Buffer.from(input.buffer, input.byteOffset, input.byteLength);
                } else if (input instanceof ArrayBuffer) {
                    buf = root.Buffer.from(input);
                } else {
                    throw new TypeError("invalid input");
                }
                const text = buf.toString("utf8");
                return !this.ignoreBOM && text.charCodeAt(0) === 0xFEFF ? text.slice(1) : text;
            }
        };
    }
    // Utility bridge is closure-private. Strings/buffers are converted only
    // after size checks, and Rust independently enforces per-session budgets.
    const MAX_UTIL = 512 * 1024;
    const toBuffer = value => {
        if (root.Buffer.isBuffer(value)) return value;
        if (value instanceof Uint8Array) return root.Buffer.from(value);
        if (ArrayBuffer.isView(value)) return root.Buffer.from(value.buffer, value.byteOffset, value.byteLength);
        if (value instanceof ArrayBuffer) return root.Buffer.from(value);
        return root.Buffer.from(value);
    };
    const bytesHex = value => {
        const b = toBuffer(value);
        if (b.length > MAX_UTIL) throw new Error("utility limit");
        return b.toString("hex");
    };
    const asBuffer = hex => root.Buffer.from(hex, "hex");
    const callUtil = (op, data, a = "", b = "", c = "") => nativeUtil(op, bytesHex(data), a, b, c);
    const crypto = Object.freeze({
        md5: value => callUtil("md5", value),
        randomBytes: size => {
            if (!Number.isSafeInteger(size) || size < 0 || size > MAX_UTIL) throw new Error("utility limit");
            return asBuffer(nativeUtil("random", "", String(size), "", ""));
        },
        aesEncrypt: (input, mode, key, iv) => {
            if (typeof mode !== "string" || mode.length > 32) throw new Error("utility mode");
            return asBuffer(callUtil("aes", input, mode.toLowerCase(), bytesHex(key), iv == null ? "" : bytesHex(iv)));
        },
        rsaEncrypt: (input, key) => {
            if (typeof key !== "string" || key.length > 4096) throw new Error("utility key");
            return asBuffer(callUtil("rsa", input, key));
        }
    });
    const zlib = Object.freeze({
        inflate: input => resolve().then(() => asBuffer(callUtil("inflate", input))),
        deflate: input => resolve().then(() => asBuffer(callUtil("deflate", input)))
    });
    root.lx = Object.freeze({
        version: "2.0.0", env:"desktop", EVENT_NAMES:events,
        currentScriptInfo:Object.freeze(parse(scriptInfo)),
        on(name, callback) {
            if (name !== events.request || typeof callback !== "function")
                return reject(new Error("unsupported event"));
            handlers[name] = callback;
            return resolve(true);
        },
        send(name, data) {
            if (name === events.inited) {
                if (initialized || !data)
                    return reject(new Error("invalid initialization"));
                if (data.status === false) {
                    const rawMsg = typeof data.message === "string" ? data.message : "";
                    const cleanMessage = rawMsg
                        .slice(0, 512)
                        .replace(/[\u0000-\u001F\u007F-\u009F\uD800-\uDFFF\u061C\u200E\u200F\u202A-\u202E\u2066-\u2069]/gu, "")
                        .trim();
                    send({type:"init_failed", message:cleanMessage});
                    return reject(new Error(cleanMessage || "initialization failed"));
                }
                if (typeof data.sources !== "object" || !data.sources)
                    return reject(new Error("invalid initialization"));
                initialized = true;
                send({type:"initialized", data:{sources:data.sources}});
            } else if (name === events.updateAlert) {
                if (alertSent || !data) return reject(new Error("invalid update alert"));
                const log = data.log, updateUrl = data.updateUrl;
                if (typeof log !== "string") return reject(new Error("invalid update alert"));
                alertSent = true;
                // A bounded literal notice, not a network command. Remove
                // unpaired UTF-16 surrogates before JSON crosses the process.
                // A long/malformed URL must not be truncated to another URL.
                const cleanLog = log.slice(0, 4096).replace(/[\uD800-\uDFFF]/gu, "");
                const safeLengthUrl = typeof updateUrl === "string" && updateUrl.length <= 2048 &&
                    !/[\uD800-\uDFFF]/u.test(updateUrl) ? updateUrl : "";
                send({type:"update_available",log:cleanLog,updateUrl:safeLengthUrl});
            } else return reject(new Error("unsupported event"));
            return resolve(true);
        },
        request(url, options, callback) {
            if (typeof options === "function" && callback === undefined) {
                callback = options;
                options = {};
            }
            if (typeof callback !== "function" || requests.size >= 64)
                throw new Error("invalid request");
            const safeUrl = typeof url === "string" ? url.trim().replace(/ /g, "%20") : "";
            if (!safeUrl || safeUrl.length > 8192 || !/^https?:\/\/[^/\s]+/i.test(safeUrl) ||
                /[\u0000-\u001F\u007F\s]/.test(safeUrl)) {
                const owner = currentOwner();
                resolve().then(() => {
                    turnOwner = owner;
                    try { callback(new Error("invalid url"), null, null); }
                    catch (_) { noteCallbackFailure(owner); }
                });
                return () => {};
            }
            const id = "h" + (++sequence);
            requests.set(id, {owner:currentOwner(), callback});
            try {
                // Keep raw binary body explicit, as in the previous SourceHost.
                const packet = stringify({type:"http_request", id, url:safeUrl, options:options || {}},
                    (key, value) => {
                        if (value && typeof value === "object") {
                            if (value.type === "Buffer" && Array.isArray(value.data))
                                return {__lf_base64:root.Buffer.from(value.data).toString("base64")};
                            if (ArrayBuffer.isView(value))
                                return {__lf_base64:root.Buffer.from(value.buffer, value.byteOffset, value.byteLength).toString("base64")};
                            if (value instanceof ArrayBuffer)
                                return {__lf_base64:root.Buffer.from(value).toString("base64")};
                            if (typeof root.URLSearchParams === "function" && value instanceof root.URLSearchParams)
                                return value.toString();
                        }
                        return value;
                    });
                emit(packet);
            } catch (error) { requests.delete(id); throw error; }
            return () => { if (requests.delete(id)) send({type:"http_cancel", id}); };
        },
        utils:Object.freeze({
            crypto, zlib,
            buffer:Object.freeze({
                from:(value, encoding)=>root.Buffer.from(value, encoding),
                bufToString:(value, encoding)=>{
                    const enc = encoding || "utf8";
                    if (root.Buffer.isBuffer(value) || value instanceof Uint8Array)
                        return root.Buffer.from(value).toString(enc);
                    if (ArrayBuffer.isView(value))
                        return root.Buffer.from(value.buffer, value.byteOffset, value.byteLength).toString(enc);
                    if (value instanceof ArrayBuffer)
                        return root.Buffer.from(value).toString(enc);
                    return root.Buffer.from(value, "binary").toString(enc);
                }
            })
        })
    });
    return {
        invoke(id, eventJson) {
            if (!initialized || typeof handlers.request !== "function" || active !== null) {
                fail(id, "not_ready_or_busy"); return;
            }
            active = id;
            turnOwner = id;
            let result;
            try { result = handlers.request(parse(eventJson)); }
            catch (_) { finish(id, null, false); return; }
            resolve(result).then(v=>finish(id,v,true),()=>finish(id,null,false));
        },
        completeHttp(id, error, packetJson) {
            const item = requests.get(id);
            if (!item) return false;
            requests.delete(id);
            turnOwner = item.owner;
            try {
                if (error) item.callback(new Error("network error"), null, null);
                else {
                    const packet = parse(packetJson);
                    if (packet.response && typeof packet.response.rawBase64 === "string")
                        packet.response.raw = root.Buffer.from(packet.response.rawBase64, "base64");
                    if (packet.response) packet.response.body = packet.body;
                    item.callback(null, packet.response || null, packet.body);
                }
            } catch (_) { noteCallbackFailure(item.owner); }
            return true;
        },
        fireTimer(id) {
            const item = timers.get(id);
            if (!item) return false;
            timers.delete(id);
            turnOwner = item.owner;
            try { item.callback(...item.args); }
            catch (_) { noteCallbackFailure(item.owner); }
            if (item.interval) {
                const entry = intervals.get(item.interval);
                if (entry && timers.size < 64 && (item.owner === null || active === item.owner)) {
                    const nextId = "t" + (++sequence);
                    entry.timerId = nextId;
                    timers.set(nextId, {owner:item.owner, callback:item.callback, args:item.args, interval:item.interval});
                    send({type:"timer_set", id:nextId, delay_ms:entry.ms});
                } else {
                    intervals.delete(item.interval);
                }
            }
            return true;
        },
        endTurn() {
            // A callback may settle the request and then throw. Its already
            // scheduled promise continuations have run before this private
            // hook; never replace a valid terminal result with that exception.
            const owner=failedOwner, fatal=failedBeforeInit;
            failedOwner=null; failedBeforeInit=false; turnOwner=null;
            if (fatal && !initialized) throw new Error("initialization callback failed");
            if (owner !== null && active === owner) finish(owner,null,false);
        },
        cancel(id) {
            if (active !== id) return false;
            turnOwner=id;
            cancelOwned(id); active = null;
            fail(id,"cancelled"); return true;
        }
    };
})
