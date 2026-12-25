//! Formal local account boundary for the original ListenFree Cookie settings.
//! The UI submits only after user action; secrets never enter Settings, backups,
//! logs, URLs, SourceHost or library rows. Windows-only DPAPI, no plaintext fallback.
use serde_json::Value;
use std::{collections::HashSet,path::{Path,PathBuf}};
use zeroize::Zeroizing;

const MAX_COOKIE:usize=16*1024;
#[cfg(windows)]
const MAX_ENCRYPTED:usize=64*1024;
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub enum Provider { Netease, Bilibili }
impl Provider {
    pub const fn id(self)->&'static str{match self{Self::Netease=>"netease",Self::Bilibili=>"bilibili"}}
    fn required(self)->&'static [u8]{match self{Self::Netease=>b"MUSIC_U",Self::Bilibili=>b"SESSDATA"}}
}
#[derive(Debug,Clone,Copy,PartialEq,Eq,thiserror::Error)]
pub enum AccountError{
    #[error("invalid Cookie format")] Invalid,
    #[error("missing required account cookie")] Missing,
    #[error("account service unavailable")] Network,
    #[error("account verification protocol not yet available")] Unsupported,
    #[error("account not verified")] Unverified,
    #[error("protected credential store unavailable on this platform")] Platform,
    #[error("protected credential operation failed")] Storage,
}
/// Deliberately neither Clone nor Display; no raw value in Debug.
pub struct CookieSecret{provider:Provider,bytes:Zeroizing<Vec<u8>>}
impl std::fmt::Debug for CookieSecret{
    fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result{f.write_str("CookieSecret(<redacted>)")}
}
impl CookieSecret{
    /// UI has already normalized the original Cookie header and stripped
    /// attributes. Validate again at the transport boundary without copying
    /// values, reject smuggled headers/duplicate names.
    pub fn from_canonical(provider:Provider,bytes:Vec<u8>)->Result<Self,AccountError>{
        let secret=Zeroizing::new(bytes);
        if secret.is_empty()||secret.len()>MAX_COOKIE||secret.iter().any(|b|*b<0x20||*b==0x7f){return Err(AccountError::Invalid);}
        let mut names=HashSet::new();let mut has_required=false;
        for segment in secret.split(|b|*b==b';'){
            let segment=segment.trim_ascii();
            if segment.is_empty(){continue;}
            let pos=segment.iter().position(|b|*b==b'=').ok_or(AccountError::Invalid)?;
            let name=segment[..pos].trim_ascii();
            let value=segment[pos+1..].trim_ascii();
            if name.is_empty()||!name.iter().all(|b|b.is_ascii_alphanumeric()||b"!#$%&'*+.^_\x60|~-".contains(b))
                || !names.insert(name)
                || [b"path".as_slice(),b"domain",b"expires",b"max-age",b"samesite",b"secure",b"httponly"].iter().any(|v|name.eq_ignore_ascii_case(v))
            {return Err(AccountError::Invalid);}
            if name==provider.required() && !value.is_empty(){has_required=true;}
        }
        if !has_required{return Err(AccountError::Missing);}
        Ok(Self{provider,bytes:secret})
    }
    pub(crate) fn header(&self)->&[u8]{&self.bytes}
}
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct AccountProfile {pub provider:Provider,pub id:u64,pub name:String}
fn parse_profile(provider:Provider,value:&Value)->Result<AccountProfile,AccountError>{
    let (id,name)=match provider{
        Provider::Netease if value.get("code").and_then(Value::as_i64)==Some(200)=>
            (value.pointer("/profile/userId"),value.pointer("/profile/nickname")),
        Provider::Bilibili if value.get("code").and_then(Value::as_i64)==Some(0)&&value.pointer("/data/isLogin").and_then(Value::as_bool)==Some(true)=>
            (value.pointer("/data/mid"),value.pointer("/data/uname")),
        _=>return Err(AccountError::Unverified)
    };
    let id=id.and_then(Value::as_u64).filter(|n|*n>0).ok_or(AccountError::Unverified)?;
    let name=name.and_then(Value::as_str).map(str::trim).filter(|s|!s.is_empty()&&s.chars().count()<=256&&!s.chars().any(char::is_control))
        .ok_or(AccountError::Unverified)?.to_owned();
    Ok(AccountProfile{provider,id,name})
}
/// Carries a verified profile and the non-copyable secret only inside core.
pub struct VerifiedAccount {profile:AccountProfile,secret:CookieSecret}
impl VerifiedAccount{pub fn profile(&self)->&AccountProfile{&self.profile}}
/// The original Bilibili account check, fixed HTTPS origin, no redirects
/// and no cookies sent to playback CDN or to an arbitrary caller-supplied URL.
/// NetEase's encrypted original validation protocol remains unavailable until
/// its exact implementation is verified, not a guessed unauthenticated request.
pub async fn validate(provider:Provider,secret:CookieSecret)->Result<VerifiedAccount,AccountError>{
    if secret.provider!=provider{return Err(AccountError::Invalid);}
    if !cfg!(windows){return Err(AccountError::Platform);}
    if provider!=Provider::Bilibili{return Err(AccountError::Unsupported);}
    let mut header=zed_reqwest::header::HeaderValue::from_bytes(secret.header()).map_err(|_|AccountError::Invalid)?;
    header.set_sensitive(true);
    // Account requests carry credentials; unlike public catalog searches,
    // never inherit environment proxy or additional SSL_CERT_FILE trust.
    let client=zed_reqwest::Client::builder().https_only(true).no_proxy()
        .redirect_policy(zed_reqwest::redirect::Policy::none())
        .connect_timeout(std::time::Duration::from_secs(6))
        .timeout(std::time::Duration::from_secs(15)).build()
        .map_err(|_|AccountError::Network)?;
    let mut response=client.get("https://api.bilibili.com/x/web-interface/nav")
        .header("Cookie",header).header("Referer","https://www.bilibili.com/")
        .header("User-Agent","ListenFree Next").send().await.map_err(|_|AccountError::Network)?;
    if !response.status().is_success(){return Err(AccountError::Unverified);}
    const LIMIT:usize=2*1024*1024;
    if response.content_length().is_some_and(|n|n>LIMIT as u64){return Err(AccountError::Unverified);}
    let mut body=Vec::new();
    while let Some(chunk)=response.chunk().await.map_err(|_|AccountError::Network)?{
        if chunk.len()>LIMIT.saturating_sub(body.len()){return Err(AccountError::Unverified);}
        body.extend_from_slice(&chunk);
    }
    let value=serde_json::from_slice(&body).map_err(|_|AccountError::Unverified)?;
    let profile=parse_profile(provider,&value)?;
    Ok(VerifiedAccount{profile,secret})
}
pub struct AccountStore{root:PathBuf}
impl AccountStore{
    /// Never read legacy ListenFree credentials/cookies automatically.
    pub fn profile()->Self{Self{root:crate::paths::data_dir().join("provider-accounts")}}
    fn file(&self,provider:Provider)->PathBuf{self.root.join(format!("{}.dpapi",provider.id()))}
    /// Save only a verified account explicitly accepted by the UI. Atomic
    /// encrypted replacement; previously valid credentials survive failures.
    pub fn save_verified(&self,account:&VerifiedAccount)->Result<(),AccountError>{
        if account.secret.provider!=account.profile.provider{return Err(AccountError::Invalid);}
        platform_save(&self.root,&self.file(account.profile.provider),account.profile.provider,&account.secret)
    }
    /// Restoring does not imply logged-in status: validate again before use.
    pub fn load(&self,provider:Provider)->Result<Option<CookieSecret>,AccountError>{
        platform_load(&self.root,&self.file(provider),provider)
    }
    pub fn logout(&self,provider:Provider)->Result<(),AccountError>{
        platform_logout(&self.root,&self.file(provider))
    }
}
#[cfg(not(windows))]
fn platform_save(_: &Path,_: &Path,_:Provider,_:&CookieSecret)->Result<(),AccountError>{Err(AccountError::Platform)}
#[cfg(not(windows))]
fn platform_load(_: &Path,_: &Path,_:Provider)->Result<Option<CookieSecret>,AccountError>{Err(AccountError::Platform)}
#[cfg(not(windows))]
fn platform_logout(_: &Path,_: &Path)->Result<(),AccountError>{Err(AccountError::Platform)}

#[cfg(windows)]
use windows_store::{save as platform_save,load as platform_load,logout as platform_logout};
#[cfg(windows)]
mod windows_store{
    use super::*;
    use sha2::{Sha256,Digest};
    use std::{fs::{self,OpenOptions},io::{Read,Write},os::windows::{ffi::OsStrExt,fs::MetadataExt},ptr};
    #[repr(C)] struct DataBlob{len:u32,data:*mut u8}
    #[link(name="crypt32")]
    unsafe extern "system"{
        fn CryptProtectData(input:*const DataBlob,description:*const u16,entropy:*const DataBlob,reserved:*const core::ffi::c_void,prompt:*const core::ffi::c_void,flags:u32,output:*mut DataBlob)->i32;
        fn CryptUnprotectData(input:*const DataBlob,description:*mut *mut u16,entropy:*const DataBlob,reserved:*const core::ffi::c_void,prompt:*const core::ffi::c_void,flags:u32,output:*mut DataBlob)->i32;
    }
    #[link(name="kernel32")]
    unsafe extern "system"{
        fn LocalFree(memory:*mut core::ffi::c_void)->*mut core::ffi::c_void;
        fn MoveFileExW(from:*const u16,to:*const u16,flags:u32)->i32;
    }
    fn protected_blob(root:&Path,provider:Provider,bytes:&[u8],protect:bool)->Result<Zeroizing<Vec<u8>>,AccountError>{
        let mut entropy: [u8;32]=Sha256::new().chain_update(b"ListenFreeNext/Account/v1\0").chain_update(root.to_string_lossy().as_bytes()).chain_update(provider.id()).finalize().into();
        let input=DataBlob{len:u32::try_from(bytes.len()).map_err(|_|AccountError::Storage)?,data:bytes.as_ptr() as *mut u8};
        let entropy_blob=DataBlob{len:32,data:entropy.as_mut_ptr()};
        let mut out=DataBlob{len:0,data:ptr::null_mut()};
        // SAFETY: all DATA_BLOB buffers stay valid throughout the call; DPAPI
        // owns output and LocalFree releases it. No UI prompt or machine-wide key.
        let ok=unsafe{if protect{CryptProtectData(&input,ptr::null(),&entropy_blob,ptr::null(),ptr::null(),1,&mut out)}
            else{CryptUnprotectData(&input,ptr::null_mut(),&entropy_blob,ptr::null(),ptr::null(),1,&mut out)}};
        entropy.fill(0);
        if ok==0||out.data.is_null(){return Err(AccountError::Storage);}
        let n=out.len as usize;
        let result=if n>0&&n<=MAX_ENCRYPTED {
            // SAFETY: successful DPAPI return owns exactly n initialized bytes.
            let slice=unsafe{std::slice::from_raw_parts(out.data,n)};
            Ok(Zeroizing::new(slice.to_vec()))
        }else{Err(AccountError::Storage)};
        // Clear plaintext DPAPI output explicitly before freeing.
        unsafe{if !protect&&n<=MAX_ENCRYPTED{for i in 0..n{ptr::write_volatile(out.data.add(i),0);}}LocalFree(out.data.cast());}
        result
    }
    fn valid_dir(path:&Path)->Result<(),AccountError>{
        let meta=fs::symlink_metadata(path).map_err(|_|AccountError::Storage)?;
        if !meta.is_dir()||meta.file_attributes()&0x400!=0{return Err(AccountError::Storage);}
        Ok(())
    }
    fn regular(path:&Path)->Result<Option<fs::Metadata>,AccountError>{
        match fs::symlink_metadata(path){
            Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Ok(None),
            Ok(m) if m.is_file()&&m.file_attributes()&0x400==0=>Ok(Some(m)),
            _=>Err(AccountError::Storage)
        }
    }
    pub(super) fn save(root:&Path,path:&Path,provider:Provider,secret:&CookieSecret)->Result<(),AccountError>{
        valid_dir(root.parent().ok_or(AccountError::Storage)?)?;
        match fs::create_dir(root){Ok(())=>{},Err(e)if e.kind()==std::io::ErrorKind::AlreadyExists=>{},_=>return Err(AccountError::Storage)}
        valid_dir(root)?;regular(path)?;
        let encrypted=protected_blob(root,provider,secret.header(),true)?;
        let temp=root.join(format!("credential-{:032x}.tmp",rand::random::<u128>()));
        let mut created=false;
        let result=(||{
            let mut f=OpenOptions::new().write(true).create_new(true).open(&temp).map_err(|_|AccountError::Storage)?;
            created=true;
            f.write_all(&encrypted).and_then(|_|f.sync_all()).map_err(|_|AccountError::Storage)?;
            drop(f);valid_dir(root)?;regular(path)?;
            let wide=|p:&Path|p.as_os_str().encode_wide().chain(Some(0)).collect::<Vec<_>>();
            let (from,to)=(wide(&temp),wide(path));
            // Atomic replacement within the same directory, write through.
            if unsafe{MoveFileExW(from.as_ptr(),to.as_ptr(),1|8)}==0{return Err(AccountError::Storage);}
            Ok(())
        })();
        if result.is_err()&&created{let _=fs::remove_file(&temp);}
        result
    }
    pub(super) fn load(root:&Path,path:&Path,provider:Provider)->Result<Option<CookieSecret>,AccountError>{
        match fs::symlink_metadata(root){Err(e)if e.kind()==std::io::ErrorKind::NotFound=>return Ok(None),_=>valid_dir(root)?}
        let Some(m)=regular(path)?else{return Ok(None);};
        if m.len()==0||m.len()>MAX_ENCRYPTED as u64{return Err(AccountError::Storage);}
        let mut encrypted=Vec::new();
        fs::File::open(path).map_err(|_|AccountError::Storage)?.take(MAX_ENCRYPTED as u64+1).read_to_end(&mut encrypted).map_err(|_|AccountError::Storage)?;
        if encrypted.len()>MAX_ENCRYPTED{return Err(AccountError::Storage);}
        let mut plaintext=protected_blob(root,provider,&encrypted,false)?;
        CookieSecret::from_canonical(provider,std::mem::take(&mut *plaintext)).map(Some)
    }
    pub(super) fn logout(root:&Path,path:&Path)->Result<(),AccountError>{
        match fs::symlink_metadata(root){Err(e)if e.kind()==std::io::ErrorKind::NotFound=>return Ok(()),_=>valid_dir(root)?}
        if regular(path)?.is_some(){fs::remove_file(path).map_err(|_|AccountError::Storage)?;}Ok(())
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    use serde_json::json;
    #[test]fn canonical_boundary_and_redaction(){
        let input=b"SESSDATA=synthetic==; buvid3=fixture".to_vec();
        let secret=CookieSecret::from_canonical(Provider::Bilibili,input).unwrap();
        assert!(!format!("{secret:?}").contains("synthetic"));
        assert_eq!(CookieSecret::from_canonical(Provider::Bilibili,b"SESSDATA=x; SESSDATA=y".to_vec()).unwrap_err(),AccountError::Invalid);
        assert_eq!(CookieSecret::from_canonical(Provider::Bilibili,b"SESSDATA=x\r\nAuthorization:y".to_vec()).unwrap_err(),AccountError::Invalid);
        assert_eq!(CookieSecret::from_canonical(Provider::Netease,b"SESSDATA=x".to_vec()).unwrap_err(),AccountError::Missing);
        assert!(CookieSecret::from_canonical(Provider::Bilibili,b"SESSDATA=; buvid3=x".to_vec()).is_err());
    }
    #[test]fn requires_actual_verified_identity(){
        assert!(parse_profile(Provider::Bilibili,&json!({"code":0,"data":{"isLogin":false,"mid":7,"uname":"fixture"}})).is_err());
        let profile=parse_profile(Provider::Bilibili,&json!({"code":0,"data":{"isLogin":true,"mid":7,"uname":"fixture"}})).unwrap();
        assert_eq!(profile.id,7);
        assert!(parse_profile(Provider::Netease,&json!({"code":200,"profile":{"userId":0,"nickname":"fixture"}})).is_err());
    }
}
