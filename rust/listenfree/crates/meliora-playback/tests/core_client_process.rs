//! Actual headless decoder and the same typed command/event contract the
//! GPUI broker will consume. Opt in only with a working default audio device.
use meliora_playback::{
    core_ipc::{Action, CoreClient, Request, client_session::LocalClientSession},
    events::{PlaybackCommand, PlaybackEvent},
    queue::QueueItemData,
    thread::PlaybackState,
};
use meliora_test_support::TestDir;
use std::{
    fs::File,
    io::Write,
    path::Path,
    process::{Child, Command, Stdio},
    sync::{Arc, RwLock},
    thread::sleep,
    time::Duration,
};
struct Host(Child);
impl Drop for Host {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn tone(path: &Path, frequency: f32) {
    let (rate, frames) = (48000u32, 48000u32 * 4);
    let mut file = File::create(path).unwrap();
    let n = frames * 4;
    file.write_all(b"RIFF").unwrap();
    file.write_all(&(36 + n).to_le_bytes()).unwrap();
    file.write_all(b"WAVEfmt ").unwrap();
    file.write_all(&16u32.to_le_bytes()).unwrap();
    file.write_all(&1u16.to_le_bytes()).unwrap();
    file.write_all(&2u16.to_le_bytes()).unwrap();
    file.write_all(&rate.to_le_bytes()).unwrap();
    file.write_all(&(rate * 4).to_le_bytes()).unwrap();
    file.write_all(&4u16.to_le_bytes()).unwrap();
    file.write_all(&16u16.to_le_bytes()).unwrap();
    file.write_all(b"data").unwrap();
    file.write_all(&n.to_le_bytes()).unwrap();
    let mut data = Vec::with_capacity(n as usize);
    for i in 0..frames {
        let value =
            (5000.0 * (std::f32::consts::TAU * frequency * i as f32 / rate as f32).sin()) as i16;
        data.extend_from_slice(&value.to_le_bytes());
        data.extend_from_slice(&value.to_le_bytes());
    }
    file.write_all(&data).unwrap();
}
#[test]
#[ignore = "requires an actual default audio device or isolated virtual PulseAudio sink"]
fn actual_core_client_keeps_queue_identity_and_reconnects() {
    let temp = TestDir::new("lf-core-client-process");
    let profile = temp.path().canonicalize().unwrap();
    let a = profile.join("a.wav");
    let b = profile.join("b.wav");
    tone(&a, 237.0);
    tone(&b, 391.0);
    let mut host = Host(
        Command::new(env!("CARGO_BIN_EXE_listenfree-core"))
            .arg("serve")
            .arg(&profile)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let endpoint = profile.join("listenfree-core/endpoint-v1.json");
    for _ in 0..100 {
        if endpoint.is_file() {
            break;
        }
        assert!(host.0.try_wait().unwrap().is_none());
        sleep(Duration::from_millis(50));
    }
    assert!(endpoint.is_file());
    let queue = Arc::new(RwLock::new(Arc::new(Vec::new())));
    let (mut client, _) = LocalClientSession::connect(&profile, queue.clone()).unwrap();
    assert!(
        client
            .execute(PlaybackCommand::SetVolume(0.1))
            .unwrap()
            .accepted
    );
    let update = client
        .execute(PlaybackCommand::ReplaceQueueWithIndex(
            vec![
                QueueItemData::new(a.clone(), Some(1), Some(10)),
                QueueItemData::new(b.clone(), Some(2), Some(20)),
            ],
            0,
        ))
        .unwrap();
    assert!(update.accepted && update.events.contains(&PlaybackEvent::QueueUpdated));
    assert_eq!(queue.read().unwrap()[0].get_db_id(), Some(1));
    let uid = queue.read().unwrap()[0].uid();
    for _ in 0..50 {
        let _ = client.wait(100).unwrap();
        if client.snapshot().position_ms > 50 {
            break;
        }
    }
    assert!(
        client.snapshot().state == PlaybackState::Playing && client.snapshot().position_ms > 50
    );
    client.reconnect(&profile).unwrap();
    assert_eq!(queue.read().unwrap()[0].uid(), uid);
    assert!(
        client
            .execute(PlaybackCommand::SetPositionBroadcastActive(true))
            .unwrap()
            .accepted
    );
    assert!(client.snapshot().position_broadcast_active);
    let instance = client.snapshot().instance;
    let mut viewer = CoreClient::connect(&profile).unwrap();
    let update = viewer
        .request(&Request {
            action: Action::Local {
                control:
                    meliora_playback::core_ipc::local_control::LocalControl::PositionBroadcast {
                        active: true,
                    },
            },
            expected_instance: Some(instance),
            known_revision: None,
            expected_revision: None,
            expected_uid: None,
        })
        .unwrap();
    assert!(update.snapshot.unwrap().position_broadcast_active);
    drop(viewer);
    // The primary viewer lease remains active after the second client leaves.
    for _ in 0..10 {
        let _ = client.refresh().unwrap();
        if client.snapshot().position_broadcast_active {
            break;
        }
        sleep(Duration::from_millis(20));
    }
    assert!(client.snapshot().position_broadcast_active);
    drop(client);
    // Virtual devices can stall when the build machine is busy. Leave clients
    // completely disconnected between bounded observations; do not infer
    // playback progress solely from wall time.
    sleep(Duration::from_millis(4300));
    let mut advanced = false;
    for _ in 0..16 {
        let (client, _) = LocalClientSession::connect(&profile, queue.clone()).unwrap();
        assert_eq!(client.snapshot().instance, instance);
        assert!(
            !client.snapshot().position_broadcast_active,
            "headless core retained visible-viewer lease"
        );
        if client.snapshot().current_path.as_ref() == Some(&b)
            && client.snapshot().state == PlaybackState::Playing
        {
            advanced = true;
            break;
        }
        eprintln!(
            "await natural boundary: {:?} {}ms",
            client.snapshot().current_path,
            client.snapshot().position_ms
        );
        drop(client);
        sleep(Duration::from_millis(750));
    }
    assert!(
        advanced,
        "core did not naturally advance while clients disconnected"
    );
    let mut stop = CoreClient::connect(&profile).unwrap();
    let response = stop
        .request(&Request {
            action: Action::Shutdown,
            known_revision: None,
            expected_instance: Some(instance),
            expected_revision: None,
            expected_uid: None,
        })
        .unwrap();
    assert!(response.accepted);
    assert!(host.0.wait().unwrap().success());
}
