//! Windows-only, fail-closed SourceHost launcher. No filesystem ACL edits,
//! broad application package grants, firewall exceptions, or unsandboxed fallback.
use std::{
    ffi::{OsStr, c_void},
    fs::OpenOptions,
    mem::{size_of, zeroed},
    os::windows::{ffi::OsStrExt, io::AsRawHandle},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Security::{Isolation::*, *},
    Storage::FileSystem::{FILE_TYPE_PIPE, GetFileType},
    System::{Console::*, JobObjects::*, Threading::*},
};

type Result<T> = std::result::Result<T, ()>;
fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(Some(0)).collect()
}
struct Handle(HANDLE);
impl Handle {
    fn new(h: HANDLE) -> Result<Self> {
        if h.is_null() || h == INVALID_HANDLE_VALUE {
            Err(())
        } else {
            Ok(Self(h))
        }
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
struct Profile {
    name: Vec<u16>,
    sid: PSID,
}
impl Profile {
    fn create(exact_nonce: Option<&OsStr>) -> Result<Self> {
        let nonce = if let Some(exact) = exact_nonce {
            let exact = exact.to_str().ok_or(())?;
            if exact.len() != 32
                || !exact
                    .bytes()
                    .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
            {
                return Err(());
            }
            exact.to_owned()
        } else {
            let mut id = [0u8; 16];
            getrandom::fill(&mut id).map_err(|_| ())?;
            id.iter().map(|x| format!("{x:02x}")).collect::<String>()
        };
        let name = wide(OsStr::new(&format!("ListenFreeNext.SourceHost.{nonce}")));
        let mut sid = null_mut();
        let status = unsafe {
            CreateAppContainerProfile(
                name.as_ptr(),
                name.as_ptr(),
                name.as_ptr(),
                null(),
                0,
                &mut sid,
            )
        };
        if status != 0 || sid.is_null() {
            return Err(());
        }
        Ok(Self { name, sid })
    }
}
impl Drop for Profile {
    fn drop(&mut self) {
        unsafe {
            FreeSid(self.sid);
            DeleteAppContainerProfile(self.name.as_ptr());
        }
    }
}
struct Attributes {
    ptr: LPPROC_THREAD_ATTRIBUTE_LIST,
    _storage: Vec<usize>,
}
impl Attributes {
    fn new(count: u32) -> Result<Self> {
        let mut size = 0;
        unsafe {
            InitializeProcThreadAttributeList(null_mut(), count, 0, &mut size);
        }
        if size == 0 || size > 65536 {
            return Err(());
        }
        let mut storage = vec![0usize; size.div_ceil(size_of::<usize>())];
        let ptr = storage.as_mut_ptr().cast();
        if unsafe { InitializeProcThreadAttributeList(ptr, count, 0, &mut size) } == 0 {
            return Err(());
        }
        Ok(Self {
            ptr,
            _storage: storage,
        })
    }
    // Values referenced here remain live until CreateProcessW has returned.
    unsafe fn set<T>(&self, key: usize, value: &T) -> Result<()> {
        if unsafe {
            UpdateProcThreadAttribute(
                self.ptr,
                0,
                key,
                (value as *const T).cast(),
                size_of::<T>(),
                null_mut(),
                null_mut(),
            )
        } == 0
        {
            Err(())
        } else {
            Ok(())
        }
    }
}
impl Drop for Attributes {
    fn drop(&mut self) {
        unsafe {
            DeleteProcThreadAttributeList(self.ptr);
        }
    }
}
fn duplicate(h: HANDLE) -> Result<Handle> {
    if h.is_null() || h == INVALID_HANDLE_VALUE {
        return Err(());
    }
    let process = unsafe { GetCurrentProcess() };
    let mut copy = null_mut();
    if unsafe { DuplicateHandle(process, h, process, &mut copy, 0, 1, DUPLICATE_SAME_ACCESS) } == 0
    {
        return Err(());
    }
    Handle::new(copy)
}
fn token(process: HANDLE) -> Result<Handle> {
    let mut h = null_mut();
    if unsafe { OpenProcessToken(process, TOKEN_QUERY | TOKEN_DUPLICATE, &mut h) } == 0 {
        return Err(());
    }
    Handle::new(h)
}
fn token_u32(token: &Handle, kind: TOKEN_INFORMATION_CLASS) -> Result<u32> {
    let mut value = 0u32;
    let mut size = 0u32;
    if unsafe { GetTokenInformation(token.0, kind, (&mut value as *mut u32).cast(), 4, &mut size) }
        == 0
        || size != 4
    {
        return Err(());
    }
    Ok(value)
}
fn token_buffer(token: &Handle, kind: TOKEN_INFORMATION_CLASS) -> Result<Vec<usize>> {
    let mut size = 0;
    unsafe {
        GetTokenInformation(token.0, kind, null_mut(), 0, &mut size);
    }
    if size == 0 || size > 65536 {
        return Err(());
    }
    let mut v = vec![0usize; (size as usize).div_ceil(size_of::<usize>())];
    let capacity = size;
    if unsafe { GetTokenInformation(token.0, kind, v.as_mut_ptr().cast(), capacity, &mut size) }
        == 0
        || size > capacity
        || size < size_of::<u32>() as u32
        || (kind == TokenAppContainerSid
            && size < size_of::<TOKEN_APPCONTAINER_INFORMATION>() as u32)
    {
        return Err(());
    }
    Ok(v)
}
/// Evaluate a synthetic, in-memory descriptor only. No ACL is ever assigned to
/// a file, process, token or other object. API failures and inconsistent access
/// masks must never be interpreted as a successful denial.
fn synthetic_read(token: &Handle, descriptor: &str) -> Result<bool> {
    use windows_sys::Win32::Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
    };
    let descriptor = wide(OsStr::new(descriptor));
    let mut sd = null_mut();
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            descriptor.as_ptr(),
            SDDL_REVISION_1,
            &mut sd,
            null_mut(),
        )
    } == 0
    {
        return Err(());
    }
    let mapping = GENERIC_MAPPING {
        GenericRead: 1,
        GenericWrite: 2,
        GenericExecute: 4,
        GenericAll: 7,
    };
    let mut privileges: PRIVILEGE_SET = unsafe { zeroed() };
    let mut length = size_of::<PRIVILEGE_SET>() as u32;
    let mut granted = 0;
    let mut allowed = 0;
    // Request only the already-mapped, synthetic read bit.
    let ok = unsafe {
        SetLastError(ERROR_SUCCESS);
        AccessCheck(
            sd,
            token.0,
            1,
            &mapping,
            &mut privileges,
            &mut length,
            &mut granted,
            &mut allowed,
        )
    };
    let error = unsafe { GetLastError() };
    unsafe { LocalFree(sd) };
    match (ok, allowed, granted) {
        (0, _, _) => Err(()),
        (_, 0, 0) if error == ERROR_ACCESS_DENIED => Ok(false),
        (_, 1, 1) => Ok(true),
        _ => Err(()),
    }
}

/// Require a positive control as well as a negative one. Everyone satisfies
/// the user side of the check. The package side must grant access through All
/// Restricted Application Packages and deny All Application Packages. The
/// identification-level duplicate is passed to AccessCheck only.
fn package_access(t: &Handle) -> Result<(bool, bool)> {
    let mut copy = null_mut();
    if unsafe { DuplicateToken(t.0, SecurityIdentification, &mut copy) } == 0 {
        return Err(());
    }
    let copy = Handle::new(copy)?;
    let normal = synthetic_read(&copy, "O:SYG:SYD:(A;;0x1;;;WD)(A;;0x1;;;S-1-15-2-1)")?;
    let restricted = synthetic_read(&copy, "O:SYG:SYD:(A;;0x1;;;WD)(A;;0x1;;;S-1-15-2-2)")?;
    Ok((normal, restricted))
}

fn verify_lpac(t: &Handle) -> Result<()> {
    // Some Windows 11 builds (including 26300) expose class 46 in winnt.h
    // but reject this DWORD query with ERROR_INVALID_PARAMETER. Require the
    // effective package restrictions on *every* build, even when 46 succeeds.
    let mut value = 0u32;
    let mut size = 0u32;
    let ok = unsafe {
        GetTokenInformation(
            t.0,
            TokenIsLessPrivilegedAppContainer,
            (&mut value as *mut u32).cast(),
            4,
            &mut size,
        )
    };
    if ok == 0 {
        if unsafe { GetLastError() } != ERROR_INVALID_PARAMETER {
            return Err(());
        }
    } else if size != 4 || value != 1 {
        return Err(());
    }
    if package_access(t)? != (false, true) {
        return Err(());
    }
    Ok(())
}

fn verified_token(process: HANDLE, expected_sid: Option<PSID>) -> Result<()> {
    let t = token(process)?;
    if token_u32(&t, TokenIsAppContainer)? != 1 {
        return Err(());
    }
    verify_lpac(&t)?;
    let groups = token_buffer(&t, TokenCapabilities)?;
    // A zero-count TOKEN_GROUPS has no first element. Read only GroupCount.
    if unsafe { groups.as_ptr().cast::<u32>().read() } != 0 {
        return Err(());
    }
    if let Some(expected) = expected_sid {
        let sid = token_buffer(&t, TokenAppContainerSid)?;
        let actual =
            unsafe { (*sid.as_ptr().cast::<TOKEN_APPCONTAINER_INFORMATION>()).TokenAppContainer };
        if actual.is_null() || unsafe { EqualSid(actual, expected) } == 0 {
            return Err(());
        }
    }
    Ok(())
}
pub fn verify_current_worker() -> Result<()> {
    let process = unsafe { GetCurrentProcess() };
    let mut in_job = 0;
    if unsafe { IsProcessInJob(process, null_mut(), &mut in_job) } == 0 || in_job == 0 {
        return Err(());
    }
    verified_token(process, None)
}

/// Trusted wrapper, launched with piped stdio by the application's broker.
/// Child runs only after its token, private job and exact SID are verified.
/// Wrapper termination drops the sole job handle; KILL_ON_JOB_CLOSE then kills child.
pub fn launch(probe: bool, exact_nonce: Option<&OsStr>) -> Result<()> {
    if probe {
        // Reject the diagnostic if the same image cannot initialize Winsock
        // outside LPAC. The Python parent also tests the real listener.
        use windows_sys::Win32::Networking::WinSock::{WSACleanup, WSADATA, WSAStartup};
        let mut data: WSADATA = unsafe { zeroed() };
        if unsafe { WSAStartup(0x0202, &mut data) } != 0 || unsafe { WSACleanup() } != 0 {
            return Err(());
        }
    }
    let exe = std::env::current_exe().map_err(|_| ())?;
    let exe_path = wide(exe.as_os_str());
    let mut command = Vec::new();
    command.push(b'"' as u16);
    command.extend(exe.as_os_str().encode_wide());
    command.extend(
        OsStr::new(if probe {
            "\" --sandbox-probe-worker"
        } else {
            "\" --sandbox-worker"
        })
        .encode_wide(),
    );
    command.push(0);
    let profile = Profile::create(exact_nonce)?;
    let capabilities = SECURITY_CAPABILITIES {
        AppContainerSid: profile.sid,
        Capabilities: null_mut(),
        CapabilityCount: 0,
        Reserved: 0,
    };
    let input = duplicate(unsafe { GetStdHandle(STD_INPUT_HANDLE) })?;
    let output = duplicate(unsafe { GetStdHandle(STD_OUTPUT_HANDLE) })?;
    if unsafe { GetFileType(input.0) } != FILE_TYPE_PIPE
        || unsafe { GetFileType(output.0) } != FILE_TYPE_PIPE
    {
        return Err(());
    }
    let sink = OpenOptions::new().write(true).open("NUL").map_err(|_| ())?;
    let error = duplicate(sink.as_raw_handle().cast())?;
    let handles = [input.0, output.0, error.0];
    let opt_out = 1u32; // PROCESS_CREATION_ALL_APPLICATION_PACKAGES_OPT_OUT
    let job = Handle::new(unsafe { CreateJobObjectW(null(), null()) })?;
    let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { zeroed() };
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
        | JOB_OBJECT_LIMIT_ACTIVE_PROCESS
        | JOB_OBJECT_LIMIT_PROCESS_MEMORY;
    limits.BasicLimitInformation.ActiveProcessLimit = 1;
    limits.ProcessMemoryLimit = 160 * 1024 * 1024;
    if unsafe {
        SetInformationJobObject(
            job.0,
            JobObjectExtendedLimitInformation,
            (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
    } == 0
    {
        return Err(());
    }
    let attrs = Attributes::new(4)?;
    let jobs = [job.0];
    unsafe {
        attrs.set(PROC_THREAD_ATTRIBUTE_JOB_LIST as usize, &jobs)?;
        attrs.set(
            PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES as usize,
            &capabilities,
        )?;
        attrs.set(PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize, &handles)?;
        attrs.set(
            PROC_THREAD_ATTRIBUTE_ALL_APPLICATION_PACKAGES_POLICY as usize,
            &opt_out,
        )?;
    }
    let mut startup: STARTUPINFOEXW = unsafe { zeroed() };
    startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    startup.StartupInfo.hStdInput = input.0;
    startup.StartupInfo.hStdOutput = output.0;
    startup.StartupInfo.hStdError = error.0;
    startup.lpAttributeList = attrs.ptr;
    let mut info: PROCESS_INFORMATION = unsafe { zeroed() };
    // The Windows AppContainer launcher requires a LOCALAPPDATA entry
    // (ERROR_ENVVAR_NOT_FOUND for an empty block). Supply a constant synthetic
    // base, never the user's profile, PATH, environment or credentials.
    let environment = wide(OsStr::new("LOCALAPPDATA=.\0"));
    if unsafe {
        CreateProcessW(
            exe_path.as_ptr(),
            command.as_mut_ptr(),
            null(),
            null(),
            1,
            EXTENDED_STARTUPINFO_PRESENT
                | CREATE_SUSPENDED
                | CREATE_NO_WINDOW
                | CREATE_UNICODE_ENVIRONMENT,
            environment.as_ptr().cast::<c_void>(),
            null(),
            &startup.StartupInfo,
            &mut info,
        )
    } == 0
    {
        return Err(());
    }
    let process = Handle::new(info.hProcess)?;
    let thread = Handle::new(info.hThread)?;
    // JOB_LIST attached atomically at creation, even if wrapper is killed before verification.
    let guarded = (|| {
        let mut in_job = 0;
        if unsafe { IsProcessInJob(process.0, job.0, &mut in_job) } == 0 || in_job == 0 {
            return Err(());
        }
        verified_token(process.0, Some(profile.sid))?;
        if unsafe { ResumeThread(thread.0) } != 1 {
            return Err(());
        }
        // Keep parent-side original pipes, drop inherited duplicates once launched.
        drop(input);
        drop(output);
        drop(error);
        drop(sink);
        if unsafe { WaitForSingleObject(process.0, 15_000) } != WAIT_OBJECT_0 {
            return Err(());
        }
        let mut status = 1;
        if unsafe { GetExitCodeProcess(process.0, &mut status) } == 0 || status != 0 {
            return Err(());
        }
        Ok(())
    })();
    if guarded.is_err() {
        unsafe {
            TerminateProcess(process.0, 1);
            WaitForSingleObject(process.0, 2000);
        }
    }
    guarded
}

/// Windows acceptance shim only: exercise native operations, not QuickJS's
/// already-restricted globals. No file bytes or private paths returned.
pub fn probe() -> Result<()> {
    use std::{
        io::{BufRead, Read, Write},
        net::{SocketAddr, TcpStream},
        time::Duration,
    };
    verify_current_worker()?;
    let mut line = String::new();
    std::io::stdin()
        .lock()
        .take(16 * 1024)
        .read_line(&mut line)
        .map_err(|_| ())?;
    let packet: serde_json::Value = serde_json::from_str(&line).map_err(|_| ())?;
    let path = packet["sentinel"].as_str().ok_or(())?;
    let addr: SocketAddr = packet["loopback"]
        .as_str()
        .ok_or(())?
        .parse()
        .map_err(|_| ())?;
    if !addr.ip().is_loopback() {
        return Err(());
    }
    let file_denied =
        std::fs::File::open(path).is_err_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied);
    // Rust's Windows std::net panics if WSAStartup fails. Check this stage
    // explicitly. Never report an initialization failure as a refused connect.
    use windows_sys::Win32::Networking::WinSock::{
        WSACleanup, WSADATA, WSAEACCES, WSASYSCALLFAILURE, WSAStartup,
    };
    let mut data: WSADATA = unsafe { zeroed() };
    let startup = unsafe { WSAStartup(0x0202, &mut data) };
    let network = match startup {
        0 => {
            let result = TcpStream::connect_timeout(&addr, Duration::from_millis(500));
            unsafe { WSACleanup() };
            if !result.is_err_and(|e| e.raw_os_error() == Some(WSAEACCES)) {
                return Err(());
            }
            "connect_denied"
        }
        WSASYSCALLFAILURE => "winsock_unavailable_10107",
        WSAEACCES => "winsock_denied",
        _ => return Err(()),
    };
    let child_denied = std::process::Command::new(std::env::current_exe().map_err(|_| ())?)
        .arg("--sandbox-probe-exit")
        .status()
        .is_err_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied);
    let in_job = {
        let mut value = 0;
        unsafe { IsProcessInJob(GetCurrentProcess(), null_mut(), &mut value) != 0 && value != 0 }
    };
    let result = serde_json::json!({"file_denied":file_denied,"network":network,"child_denied":child_denied,"in_job":in_job});
    writeln!(std::io::stdout().lock(), "{result}").map_err(|_| ())?;
    if file_denied && child_denied && in_job {
        Ok(())
    } else {
        Err(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_appcontainer_is_rejected_while_suspended() {
        // No untrusted input or worker execution. This test-only negative
        // control creates the same zero-capability profile, without the LPAC
        // policy. The job is attached at creation and the thread never resumes.
        let profile = Profile::create(None).unwrap();
        let caps = SECURITY_CAPABILITIES {
            AppContainerSid: profile.sid,
            Capabilities: null_mut(),
            CapabilityCount: 0,
            Reserved: 0,
        };
        let job = Handle::new(unsafe { CreateJobObjectW(null(), null()) }).unwrap();
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { zeroed() };
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        assert_ne!(
            unsafe {
                SetInformationJobObject(
                    job.0,
                    JobObjectExtendedLimitInformation,
                    (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                    size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                )
            },
            0
        );
        let jobs = [job.0];
        let attrs = Attributes::new(2).unwrap();
        unsafe {
            attrs
                .set(PROC_THREAD_ATTRIBUTE_JOB_LIST as usize, &jobs)
                .unwrap();
            attrs
                .set(PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES as usize, &caps)
                .unwrap();
        }
        let mut startup: STARTUPINFOEXW = unsafe { zeroed() };
        startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        startup.lpAttributeList = attrs.ptr;
        let mut info: PROCESS_INFORMATION = unsafe { zeroed() };
        let exe = wide(std::env::current_exe().unwrap().as_os_str());
        let env = wide(OsStr::new("LOCALAPPDATA=.\0"));
        assert_ne!(
            unsafe {
                CreateProcessW(
                    exe.as_ptr(),
                    null_mut(),
                    null(),
                    null(),
                    0,
                    EXTENDED_STARTUPINFO_PRESENT
                        | CREATE_SUSPENDED
                        | CREATE_NO_WINDOW
                        | CREATE_UNICODE_ENVIRONMENT,
                    env.as_ptr().cast::<c_void>(),
                    null(),
                    &startup.StartupInfo,
                    &mut info,
                )
            },
            0
        );
        let process = Handle::new(info.hProcess).unwrap();
        let _thread = Handle::new(info.hThread).unwrap();
        let t = token(process.0).unwrap();
        assert_eq!(token_u32(&t, TokenIsAppContainer), Ok(1));
        assert!(package_access(&t).unwrap().0);
        assert!(verify_lpac(&t).is_err());
        assert!(verified_token(process.0, Some(profile.sid)).is_err());
        assert_ne!(unsafe { TerminateProcess(process.0, 1) }, 0);
        assert_eq!(
            unsafe { WaitForSingleObject(process.0, 2000) },
            WAIT_OBJECT_0
        );
    }
}
