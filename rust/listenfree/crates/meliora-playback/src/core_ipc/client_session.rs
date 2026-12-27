//! Off-UI-thread typed client. No reconnect or failure retries a mutation;
//! reconnect obtains a fresh authoritative snapshot and preserves remote UID
//! mappings only for the same host lifetime. A future GPUI broker can own this
//! session and forward the returned existing PlaybackEvents.
use super::{CoreClient, Request, Response, mirror::LocalMirror};
use crate::{
    events::{PlaybackCommand, PlaybackEvent},
    queue::QueueItemData,
};
use anyhow::{Context, Result, ensure};
use std::{
    path::Path,
    sync::{Arc, RwLock},
};

pub struct ClientUpdate {
    pub accepted: bool,
    pub message: Option<String>,
    pub events: Vec<PlaybackEvent>,
}
pub struct LocalClientSession {
    client: CoreClient,
    mirror: LocalMirror,
}
impl LocalClientSession {
    pub fn connect(
        profile: &Path,
        queue: Arc<RwLock<Arc<Vec<QueueItemData>>>>,
    ) -> Result<(Self, ClientUpdate)> {
        let client = CoreClient::connect(profile)?;
        let mut session = Self {
            client,
            mirror: LocalMirror::new(queue),
        };
        let response = session.client.request(&Request::snapshot(None))?;
        ensure!(
            response.accepted && response.snapshot.is_some(),
            "core did not provide an initial snapshot"
        );
        let update = session.ingest(response)?;
        Ok((session, update))
    }
    pub fn reconnect(&mut self, profile: &Path) -> Result<ClientUpdate> {
        let mut replacement = CoreClient::connect(profile)?;
        // Never carry an outstanding request or old known revision through
        // reconnect. The host validates the new authenticated endpoint first.
        let response = replacement.request(&Request::snapshot(None))?;
        ensure!(
            response.accepted && response.snapshot.is_some(),
            "core did not provide a reconnect snapshot"
        );
        // Reject before touching the live GUI queue, not only before emitting
        // events. A restarted core must not silently adopt a different source
        // profile/capability.
        ensure!(response.snapshot.as_ref().unwrap().authorized_source_profile
            == self.snapshot().authorized_source_profile, "core source profile changed on reconnect");
        ensure!(response.snapshot.as_ref().unwrap().catalog_profile == self.snapshot().catalog_profile,
            "core library profile changed on reconnect");
        ensure!(response.snapshot.as_ref().unwrap().idle_power_owned == self.snapshot().idle_power_owned
            && response.snapshot.as_ref().unwrap().history_owned == self.snapshot().history_owned
            && response.snapshot.as_ref().unwrap().system_media_owned == self.snapshot().system_media_owned
            && response.snapshot.as_ref().unwrap().tray_owned == self.snapshot().tray_owned
            && response.snapshot.as_ref().unwrap().background_hotkeys_supported == self.snapshot().background_hotkeys_supported,
            "core background ownership changed; reopen the GUI to reconnect safely");
        let update = self.ingest(response)?;
        self.client = replacement;
        Ok(update)
    }
    pub fn snapshot(&self) -> &super::Snapshot {
        self.mirror
            .snapshot()
            .expect("session initialized by full snapshot")
    }
    fn ingest(&mut self, response: Response) -> Result<ClientUpdate> {
        let events = response
            .snapshot
            .map(|snapshot| self.mirror.ingest(snapshot))
            .transpose()?
            .unwrap_or_default();
        Ok(ClientUpdate {
            accepted: response.accepted,
            message: response.message,
            events,
        })
    }
    pub fn execute(&mut self, command: PlaybackCommand) -> Result<ClientUpdate> {
        let request = Request::from_local_command(
            command,
            self.mirror.snapshot().context("core snapshot missing")?,
        )?;
        let response = self.client.request(&request)?;
        self.ingest(response)
    }
    pub fn refresh(&mut self) -> Result<ClientUpdate> {
        let request = Request::snapshot_since(self.snapshot());
        let response = self.client.request(&request)?;
        self.ingest(response)
    }
    pub fn wait(&mut self, timeout_ms: u64) -> Result<ClientUpdate> {
        let request = Request::wait_after(self.snapshot(), timeout_ms);
        let response = self.client.request(&request)?;
        self.ingest(response)
    }
}
