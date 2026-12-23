//! Developer-only fixture adapter using the actual OnlineSourceProvider seam.
//! Fixed synthetic script/identity, exact loopback origin; it is not a real
//! provider or a sandbox for untrusted scripts. Never enabled by default.
use super::lx_host::{FixtureBroker, Session, SourceHostTransport};
use super::{OnlineIdentity, OnlineSourceProvider, OnlineTrackMatch, RefreshContext};
use crate::sync::RecoveredMutex;
use serde_json::json;
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
};

const TITLE: &str = "ListenFree synthetic online track";
const ARTIST: &str = "Synthetic resolver";
const ALBUM: &str = "Synthetic fixture";

struct FixtureConfig {
    executable: PathBuf,
    origin: String,
    broker: Arc<FixtureBroker>,
}
static CONFIG: OnceLock<FixtureConfig> = OnceLock::new();
// The fixture intentionally exposes only two possible transient paths for one
// title; the stable mapping is derived, not persisted as signed URL data.
static PATHS: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub fn fixture_identity() -> OnlineIdentity {
    OnlineIdentity::ListenFreeSource {
        script_id: "listenfree-fixed-fixture-v1".into(),
        source: "kw".into(),
        track_id: "synthetic-track-1".into(),
        quality: "flac".into(),
    }
}

pub fn display() -> (&'static str, &'static str, &'static str) {
    (TITLE, ARTIST, ALBUM)
}

/// Called only by the explicit developer CLI smoke mode. No personal script,
/// arbitrary origin, address search or user credentials are loaded.
pub fn install_fixture(executable: PathBuf, origin: &str) -> Result<(), &'static str> {
    let executable = std::fs::canonicalize(executable).map_err(|_| "fixture child unavailable")?;
    let broker = FixtureBroker::new(origin).map_err(|_| "invalid fixture origin")?;
    let origin = origin.trim_end_matches('/').to_owned();
    CONFIG
        .set(FixtureConfig {
            executable,
            origin,
            broker: Arc::new(broker),
        })
        .map_err(|_| "fixture already installed")
}

pub async fn resolve_fixture() -> Option<String> {
    let config = CONFIG.get()?;
    let resolver = format!("{}/resolve", config.origin);
    let script = format!(
        r#"lx.on('request', e => new Promise((resolve,reject)=>{{
        if(e.source!=='kw'||e.action!=='musicUrl'||e.info.type!=='flac'||e.info.musicInfo.id!=='synthetic-track-1') return reject(Error('identity mismatch'));
        lx.request({},{{}},(err,resp,body)=>err||resp.statusCode!==200?reject(Error('resolver rejected')):resolve(body.url));
    }}));lx.send('inited',{{sources:{{kw:{{name:'Fixed synthetic source',type:'music',actions:['musicUrl'],qualitys:['flac']}}}}}});"#,
        json!(resolver)
    );
    let event = json!({"source":"kw","action":"musicUrl","info":{"type":"flac","musicInfo":{"id":"synthetic-track-1"}}});
    let response =
        Session::run_trusted_fixture(&config.executable, config.broker.clone(), &script, event)
            .await
            .ok()?;
    let url = response.as_str()?;
    config.broker.validate_result_url(url).ok()?;
    // The decoder currently treats media URLs separately from resolver requests.
    // Keep the developer fixture constrained to the two exact expected URLs.
    if url != format!("{}/expired.flac", config.origin)
        && url != format!("{}/fresh.flac", config.origin)
    {
        return None;
    }
    {
        let mut paths = PATHS.lock_recovered();
        if !paths.iter().any(|p| p == url) {
            if paths.len() >= 2 {
                return None;
            }
            paths.push(url.to_owned());
        }
    }
    Some(url.to_owned())
}

pub fn media_access(identity: &OnlineIdentity) -> Option<crate::media::http_source::MediaAccess> {
    if *identity != fixture_identity() {
        return None;
    }
    let config = CONFIG.get()?;
    Some(crate::media::http_source::MediaAccess::Fixture {
        origin: config.origin.clone(),
    })
}

pub struct FixtureSource;
#[async_trait::async_trait]
impl OnlineSourceProvider for FixtureSource {
    fn handles(&self, identity: &OnlineIdentity) -> bool {
        CONFIG.get().is_some() && *identity == fixture_identity()
    }
    fn identify_path(&self, path: &Path) -> Option<OnlineTrackMatch> {
        let url = path.to_str()?;
        if !PATHS.lock_recovered().iter().any(|p| p == url) {
            return None;
        }
        Some(OnlineTrackMatch {
            identity: fixture_identity(),
            title: TITLE.into(),
            artist: ARTIST.into(),
            album: ALBUM.into(),
        })
    }
    async fn refresh_url(
        &self,
        identity: &OnlineIdentity,
        _: &RefreshContext<'_>,
    ) -> Option<String> {
        if !self.handles(identity) {
            return None;
        }
        resolve_fixture().await
    }
}
