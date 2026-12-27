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
const JS_TIME: Duration = Duration::from_millis(500);
const JS_MEMORY: usize = 32 * 1024 * 1024;
const JS_STACK: usize = 512 * 1024;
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

    fn load(&mut self, script: &str) -> HostResult<()> {
        if self.loaded || script.is_empty() || script.len() > MAX_SCRIPT {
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
                    let emit = Func::from(move |packet: String| -> rquickjs::Result<()> {
                        let mut out = output.borrow_mut();
                        if Instant::now() >= deadline.get()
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
                    ctx.eval::<(), _>(script)?;
                    ctx.drain_jobs().map_err(|_| Error::Exception)?;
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
                    let valid_quality = selected["qualitys"].as_array().is_some_and(|a| {
                        quality.is_some() && a.iter().any(|v| v.as_str() == quality)
                    });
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
        let (mut packets, _) = std::mem::take(&mut *self.output.borrow_mut());
        for packet in &mut packets {
            match packet["type"].as_str() {
                Some("initialized") => {
                    if self.initialized {
                        return Err("duplicate_initialization");
                    }
                    let sources = packet["data"]["sources"]
                        .as_object()
                        .ok_or("invalid_sources")?;
                    if sources.is_empty()
                        || sources.len() > 6
                        || sources.iter().any(|(key, v)| {
                            !matches!(key.as_str(), "kw" | "kg" | "tx" | "wy" | "mg" | "local")
                                || v["type"].as_str() != Some("music")
                                || !v["actions"].is_array()
                                || !v["qualitys"].is_array()
                        })
                    {
                        return Err("invalid_sources");
                    }
                    self.sources = Value::Object(sources.clone());
                    self.initialized = true;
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
                            *packet =
                                json!({"type":"error","id":active,"code":"invalid_source_result"});
                        }
                    }
                }
                Some("http_request") => {
                    if !packet["url"].as_str().is_some_and(valid_http_url) {
                        return Err("invalid_http_url");
                    }
                }
                Some("http_cancel" | "timer_set" | "timer_cancel" | "update_available") => {}
                _ => return Err("invalid_outgoing_packet"),
            }
        }
        Ok(packets)
    }

    fn invoke<'a, A>(&self, method: &str, args: A) -> HostResult<()>
    where
        A: for<'js> rquickjs::function::IntoArgs<'js> + 'a,
    {
        let api = self.api.as_ref().ok_or("not_loaded")?.clone();
        self.context
            .with(|ctx| {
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
            })
            .map_err(|_| "script_execution_failed")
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

fn script_info(script: &str) -> Value {
    let mut info = json!({"name":"","description":"","version":"","author":"","homepage":"","rawScript":script});
    if let Some(header) = script
        .trim_start()
        .strip_prefix("/**")
        .and_then(|s| s.split_once("*/").map(|(h, _)| h))
    {
        for line in header.lines().take(32) {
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
