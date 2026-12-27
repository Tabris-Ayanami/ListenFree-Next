# Rust independent playback process — local milestone

The standalone `listenfree-core` binary runs the existing real playback thread,
audio decoder, device, queue, natural next-track handling and session storage
without GPUI. Client processes can disconnect/reconnect without stopping audio.
The normal GUI still owns its playback thread by default; the existing
opt-in independent core supports local files and, on Windows with a bound
portable profile, approved LX and authorized Bilibili items. The explicit independent-mode GUI can now start its private sibling core or
reattach to an already running authenticated instance. The explicit GUI-bound core now also owns autonomous Endless continuation
from the same read-only local SQLite catalog. Default product startup and
shutdown lifecycle remains integration work. GUI-bound independent
history, catalog, Windows idle inhibition and native system media ownership
are implemented as described below; physical Windows runtime acceptance
of the latter remains pending.

The Windows portable developer build script includes this binary beside the GUI. Ordinary product startup does not launch it automatically; the explicit acceptance route below does. Build it separately from `rust/listenfree`:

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

## Real GUI connection (local acceptance mode)

The existing developer bundle now includes an **opt-in** GUI connection to
the independently running local core. The normal application is unchanged
if the environment variable below is absent. Use a fresh isolated portable
developer bundle, and select a distinct, existing core profile directory.
Never point the test at personal account/source data.

```powershell
# In the built portable directory; no separate host terminal required.
$coreProfile = Join-Path $env:TEMP "ListenFreeCoreAcceptance"
New-Item -ItemType Directory -Force $coreProfile | Out-Null
$env:LISTENFREE_CORE_PROFILE = $coreProfile
$env:LISTENFREE_CORE_MODE = "local"
.\ListenFreeNext.exe

# Explicitly shut down the independent core after testing:
'{"action":{"op":"shutdown"}}' | .\listenfree-core.exe request $env:LISTENFREE_CORE_PROFILE
Remove-Item Env:LISTENFREE_CORE_PROFILE
Remove-Item Env:LISTENFREE_CORE_MODE
```

The GUI now checks the authenticated endpoint before starting the exact sibling
executable; two concurrent starts share a private launch lock and the existing
exclusive host lock protects the audio device. A stale lock file is not a
running host. It never silently starts a second in-process decoder or bypasses
bad authentication. The host survives GUI exit; reopening reuses the same
instance. An incompatible or inaccessible running host remains a visible
startup error, not something the GUI terminates. The command-line
`listenfree-core ensure <absolute-profile>` exercises catalog-free local startup
without GPUI. The GUI uses the sibling `serve-library` path; for a diagnostic
portable bundle `listenfree-core ensure-library <absolute-profile>` exercises
its exact catalog-bound launcher. A previously running catalog-free `serve`
host stays alive but cannot be reattached as a library-bound GUI host; explicitly
shut it down before testing this new mode. From the repository root, run
`python scripts/test-listenfree-core-autostart.py <absolute-core-executable>`.
The actual Linux regression launched eight concurrent short-lived startup
clients, reattached to the same instance after every client exited, verified
retained volume, rejected a second host and obtained a distinct stopped
instance after explicit shutdown. A separate actual Unix host lock without an
endpoint blocked auto-start and remained intact; releasing it allowed recovery.
This test uses no audio device or media;
it does not certify Windows process/WASAPI behavior. These are development/acceptance environment options,
not new SettingsPage product rows or OS startup registrations.

The existing library, queue, floating island, Now Playing and embedded lyric
UI use the authenticated IPC command path. The core is authoritative for the
queue, active track, playback time, volume and mode: GUI exit disconnects the
clients without stopping playback; relaunch restores the live queue rather
than replacing it with the GUI's old session. The command and event connections
are separate, a stale or unknown mutation is never replayed, and the fast
position-event lease is released when the last visible subscriber leaves.
In this opt-in mode the existing tray **Quit** and global Quit action send
one-shot authenticated shutdown for the currently observed host. They wait
off the UI thread for release of its host lock (queue, position, history and
system leases flushed before normal exit). A failed confirmation keeps the
UI open; no mutation is retried on a replacement host.

For a Windows core started by the validated sibling GUI, the original
notification-area icon now belongs to a dedicated native message-pump worker
in the core. The visible GUI keeps only its profile-scoped activation/hotkey
receiver; no duplicate icon. Play/Pause, Previous and Next use the real
core command queue with no UI. Toggle Window and Settings resolve the
profile-specific GUI window and verify its process executable, or start
the exact same verified sibling with the same authenticated profile/mode.
The shell worker owns no render device and updates the original tooltip
from authoritative track/metadata events. Explorer recovery uses the original
bounded retry/30-second probe cadence plus the native TaskbarCreated broadcast.
The original close-to-tray setting may fully unload the interface. If global
shortcuts are enabled, only a confirmed handoff of the exact saved five-key
group to the core HWND permits unloading; a fresh GUI confirms handback
before re-registering its local group. A conflict, stale settings, old host
or failed handoff preserves the GUI path. Desktop lyrics and other UI
windows still retain the hidden GUI.
With the native tray, disabling close-to-tray retains original full-player
exit semantics. Ordinary UI restart/crash still detaches. If native icon
initialization fails or a legacy core is attached, the existing GUI tray
fallback and old opt-in close-to-detach acceptance workflow remain available.
The default in-process route is not changed.
An explicit core shutdown persists its isolated session; reconnect to a newly
started host resets its instance identity. Use the normal application without
the variable for online sources not yet integrated in the core, or features
and other not-yet-integrated services. The opt-in Windows media
session is described below and still needs native OS acceptance.

Cloud actual Linux GPUI/PulseAudio acceptance covers three generated local
FLAC diagnostics, embedded cover/text tags, real pause/seek/volume, queue
identity, playback across all GUI clients exiting, actual virtual PCM,
automatic next track, first command after >20s idle, reopening the GUI and
reconnecting to a restarted core. Windows GNU x64 link is a cross-build;
Windows MSVC, DPAPI and physical WASAPI/D3D11 runtime require local acceptance.


The independent core now also supplies the existing EQ graph's actual input
and output frequency curves. The same production FFT analyzer is shared by
the ordinary GUI and independent core. Audio samples never cross IPC. Only
the bounded 240-point pre/post dB displays and clipping state travel over an
authenticated EQ viewer connection, and the last viewer disconnect releases
the FFT scratch and parks its original decoder tap.

## Optional Windows authorized online core

The ordinary core CLI `serve` remains local-only. On Windows, an explicitly
selected authorized mode (or manually started `serve-authorized` core) can own approved LuoXue JS and explicitly
authorized Bilibili playback queues (including mixed local entries). It must be the
`listenfree-core.exe` in the **same verified portable bundle** as
`ListenFreeNext.exe` and the official sibling `listenfree-sourcehost.exe`.
The core session profile is still a different absolute directory from the
GUI data folder. The core never accepts a script body, cookie, signed audio
URL or arbitrary origin over IPC. The exact selected source generation and
durable origin approval are checked at the queue boundary and again by the
existing Windows LPAC SourceHost and HTTPS broker on actual resolve, seek,
next-track pre-opening and refresh. Revocation remains effective in the
core even if the GUI is closed.

Use the existing source-manager workflow inside the portable GUI to import
your own lawful source, approve the exact origins and explicitly reconnect.
Do not send source scripts or credentials to anyone. Quit the ordinary GUI,
then in the same portable directory:

```powershell
# Same verified bundle; isolated absolute core session directory.
$coreProfile = Join-Path $env:TEMP "ListenFreeAuthorizedCoreAcceptance"
New-Item -ItemType Directory -Force $coreProfile | Out-Null
$env:LISTENFREE_CORE_PROFILE = $coreProfile
$env:LISTENFREE_CORE_MODE = "authorized"
.\ListenFreeNext.exe

# After testing, explicitly stop the core and remove both environment options:
'{"action":{"op":"shutdown"}}' | .\listenfree-core.exe request $coreProfile
Remove-Item Env:LISTENFREE_CORE_PROFILE
Remove-Item Env:LISTENFREE_CORE_MODE
```

The authorized choice is explicit, Windows-only, and refuses an already running
local-only core; it does not silently upgrade permissions or change accounts.
A fresh GUI must still explicitly reconnect the selected source in Settings
to enable the existing catalog and lyric controls. Core playback itself
uses its durable approved identity, independently of a live GUI probe.
If the source changes, prior queue occurrences remain visible but old
authorization cannot be reused. Bilibili additionally requires the original
opt-in switch and valid locally stored DPAPI account; each explicit playlist/
track action creates or captures the persistent grant generation. The core
validates the same generation, obtains only account-authorized DASH audio,
and sends the CDN only the exact provider-returned HTTPS URI and video
referrer, never the Cookie. No signed URI is persisted or sent over IPC.
Disabling or signing out invalidates prepared/active media. Other provider
identities and arbitrary HTTP URLs are not accepted by this core route. Endless
uses only the same explicit local catalog, never an implicit network search. Protocol v3 rejects an older independently running v1 or v2
core; shut the old instance down before testing the new portable bundle.
Linux explicitly rejects `serve-authorized`; no unsandboxed source execution
fallback is provided. Explicit Windows runtime verification of the LPAC and
actual authorized source is required; cloud tests use synthetic identity,
grant, local files and rejection tests only, never external protected music.

## Independent Endless continuation

The existing five playback modes remain unchanged. In explicit GUI independent
mode, long-press the original mode button to select Endless (无尽); the core
now uses the identical bounded catalog selector as the in-process GUI.
Catalog identity is derived from the actual same sibling application profile,
not from a path sent by a client. It is bound to the authenticated endpoint;
attachment/reconnect rejects a changed library profile. Plain `serve` and
`ensure` retain the standalone catalog-free behavior and reject Endless.
Authorized Windows mode also has the local-catalog binding, independently
of the existing online source permission.

The core opens the actual `library.db` read-only on each requested candidate;
there is no migration, library write, import scan, idle connection or second
catalog copy. It validates database and SQLite sidecar paths, observes a
library that is created or refreshed after startup, skips missing/remote
entries, preserves catalog IDs, and prefers a different local track. Database
and file metadata work occurs off the playback pump, with one blocking
file-stat batch, a bounded timeout and generation cancellation. The audio
engine still owns pre-opening, queue mutation, cancellation and actual EOF
continuation. Mode changes cancel stale candidates; the UI does not need to
remain open to run this logic.

From the repository root with an actual working audio endpoint:
`python scripts/test-listenfree-core-endless.py <absolute-core-executable>`.
The test creates a temporary, verified portable bundle, synthetic tones and
an isolated SQLite catalog; it never opens a real user profile. Linux
PulseAudio null-sink execution accepted the catalog created after host
startup, advanced at actual EOF after every client disconnected, appended
the correct different track with its actual database IDs, rejected Endless
in a catalog-free host, retained the same core instance on reconnect,
stopped after canceling Endless, and persisted the mode without autoplay
on restart. The SQLite file remained unchanged. The actual virtual sink
captured 614,326 s16le samples, 571,968 nonzero. The existing standalone
core and local UI catalog tests remain separate. This is real virtual
audio, not a physical Windows sound-device or gapless timing measurement.

### Listening history during independent playback

The profile-bound core is the single writer of playback listening statistics
when the GUI uses independent mode. It observes authoritative song/state and
position events in their actual playback order (250 ms background cadence);
the GUI only mirrors those events and reads the shared statistics. Embedded
mode retains the same accumulator and existing tables. Local tracks resolve
metadata from the actual library; authorized online identities remain stable
across URL/quality changes and no signed URL is persisted.

The core opens the existing profile database only when a batch needs writing,
without migrations or database creation. Both modes use the original
`listen_event` and `listen_track_meta` tables and an atomic writer transaction.
Pause, track change and explicit shutdown flush completed seconds; shutdown
waits for the ordered writer barrier without blocking the audio device thread.
The catalog selector itself remains read-only. The standalone catalog-free
diagnostic core does not write history.

With an isolated real default audio device or virtual PulseAudio sink:
`python scripts/test-listenfree-core-history.py <absolute-core-executable>`.
Uses only synthetic WAV and a temporary portable profile, verifies detached
play, paused seek, history identity and metadata, partial-row shutdown, and
no duplication on restart. Physical Windows playback and UI reattachment
still require the Windows acceptance path.

### Existing Windows power preference during independent playback

The original `playback.preventSystemSleep` now belongs to the GUI-profile
bound Windows core when independent mode is selected. It uses the same
Win32 PowerRequest DisplayRequired + SystemRequired backend as embedded
playback, only while the real engine is Playing and the existing preference
is enabled. The GUI mirror never duplicates this request. Pause, stop,
disabling the setting, explicit authenticated shutdown and handle drop
release it; an unbound diagnostic core never acquires it. The dedicated
worker coalesces state edges without polling, and the audio thread does not
call Windows power APIs. Worker termination is bounded even if a native
request fails. No operating-system setting or permission is changed.
The Linux worker policy test does not exercise Windows power requests.

The authenticated snapshot advertises native power and history ownership
separately. A legacy core lacking these capability fields leaves the
visible GUI's previous behavior intact. A replacement core that changes
ownership cannot silently reattach behind the old window; reopen the GUI
so there is exactly one owner. This avoids double history/power ownership
while allowing old local diagnostic hosts to finish without being killed.

### Independent Windows system media controls

The bound Windows core has an event-driven SMTC service using the same
native controller previously owned only by the GUI. It creates an
invisible non-rendering top-level Win32 window and has a dedicated MTA
message pump with a kernel wake event; there is no GUI, polling timer or
audio work on that thread. Actual engine events reduce to the latest track,
state, timeline (whole seconds), cover, repeat and shuffle. A new track
retires the old cover and metadata, and stopping clears the session. Button,
seek, repeat and shuffle callbacks send commands through the real playback
interface with weak ownership. Explicit shutdown disables the session.

The authenticated snapshot advertises `system_media_owned`; a visible
GUI does not create a second session when the new core owns it, while
legacy core or initialization-failure fallback retains the existing
GUI controller. As with history/power ownership, a changed owner requires
reopening the GUI rather than silently introducing duplicate controllers.
Native recognition of the hidden HWND, the media flyout and actual
hardware key handling require Windows local runtime acceptance.
