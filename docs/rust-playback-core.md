# Rust independent playback process — local milestone

The standalone `listenfree-core` binary runs the existing real playback thread,
audio decoder, device, queue, natural next-track handling and session storage
without GPUI. Client processes can disconnect/reconnect without stopping audio.
It is an opt-in local-file service; the normal GUI still owns its playback
thread until its remote interface is integrated. Online authorization, catalog
ownership, endless-play catalog selection, album art, OS media/session controls
and the full GUI lifecycle remain integration work.

The Windows portable developer build script includes this binary beside the GUI; it does not launch it automatically. Build it separately from `rust/listenfree`:

```powershell
cargo build --locked -p meliora-playback --features online_sources --bin listenfree-core
# Terminal 1: explicit, isolated absolute profile (not the GUI profile)
.\target\debug\listenfree-core.exe serve C:\Temp\ListenFreeCoreTest
# Terminal 2: query then pass the returned queue_revision on replace
$snapshot = ('{"action":{"op":"snapshot"}}' | .\target\debug\listenfree-core.exe request C:\Temp\ListenFreeCoreTest | ConvertFrom-Json).snapshot
@{action=@{op="replace"; paths=@("C:\Temp\fixture.wav"); index=0}; expected_revision=$snapshot.queue_revision; expected_instance=$snapshot.instance} | ConvertTo-Json -Depth 5 -Compress | .\target\debug\listenfree-core.exe request C:\Temp\ListenFreeCoreTest
'{"action":{"op":"pause"}}' | .\target\debug\listenfree-core.exe request C:\Temp\ListenFreeCoreTest
'{"action":{"op":"shutdown"}}' | .\target\debug\listenfree-core.exe request C:\Temp\ListenFreeCoreTest
```

Create the chosen profile first. The replace request must include the actual instance and queue revision returned by snapshot. Use an owned local diagnostic audio
file. Never use personal media in repository fixtures. The service saves queue,
mode, volume and a track-scoped seek position in its own profile; explicit
shutdown flushes the session, restart does not autoplay. Disconnect is not
shutdown. Only one host per profile; clients authenticate with mutual
HMAC-SHA256 proof and encrypted, bounded ChaCha20-Poly1305 frames over IPv4
loopback. The endpoint secret is owner-only on Unix and protected with user
DPAPI on Windows; there is no machine-wide listener or service installation.
The playback thread checks queue revision and active UID on indexed mutations
and seeks so a stale client cannot modify a newly substituted track. Snapshot
clients may omit unchanged queue contents using known_revision and wait on the
event cursor instead of polling continuously. This is not an OS sandbox or a
license to open unauthorized network media.

Run the repeatable synthetic stereo (or mono) smoke from the repository root with a working default audio device: `python scripts/test-listenfree-core.py <path-to-executable> 2` (or `1`). The test creates and removes its own isolated temporary profile. It checks actual decoder progress and controls, not physical output quality or gaplessness.
