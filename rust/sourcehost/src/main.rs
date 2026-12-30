//! A real QuickJS child process; networking and user decisions belong to its
//! trusted parent. The child never opens a user path, socket, shell, or credential.
use rquickjs::{Context, Error, Function, Object, Persistent, Runtime, function::Func};
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    io::{self, BufRead, Read, Write},
    rc::Rc,
    time::{Duration, Instant},
};

mod utils;
#[cfg(windows)]
mod windows_sandbox;

const MAX_FRAME: usize = 2 * 1024 * 1024;
const MAX_SCRIPT: usize = 1024 * 1024;
const MAX_OUTPUT: usize = 1024 * 1024;
const MAX_PACKETS: usize = 128;
const JS_TIME: Duration = Duration::from_millis(2000);
const JS_MEMORY: usize = 96 * 1024 * 1024;
const JS_STACK: usize = 1024 * 1024;
const BOOTSTRAP: &str = include_str!("bootstrap.js");
const BROWSER: &str = include_str!("../assets/browser.js");

type Output = Rc<RefCell<(Vec<Value>, usize)>>;
type HostResult<T> = Result<T, &'static str>;

struct Host {
    // Drop persistent values before context/runtime.
    api: Option<Persistent<Object<'static>>>,
    context: Context,
    _runtime: Runtime,
    deadline: Rc<Cell<Instant>>,
    output: Output,
    initialized: bool,
    loaded: bool,
    active: Option<(String, String)>,
    retired: bool,
    sources: Value,
}

impl Host {
    fn new() -> HostResult<Self> {
        let runtime = Runtime::new().map_err(|_| "runtime_init")?;
        runtime.set_memory_limit(JS_MEMORY);
        runtime.set_max_stack_size(JS_STACK);
        let deadline = Rc::new(Cell::new(Instant::now() + JS_TIME));
        let deadline_check = deadline.clone();
        runtime.set_interrupt_handler(Some(Box::new(move || {
            Instant::now() >= deadline_check.get()
        })));
        let context = Context::full(&runtime).map_err(|_| "context_init")?;
        Ok(Self {
            api: None,
            context,
            _runtime: runtime,
            deadline,
            output: Rc::default(),
            initialized: false,
            loaded: false,
            active: None,
            retired: false,
            sources: Value::Null,
        })
    }

    fn load(&mut self, raw_script: &str) -> HostResult<()> {
        if self.loaded || raw_script.is_empty() || raw_script.len() > MAX_SCRIPT {
            return Err("invalid_or_duplicate_script");
        }
        let decoded_owned = decode_plugin_source(raw_script)?;
        let script = decoded_owned.as_deref().unwrap_or(raw_script);
        if script.is_empty() || script.len() > MAX_SCRIPT {
            return Err("invalid_or_duplicate_script");
        }
        self.loaded = true;
        let info = script_info(script);
        let output = self.output.clone();
        let deadline = self.deadline.clone();
        self.api = Some(
            self.context
                .with(|ctx| {
                    ctx.eval::<(), _>(BROWSER)?;
                    let factory: Function = ctx.eval(BOOTSTRAP)?;
                    let util_budget = RefCell::new(utils::UtilsBudget::default());
                    let util_deadline = deadline.clone();
                    let util = Func::from(
                        move |op: String,
                              input: String,
                              a: String,
                              b: String,
                              c: String|
                              -> rquickjs::Result<String> {
                            util_budget
                                .borrow_mut()
                                .dispatch(util_deadline.get(), &op, &input, &a, &b, &c)
                                .map_err(|_| {
                                    Error::new_from_js_message(
                                        "utility",
                                        "LX",
                                        "invalid utility input or limit",
                                    )
                                })
                        },
                    );
                    let emit_output = output.clone();
                    let emit_deadline = deadline.clone();
                    let emit = Func::from(move |packet: String| -> rquickjs::Result<()> {
                        let mut out = emit_output.borrow_mut();
                        if Instant::now() >= emit_deadline.get()
                            || packet.len() > MAX_OUTPUT
                            || out.0.len() >= MAX_PACKETS
                            || out.1.saturating_add(packet.len()) > MAX_OUTPUT
                        {
                            return Err(Error::new_from_js_message(
                                "packet",
                                "IPC",
                                "output limit",
                            ));
                        }
                        let value = serde_json::from_str(&packet).map_err(|_| {
                            Error::new_from_js_message("packet", "IPC", "invalid json")
                        })?;
                        out.1 += packet.len();
                        out.0.push(value);
                        Ok(())
                    });
                    let api: Object = factory.call((emit, info.to_string(), util))?;
                    // Save privately before executing the guest; no global native emitter.
                    let persistent = Persistent::save(&ctx, api);
                    let eval_res = ctx.eval::<(), _>(script);
                    let drain_res = if eval_res.is_ok() {
                        ctx.drain_jobs().map_err(|_| Error::Exception)
                    } else {
                        Ok(())
                    };
                    // Match original plugin_runtime.cpp: LX marks a source ready once it
                    // emits a valid `inited` payload; a non-fatal exception raised afterward
                    // must not discard an already initialized source (deadline timeouts and
                    // invalid/empty `inited` payloads remain fatal).
                    let emitted_valid_inited = output.borrow().0.iter().any(|p| {
                        p["type"].as_str() == Some("initialized")
                            && sanitize_sources(&p["data"]["sources"]).is_some()
                    });
                    let emitted_init_failed = output
                        .borrow()
                        .0
                        .iter()
                        .any(|p| p["type"].as_str() == Some("init_failed"));
                    if (eval_res.is_err() || drain_res.is_err())
                        && ((!emitted_valid_inited && !emitted_init_failed)
                            || Instant::now() >= deadline.get())
                    {
                        return Err(Error::Exception);
                    }
                    Ok::<_, Error>(persistent)
                })
                .map_err(|_| "script_execution_failed")?,
        );
        Ok(())
    }

    fn execute(&mut self, command: Value) -> HostResult<Vec<Value>> {
        self.deadline.set(Instant::now() + JS_TIME);
        let kind = command["type"].as_str().ok_or("invalid_command")?;
        if self.retired {
            return Err("host_retired_after_cancel");
        }
        match kind {
            "load" => self.load(command["script"].as_str().ok_or("invalid_script")?)?,
            "call" => {
                let id = request_id(&command)?;
                if !self.initialized || self.active.is_some() {
                    return Ok(vec![
                        json!({"type":"error","id":id,"code":"not_ready_or_busy"}),
                    ]);
                }
                let event = &command["event"];
                let source = event["source"].as_str().ok_or("invalid_source")?;
                let action = event["action"].as_str().ok_or("invalid_action")?;
                let selected = &self.sources[source];
                let allowed = selected["actions"]
                    .as_array()
                    .is_some_and(|a| a.iter().any(|v| v.as_str() == Some(action)));
                if !allowed || !matches!(action, "musicUrl" | "lyric" | "pic") {
                    return Ok(vec![
                        json!({"type":"error","id":id,"code":"unsupported_action"}),
                    ]);
                }
                if action == "musicUrl" && source != "local" {
                    let quality = event["info"]["type"].as_str();
                    let valid_quality = quality.is_some_and(is_supported_quality)
                        && selected["qualitys"]
                            .as_array()
                            .is_some_and(|a| a.iter().any(|v| v.as_str() == quality));
                    if !valid_quality {
                        return Ok(vec![
                            json!({"type":"error","id":id,"code":"unsupported_quality"}),
                        ]);
                    }
                }
                self.active = Some((id.to_owned(), action.to_owned()));
                self.invoke("invoke", (id, event.to_string()))?;
            }
            "http_response" => {
                let id = request_id(&command)?;
                let error = command["error"].as_bool().unwrap_or(false);
                self.invoke("completeHttp", (id, error, command["packet"].to_string()))?;
            }
            "timer_fire" => self.invoke("fireTimer", (request_id(&command)?,))?,
            "cancel" => {
                let id = request_id(&command)?;
                if self.active.as_ref().is_some_and(|(active, _)| active == id) {
                    self.invoke("cancel", (id,))?;
                    // The guest may have retained promises in globals. Retire the
                    // whole context after cancellation rather than attribute a late
                    // continuation to a different song. The parent starts a new child.
                    self.retired = true;
                }
            }
            _ => return Err("unsupported_command"),
        }
        let mut out_packets = Vec::new();
        for _round in 0..8 {
            let (packets, _) = std::mem::take(&mut *self.output.borrow_mut());
            if packets.is_empty() {
                break;
            }
            let mut rejected_http_ids = Vec::new();
            for mut packet in packets {
                match packet["type"].as_str() {
                    Some("initialized") => {
                        if self.initialized {
                            return Err("duplicate_initialization");
                        }
                        let filtered = sanitize_sources(&packet["data"]["sources"])
                            .ok_or("invalid_sources")?;
                        packet["data"]["sources"] = Value::Object(filtered.clone());
                        self.sources = Value::Object(filtered);
                        self.initialized = true;
                        out_packets.push(packet);
                    }
                    Some("init_failed") => {
                        let clean = packet["message"]
                            .as_str()
                            .unwrap_or("")
                            .chars()
                            .filter(|c| {
                                !c.is_control()
                                    && !matches!(
                                        c,
                                        '\u{061c}'
                                            | '\u{200e}'
                                            | '\u{200f}'
                                            | '\u{202a}'..='\u{202e}'
                                            | '\u{2066}'..='\u{2069}'
                                    )
                            })
                            .take(512)
                            .collect::<String>()
                            .trim()
                            .to_owned();
                        out_packets.push(json!({"type": "init_failed", "message": clean}));
                    }
                    Some("result" | "error") => {
                        let id = packet["id"].as_str().ok_or("invalid_result_id")?;
                        let Some((active, action)) = self.active.take() else {
                            return Err("unexpected_result_id");
                        };
                        if active != id {
                            return Err("unexpected_result_id");
                        }
                        if packet["type"] == "result" {
                            let valid = match action.as_str() {
                                "musicUrl" | "pic" => {
                                    packet["value"].as_str().is_some_and(valid_http_url)
                                }
                                "lyric" => packet["value"]["lyric"].is_string(),
                                _ => false,
                            };
                            if !valid {
                                packet = json!({"type":"error","id":active,"code":"invalid_source_result"});
                            }
                        }
                        out_packets.push(packet);
                    }
                    Some("http_request") => {
                        if !packet["url"].as_str().is_some_and(valid_http_url) {
                            let id = request_id(&packet)?;
                            rejected_http_ids.push(id.to_owned());
                            continue;
                        }
                        out_packets.push(packet);
                    }
                    Some("http_cancel" | "timer_set" | "timer_cancel" | "update_available") => {
                        out_packets.push(packet);
                    }
                    _ => return Err("invalid_outgoing_packet"),
                }
            }
            if rejected_http_ids.is_empty() {
                break;
            }
            for bad_id in rejected_http_ids {
                self.invoke("completeHttp", (bad_id, true, "{}"))?;
            }
        }
        Ok(out_packets)
    }

    fn invoke<'a, A>(&self, method: &str, args: A) -> HostResult<()>
    where
        A: for<'js> rquickjs::function::IntoArgs<'js> + 'a,
    {
        let api = self.api.as_ref().ok_or("not_loaded")?.clone();
        let res = self.context.with(|ctx| {
            let api = api.restore(&ctx)?;
            let func: Function = api.get(method)?;
            func.call::<_, ()>(args)?;
            ctx.drain_jobs().map_err(|_| Error::Exception)?;
            // A callback exception is finalized only after settled
            // continuations. Deadline or VM job failures remain fatal.
            if Instant::now() >= self.deadline.get() {
                return Err(Error::Exception);
            }
            let end: Function = api.get("endTurn")?;
            end.call::<_, ()>(())?;
            Ok::<_, Error>(())
        });
        if res.is_err() {
            let emitted_init_failed = self
                .output
                .borrow()
                .0
                .iter()
                .any(|p| p["type"].as_str() == Some("init_failed"));
            if emitted_init_failed && Instant::now() < self.deadline.get() {
                return Ok(());
            }
            return Err("script_execution_failed");
        }
        Ok(())
    }
}

fn valid_http_url(text: &str) -> bool {
    text.len() <= 8192
        && !text.chars().any(|c| c.is_control() || c.is_whitespace())
        && url::Url::parse(text).is_ok_and(|url| {
            matches!(url.scheme(), "http" | "https")
                && url.host_str().is_some()
                && url.username().is_empty()
                && url.password().is_none()
        })
}

fn request_id(command: &Value) -> HostResult<&str> {
    let id = command["id"].as_str().ok_or("invalid_id")?;
    if id.is_empty()
        || id.len() > 128
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._:-".contains(&b))
    {
        return Err("invalid_id");
    }
    Ok(id)
}

fn decode_base64_bounded(encoded: &str, max_bytes: usize) -> HostResult<Vec<u8>> {
    fn val(b: u8) -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let clean: Vec<u8> = encoded
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    if clean.is_empty() || clean.len() % 4 != 0 || (clean.len() / 4) * 3 > max_bytes + 3 {
        return Err("invalid_compressed_script");
    }
    let mut out = Vec::with_capacity((clean.len() / 4) * 3);
    for (idx, chunk) in clean.chunks_exact(4).enumerate() {
        let is_last = (idx + 1) * 4 == clean.len();
        let a = val(chunk[0]).ok_or("invalid_compressed_script")?;
        let b = val(chunk[1]).ok_or("invalid_compressed_script")?;
        out.push((a << 2) | (b >> 4));
        if chunk[2] == b'=' {
            if !is_last || chunk[3] != b'=' {
                return Err("invalid_compressed_script");
            }
            break;
        }
        let c = val(chunk[2]).ok_or("invalid_compressed_script")?;
        out.push((b << 4) | (c >> 2));
        if chunk[3] == b'=' {
            if !is_last {
                return Err("invalid_compressed_script");
            }
            break;
        }
        let d = val(chunk[3]).ok_or("invalid_compressed_script")?;
        out.push((c << 6) | d);
        if out.len() > max_bytes {
            return Err("invalid_compressed_script");
        }
    }
    Ok(out)
}

/// Match original ListenFree `decodePluginSource`: decode `gz_<base64-zlib>`
/// compressed LX scripts into a strictly bounded 1 MiB buffer.
fn decode_plugin_source(raw: &str) -> HostResult<Option<String>> {
    let trimmed = raw.trim_start_matches('\u{feff}').trim_start();
    let Some(rest) = trimmed.strip_prefix("gz_") else {
        return Ok(None);
    };
    let compressed = decode_base64_bounded(rest, MAX_SCRIPT)?;
    let mut out = vec![0u8; MAX_SCRIPT + 1];
    let mut decoder = flate2::Decompress::new(true);
    let status = decoder
        .decompress(&compressed, &mut out, flate2::FlushDecompress::Finish)
        .map_err(|_| "invalid_compressed_script")?;
    let written = decoder.total_out() as usize;
    if status != flate2::Status::StreamEnd || written == 0 || written > MAX_SCRIPT {
        return Err("invalid_compressed_script");
    }
    out.truncate(written);
    let decoded = String::from_utf8(out).map_err(|_| "invalid_compressed_script")?;
    Ok(Some(decoded))
}

fn skip_leading_line_comments(mut text: &str) -> &str {
    for _ in 0..16 {
        text = text.trim_start();
        if let Some(rest) = text.strip_prefix("//") {
            match rest.find('\n') {
                Some(idx) => text = &rest[idx + 1..],
                None => return "",
            }
        } else {
            break;
        }
    }
    text.trim_start()
}

fn script_info(script: &str) -> Value {
    let text = script.trim_start_matches('\u{feff}');
    let mut info = json!({"name":"","description":"","version":"","author":"","homepage":"","rawScript":text});
    if let Some(header) = skip_leading_line_comments(text)
        .strip_prefix("/*")
        .and_then(|s| s.split_once("*/").map(|(h, _)| h))
    {
        for line in header.lines().take(64) {
            let line = line.trim().trim_start_matches('*').trim();
            if let Some((key, value)) = line
                .strip_prefix('@')
                .and_then(|s| s.split_once(char::is_whitespace))
            {
                if matches!(
                    key,
                    "name" | "description" | "version" | "author" | "homepage"
                ) {
                    info[key] = Value::String(value.trim().chars().take(1024).collect());
                }
            }
        }
    }
    info
}

fn write_packet(out: &mut impl Write, packet: &Value) -> io::Result<()> {
    serde_json::to_writer(&mut *out, packet).map_err(io::Error::other)?;
    out.write_all(b"\n")?;
    out.flush()
}

fn run(input: &mut impl BufRead, out: &mut impl Write, isolation: &str) -> io::Result<()> {
    let mut host = Host::new().map_err(io::Error::other)?;
    write_packet(
        out,
        &json!({"type":"hello","protocol":1,"engine":"rquickjs-0.15.0","network":"parent_broker","isolation":isolation,"capabilities":["events","promises","http_callback","timer_callback","buffer","crypto","zlib"]}),
    )?;
    loop {
        let mut frame = Vec::new();
        let count = input
            .take((MAX_FRAME + 1) as u64)
            .read_until(b'\n', &mut frame)?;
        if count == 0 {
            return Ok(());
        }
        if count > MAX_FRAME || frame.last() != Some(&b'\n') {
            write_packet(out, &json!({"type":"fatal","code":"frame_limit"}))?;
            return Err(io::Error::other("frame_limit"));
        }
        let command: Value = match serde_json::from_slice(&frame) {
            Ok(v) => v,
            Err(_) => {
                write_packet(out, &json!({"type":"fatal","code":"invalid_frame"}))?;
                return Err(io::Error::other("invalid_frame"));
            }
        };
        if command["type"].as_str() == Some("shutdown") {
            return Ok(());
        }
        match host.execute(command) {
            Ok(packets) => {
                for packet in packets {
                    write_packet(out, &packet)?;
                }
            }
            Err(code) => {
                write_packet(out, &json!({"type":"fatal","code":code}))?;
                return Err(io::Error::other(code));
            }
        }
        write_packet(out, &json!({"type":"idle"}))?;
    }
}
fn is_supported_quality(q: &str) -> bool {
    matches!(
        q,
        "128k" | "192k" | "320k" | "flac" | "flac24bit" | "hires" | "atmos" | "master"
    )
}

fn sanitize_sources(raw: &Value) -> Option<serde_json::Map<String, Value>> {
    let sources = raw.as_object()?;
    if sources.is_empty() || sources.len() > 32 {
        return None;
    }
    let mut filtered = serde_json::Map::new();
    for (key, v) in sources {
        if !matches!(key.as_str(), "kw" | "kg" | "tx" | "wy" | "mg" | "local") {
            continue;
        }
        let Some(obj) = v.as_object() else {
            continue;
        };
        if let Some(kind) = obj.get("type").filter(|v| !v.is_null())
            && kind.as_str() != Some("music")
        {
            continue;
        }
        let Some(actions) = obj.get("actions").and_then(Value::as_array) else {
            continue;
        };
        let has_music_url = actions.iter().any(|a| a.as_str() == Some("musicUrl"));
        let qualitys = match obj.get("qualitys").filter(|v| !v.is_null()) {
            Some(q) => match q.as_array() {
                Some(arr) => {
                    let clean_q: Vec<Value> = arr
                        .iter()
                        .take(32)
                        .filter_map(Value::as_str)
                        .filter(|s| is_supported_quality(s))
                        .map(|s| Value::String(s.to_owned()))
                        .collect();
                    Value::Array(clean_q)
                }
                None => continue,
            },
            None if key == "local" || !has_music_url => Value::Array(Vec::new()),
            None => continue,
        };
        let mut clean = obj.clone();
        clean.insert("type".to_owned(), Value::String("music".to_owned()));
        clean.insert("qualitys".to_owned(), qualitys);
        filtered.insert(key.clone(), Value::Object(clean));
    }
    if filtered.is_empty() {
        None
    } else {
        Some(filtered)
    }
}

fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if !args.is_empty() {
        #[cfg(windows)]
        {
            let result = match args.as_slice() {
                [arg] if arg == "--sandboxed" => windows_sandbox::launch(false, None),
                [arg] if arg == "--sandbox-probe" => windows_sandbox::launch(true, None),
                [arg, nonce] if arg == "--sandboxed" => windows_sandbox::launch(false, Some(nonce)),
                [arg] if arg == "--sandbox-probe-worker" => windows_sandbox::probe(),
                [arg] if arg == "--sandbox-worker" => {
                    if windows_sandbox::verify_current_worker().is_ok() {
                        run(
                            &mut io::stdin().lock(),
                            &mut io::stdout().lock(),
                            "windows-lpac-job",
                        )
                        .map_err(|_| ())
                    } else {
                        Err(())
                    }
                }
                [arg] if arg == "--sandbox-probe-exit" => Ok(()),
                _ => Err(()),
            };
            std::process::exit(if result.is_ok() { 0 } else { 1 });
        }
        #[cfg(not(windows))]
        std::process::exit(1);
    }
    // No source text, URLs, errors or account data on stderr.
    if run(
        &mut io::stdin().lock(),
        &mut io::stdout().lock(),
        "trusted-fixture",
    )
    .is_err()
    {
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_gz_zlib_base64_scripts_and_parses_single_star_bom_header() {
        let script = "\u{feff}/*\n * @name Synthetic GZ\n * @version 2.1.0\n */\nlx.send('inited',{sources:{kw:{type:'music',actions:['musicUrl'],qualitys:['flac']}}});";
        let mut enc =
            flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        enc.write_all(script.as_bytes()).unwrap();
        let compressed = enc.finish().unwrap();
        const TABLE: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut b64 = String::from("gz_");
        for chunk in compressed.chunks(3) {
            let b0 = chunk[0];
            let b1 = *chunk.get(1).unwrap_or(&0);
            let b2 = *chunk.get(2).unwrap_or(&0);
            b64.push(TABLE[(b0 >> 2) as usize] as char);
            b64.push(TABLE[(((b0 & 3) << 4) | (b1 >> 4)) as usize] as char);
            b64.push(if chunk.len() > 1 {
                TABLE[(((b1 & 15) << 2) | (b2 >> 6)) as usize] as char
            } else {
                '='
            });
            b64.push(if chunk.len() > 2 {
                TABLE[(b2 & 63) as usize] as char
            } else {
                '='
            });
        }
        let decoded = decode_plugin_source(&b64).unwrap().unwrap();
        assert_eq!(decoded, script);
        let info = script_info(&decoded);
        assert_eq!(info["name"], "Synthetic GZ");
        assert_eq!(info["version"], "2.1.0");
        assert!(decode_plugin_source("gz_!!!not-base64!!!").is_err());
    }

    #[test]
    fn script_info_skips_leading_line_comments_and_supports_modern_qualities() {
        let script = "// banner line 1\n// banner line 2\n/*\n * @name Commented Source\n * @version 3.0\n */\n";
        let info = script_info(script);
        assert_eq!(info["name"], "Commented Source");
        assert_eq!(info["version"], "3.0");
        let sanitized = sanitize_sources(&json!({
            "wy": {
                "type": "music",
                "actions": ["musicUrl"],
                "qualitys": ["128k", "320k", "flac", "flac24bit", "hires", "atmos", "master", "bogus"]
            }
        }))
        .unwrap();
        assert_eq!(
            sanitized["wy"]["qualitys"],
            json!(["128k", "320k", "flac", "flac24bit", "hires", "atmos", "master"])
        );
    }

    #[test]
    fn host_propagates_init_failed_and_rejects_bad_http_url_without_killing_child() {
        let mut host = Host::new().unwrap();
        let packets = host
            .execute(json!({
                "type": "load",
                "script": "lx.send(lx.EVENT_NAMES.inited, { status: false, message: '密钥已过期\\n' }).catch(()=>{});"
            }))
            .unwrap();
        assert!(packets.iter().any(|p| p["type"] == "init_failed" && p["message"] == "密钥已过期"));

        let mut host2 = Host::new().unwrap();
        let init = host2
            .execute(json!({
                "type": "load",
                "script": r#"
                    lx.on('request', () => new Promise((resolve) => {
                        lx.request('http://user:pass@example.com/bad', (err) => {
                            if (err) resolve('https://example.com/ok.flac');
                        });
                    }));
                    lx.send('inited', { sources: { kw: { type: 'music', actions: ['musicUrl'], qualitys: ['flac'] } } });
                "#
            }))
            .unwrap();
        assert!(init.iter().any(|p| p["type"] == "initialized"));
        let res = host2
            .execute(json!({
                "type": "call",
                "id": "r1",
                "event": { "source": "kw", "action": "musicUrl", "info": { "type": "flac", "musicInfo": { "id": "1" } } }
            }))
            .unwrap();
        assert!(res.iter().any(|p| p["type"] == "result" && p["value"] == "https://example.com/ok.flac"));
    }
}
