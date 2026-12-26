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
    let (rate, frames) = (48000u32, 48000u32 * 8);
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
fn tray_configuration_requires_exact_core_instance_and_owned_shell() {
    use meliora_settings::interface::TrayIconStyle;
    let temp=TestDir::new("lf-core-tray-protocol");
    let profile=temp.path().canonicalize().unwrap();
    let mut host=Host(Command::new(env!("CARGO_BIN_EXE_listenfree-core"))
        .arg("serve").arg(&profile).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap());
    let endpoint=profile.join("listenfree-core/endpoint-v1.json");
    for _ in 0..100 {
        if endpoint.is_file(){break;}
        assert!(host.0.try_wait().unwrap().is_none());
        sleep(Duration::from_millis(50));
    }
    let mut client=CoreClient::connect(&profile).unwrap();
    let initial=client.request(&Request::snapshot(None)).unwrap().snapshot.unwrap();
    assert!(!initial.tray_owned);
    for (instance,revision) in [(None,None),(Some(initial.instance),Some(initial.queue_revision)),(Some(initial.instance),None)] {
        let answer=client.request(&Request { action: Action::ConfigureTray {enabled:false,style:TrayIconStyle::Dark},
            expected_instance:instance,expected_revision:revision,known_revision:None,expected_uid:None }).unwrap();
        assert!(!answer.accepted);
        assert!(answer.snapshot.is_none());
    }
    let after=client.request(&Request::snapshot(None)).unwrap().snapshot.unwrap();
    assert_eq!(initial.queue_revision,after.queue_revision);
    assert_eq!(initial.state,after.state);
    assert_eq!(initial.current_uid,after.current_uid);
    assert!(client.request(&Request {action:Action::Shutdown,known_revision:None,expected_instance:Some(initial.instance),
        expected_revision:None,expected_uid:None}).unwrap().accepted);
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
    // The core computes the same real spectrum from its decoder tap.
    // No PCM, raw samples or synthetic graph data is sent to the client.
    assert!(!client.snapshot().spectrum_active);
    let mut spectrum = CoreClient::connect(&profile).unwrap();
    let mut revision = None;
    let mut peak_hz = None;
    for _ in 0..40 {
        if let Some(frame) = spectrum.spectrum(true, revision).unwrap() {
            revision = Some(frame.revision);
            if frame.pre.len() == meliora_playback::dsp::spectrum_analysis::SPECTRUM_POINTS {
                let (index, db) = frame
                    .pre
                    .iter()
                    .enumerate()
                    .max_by(|a, b| a.1.total_cmp(b.1))
                    .unwrap();
                if *db > -70.0 {
                    peak_hz = Some(meliora_playback::dsp::spectrum_analysis::x_to_freq(
                        index as f32 / (frame.pre.len() - 1) as f32,
                        1.0,
                    ));
                    break;
                }
            }
        }
        sleep(Duration::from_millis(34));
    }
    let peak_hz = peak_hz.expect("real decoder spectrum never arrived");
    assert!(
        (peak_hz - 237.0).abs() < 100.0,
        "unexpected spectrum peak {peak_hz} Hz"
    );
    client.refresh().unwrap();
    assert!(client.snapshot().spectrum_active);
    // Apply a real -12 dB bell at the test tone through the same GUI
    // command contract. The post-EQ decoder tap must fall below pre-EQ,
    // not merely redraw a decorative response curve.
    use meliora_settings::equalizer::{EqBandKind, EqBandSettings, EqualizerSettings};
    let settings = EqualizerSettings {
        enabled: true,
        volume_compensation: false,
        bands: vec![EqBandSettings {
            kind: EqBandKind::Bell,
            frequency: 237.0,
            gain_db: -12.0,
            q: 1.0,
            enabled: true,
        }],
    };
    assert!(
        client
            .execute(PlaybackCommand::SetEqualizer(settings))
            .unwrap()
            .accepted
    );
    let mut difference = None;
    for _ in 0..70 {
        if let Some(frame) = spectrum.spectrum(true, revision).unwrap() {
            revision = Some(frame.revision);
            if frame.pre.len() == meliora_playback::dsp::spectrum_analysis::SPECTRUM_POINTS {
                let (index, pre) = frame
                    .pre
                    .iter()
                    .enumerate()
                    .max_by(|a, b| a.1.total_cmp(b.1))
                    .unwrap();
                if *pre > -70.0 {
                    let diff = frame.post[index] - *pre;
                    if diff < -5.0 {
                        difference = Some(diff);
                        break;
                    }
                }
            }
        }
        sleep(Duration::from_millis(34));
    }
    eprintln!(
        "actual decoder spectrum peak {peak_hz:.1}Hz, post-pre {:.2}dB",
        difference.expect("remote EQ did not affect actual audio tap")
    );
    assert!(
        client
            .execute(PlaybackCommand::SetEqualizer(EqualizerSettings::default()))
            .unwrap()
            .accepted
    );
    drop(spectrum);
    for _ in 0..20 {
        client.refresh().unwrap();
        if !client.snapshot().spectrum_active {
            break;
        }
        sleep(Duration::from_millis(20));
    }
    assert!(
        !client.snapshot().spectrum_active,
        "hidden equalizer retained its audio tap"
    );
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
    let remain = client
        .snapshot()
        .duration_ms
        .unwrap_or(8000)
        .saturating_sub(client.snapshot().position_ms);
    let next_path = if client.snapshot().current_path.as_ref() == Some(&a) {
        b.clone()
    } else {
        a.clone()
    };
    drop(client);
    // Virtual devices can stall when the build machine is busy. Leave clients
    // completely disconnected between bounded observations; do not infer
    // playback progress solely from wall time.
    sleep(Duration::from_millis(remain.saturating_add(350)));
    let mut advanced = false;
    for _ in 0..16 {
        let (client, _) = LocalClientSession::connect(&profile, queue.clone()).unwrap();
        assert_eq!(client.snapshot().instance, instance);
        assert!(
            !client.snapshot().position_broadcast_active,
            "headless core retained visible-viewer lease"
        );
        if client.snapshot().current_path.as_ref() == Some(&next_path)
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

#[cfg(not(windows))]
#[test]
fn production_authorized_mode_never_falls_back_to_unsandboxed_linux() {
    let root = TestDir::new("lf-authorized-mode-denied");
    let profile = root.path().canonicalize().unwrap();
    let result = Command::new(env!("CARGO_BIN_EXE_listenfree-core"))
        .arg("serve-authorized")
        .arg(&profile)
        .output()
        .unwrap();
    assert!(!result.status.success());
    assert!(!profile.join("listenfree-core/endpoint-v1.json").exists());
    assert!(String::from_utf8_lossy(&result.stderr).contains("no unsandboxed fallback"));
}
