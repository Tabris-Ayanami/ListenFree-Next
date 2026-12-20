# Native playback process, first integration point

`ListenFreeNextCore.exe` is the native headless process. It owns the Media
Foundation decoder, PCM ring and event-driven WASAPI device in the same
`listenfree_audio` library as the GUI. No network listeners, service
installation, other-machine access or PCM transport are involved.

The GUI connects on its broker thread via a per-user, per-Windows-session
named pipe. The pipe rejects remote connections, and access is limited by the
current user's SID. The client also checks the server process session, SID
and executable path. There is one connected UI at a time. The child is
launched with handle inheritance disabled, resolving its path beside the GUI.

Closing the GUI drops the connection but does not stop the audio object.
The core owns the ordered local queue and starts the next track at EOF,
even with no connected window. A new GUI can attach to the current progress,
volume, and UTF-8 track title, then restores the ordered queue view with
the current row highlighted. It does not reconstruct the full library list,
metadata, or previous page. These local transitions restart the output
session and are not gapless. The queue is memory-only. This revision uses
a new local pipe name; stop an earlier build before testing this one.

Ctrl+Shift+Q explicitly stops audio and clears the successor. If the user
closes immediately, the UI keeps processing messages until it sees an idle
acknowledgement or reports a bounded failure. Plain close still disconnects
without sending Stop. Idle cores retire about 15 seconds after disconnect.
Paused sessions are retained until stopped or resumed and drained.

The server uses overlapped I/O and local-only access. See Microsoft's
[CreateNamedPipeW documentation](https://learn.microsoft.com/windows/win32/api/namedpipeapi/nf-namedpipeapi-createnamedpipew).

## LF1 local protocol

An LF-terminated UTF-8 line, at most 16,384 bytes before LF, contains fields
separated by tabs. CRLF is accepted. No embedded control characters, NULs,
or extra fields. Syntax: `LF1<TAB>id<TAB>operation[<TAB>argument]<LF>`.
Request IDs are strictly increasing positive uint64 values per process;
duplicate and out-of-order valid commands do not mutate playback. A malformed
request does not consume an ID. A well-formed request that fails execution
does consume its ID. A truncated final line is discarded. Closing stdin stops playback and closes the diagnostic process. When serving
the private pipe instead, disconnect resets request IDs but leaves the core
revision and playback state intact.

| Operation | Argument |
|---|---|
| status, pause, resume, stop, quit | none |
| open | one absolute drive-qualified file path (UTF-8) |
| queue | zero-based initial index and up to 256 absolute paths, separated by vertical bars (subject to the 16 KiB message limit) |
| next, previous, restart, queue_view | none |
| select | queue version, a vertical bar, and a zero-based row |
| shuffle | 0 or 1 |
| seek | position, 0 to 10,000 basis points of duration |
| volume | gain, 0 to 10,000 basis points |

Pause and resume set an explicit intent. Opening acknowledges the request;
a later status shows playing or the decoder/device error. Replies are
tab-delimited:
`LF1 id result state control_revision rate position duration missing gain seekable pause_requested hresult_hex track_id slot queue_version title`.
The status and queue-view replies send display filename stems on the private pipe, not paths.
Queue snapshots use `LFQ1 id queue_version count title...`. The GUI downloads
the list when the version changes and includes the displayed version in a
selection. A replaced list cannot make a stale click choose a different file. The control revision increments
on accepted control changes, not on every audio frame. Path validation is
not a sandbox; the process has only the current user's normal access.

## Reproduce

Build x64 using the native milestone build commands. In PowerShell:
```powershell
@("LF1`t1`tstatus","LF1`t2`tvolume`t2000","LF1`t2`tstop","LF1`t3`tquit") |
  .\build\Release\ListenFreeNextCore.exe
```

Expect status idle, a gain snapshot of 2000, `stale_id`, and a clean quit.
To exercise native audio interactively, launch the executable and send
`open` with a locally generated WAV and a fresh ID, followed by `status`,
`pause`, `resume`, and `quit`. Start with the volume low. Exit code 2
denotes a stream/framing failure, 3 a setup or output failure.
Cross-compilation and Linux parser tests do not run the Windows process.


The Windows CTest `core_client_smoke` uses an isolated endpoint, sets a volume,
disconnects, and checks the same volume and revision after reconnecting. It
requires no sound device and is compiled but not executed by the Linux
cross-build. To verify actual background sound, play a longer local WAV, close
the GUI, hear uninterrupted playback and reopen it at the advanced position.
Press Ctrl+Shift+Q to stop playback.


## Queue acceptance on Windows (not yet measured)

1. Use both generated synthetic files below. They have distinct pitches and
   names, and are created only on the local system.
2. Multi-select A and B, start A, then close the GUI during A. Keep it closed
   across the transition. Reopen during B; the floating island should show B,
   and B's playhead should have advanced. The queue view should show A and B in order, with B highlighted. Click A to confirm selection still works.
3. Separately, start A with B queued. Press Ctrl+Shift+Q and immediately close.
   Reopen and verify idle, not B. Repeat with a plain close to make sure it
   still continues. A Windows smoke binary checks idle Stop acknowledgement;
   the acoustic and GUI timing cases are hands-on checks.

```powershell
$dir = Join-Path $env:TEMP ("lf-queue-" + [guid]::NewGuid())
New-Item -ItemType Directory -Path $dir | Out-Null
$a = .\New-SmokeWave.ps1 -Path (Join-Path $dir "A-低音.wav") -Seconds 25 -Hz 330
$b = .\New-SmokeWave.ps1 -Path (Join-Path $dir "B-高音.wav") -Seconds 15 -Hz 660
.\ListenFreeNext.exe $a $b
```

## Local preparation

For sequential playback with a known duration, the core starts one preparation
attempt during the last 10 seconds. The next file is opened with Media
Foundation and decoded into its own bounded PCM ring (32,768 frames; at most
2 MiB of ring storage). No WASAPI output thread is started for the prepared file.
The ring limit is not a bound on Media Foundation's own transient memory.

The queue version, current track identity, and next slot identify a preparation.
Only a matching, ready decoder is promoted on a natural transition. Manual
navigation, seek, mode change, queue replacement, and Stop retire the old
preparation. An unready or failed candidate falls back to a normal open.
Shuffle is not speculatively prepared. The standby remains parked once its
prefill threshold is met; the current track does not wait for standby readiness.

Preparation alone does not preserve an open endpoint across tracks.
Compare the two locally generated WAVs via device loopback before claiming a
latency change. The Windows CTest `predecode_native_smoke` produces a temporary
WAV and checks Media Foundation can prefill and cancel without an active
WASAPI stream, plus cleanup after a bad path fails before PCM readiness. It
has only been cross-compiled on the cloud.

## Measure the two existing transition paths

Use short, generated clips in a quiet local Windows session. This plays both
clips at 20% stream volume; it does not record or upload any sound. The CSV
contains no paths. Example:

```powershell
$dir = Join-Path $env:TEMP ("lf-transition-" + [guid]::NewGuid())
New-Item -ItemType Directory -Path $dir | Out-Null
$a = .\New-SmokeWave.ps1 -Path (Join-Path $dir "A.wav") -Seconds 4 -Hz 330
$b = .\New-SmokeWave.ps1 -Path (Join-Path $dir "B.wav") -Seconds 2 -Hz 660
.\ListenFreeNextCheck.exe --transition $a $b 3
```

Each pair alternates normal open and staged promotion. The check uses the real
decoder and output code and rejects a failed preparation, unexpected silence
fill, or inconsistent frame counts. It writes QPC-based software times for
the interval from A's zero-padding observation to B's first PCM submission and
to B's successful WASAPI Start. These include controller scheduling, and do
not locate the last/first *audible* samples. Both paths still reopen the device.
Use the same physical output and settings; do not compare these numbers to
loopback or acoustic measurements. Use synthetic signal markers and device
loopback separately to claim an audible gap.

The diagnostic records whether the decoded client-side PCM descriptions
match exactly (PCM tag, rate, channels, frame size, container/valid bits and
speaker mask). It does not assume such a match means that the device is
unchanged or that output reuse is implemented. Windows timing is still
unmeasured. See [Microsoft's QPC timing guidance](https://learn.microsoft.com/windows/win32/sysinfo/acquiring-high-resolution-time-stamps).

### Background queue wake

The production pipe server now also waits for a WASAPI track-completion
event during pending connect, read, and write operations. The event is
published after the renderer observes an empty ring and zero device padding.
It wakes the existing queue controller even with no GUI connected. The
200 ms timeout remains for periodic preparation and idle housekeeping, not as
a prerequisite for handling natural EOF. An audio notification does not
cancel the pending pipe operation. The standard I/O diagnostic and the
`--transition` A/B probe retain their own independent scheduling.

`pipe_wake_smoke` verifies the production wait consumes the notification
without breaking a pending connection and still cancels a pending operation
when asked. This test is for pipe scheduling, not audio continuity. The path
still drains and reopens WASAPI; neither a latency reduction nor an audible
gap is measured here. The two-tone fixture fades at file boundaries and is
for identification only, not sample-exact gap detection.

### Output lifetime

Decoded PCM storage and the negotiated wave description are owned by the
track session, not the Media Foundation reader stack. Each decoder can
release the reader at EOF while WASAPI drains the copied frames. Cancellation
signals both workers; Audio joins the output worker before the borrowed
track session is destroyed. An unbound prepared track has no output worker.
The render thread owns the WASAPI stream, including
its event, services, and stop/release sequence. No COM interfaces move
between threads. See [IAudioClient::GetService](https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nf-audioclient-iaudioclient-getservice).

The lifetime boundary is used by the production queue handoff below.

### Opt-in same-stream diagnostic

`ListenFreeNextCheck.exe --reuse-pair A.wav B.wav framesA framesB` is the
first Windows path that can write two matching real files into one WASAPI
stream. It tries the handoff only before zero padding and only when the first
decoder reached EOF and the second PCM data is ready with the same strict
layout. It may split one WASAPI packet between the files. It does not fade,
resample for matching, or insert silence at the splice. It checks per-file
decoded/submitted frame counts and requires B to have no additional Start.
If the handoff cannot be made and A drains cleanly, it exercises ordinary
reopen (exit code 6 when successful); an endpoint error is a failed test.
The diagnostic leaves the queue out of the test. Linux CTest exercises
the production splice copy against the exact unsplit byte sequence. No
Windows playback or device loopback has yet verified the new path.

The owner reported testing f43e4d6f on Windows: the same-stream diagnostic
passed five consecutive runs; the ordinary and prepared output-restart
paths had medians of 254.94 ms and 255.28 ms, respectively. These are the
owner's measurements from that revision, not cloud timing or a production
queue/loopback test. Preparation alone did not remove endpoint restart in
that comparison. The cloud work continues without accessing the owner's PC.

### Production same-stream queue

Sequential, matching prepared local tracks may now use the same running
WASAPI stream, including multiple consecutive boundaries while the window is
closed. The render worker tries (never waits for) a short offer claim at EOF,
and borrows the successor only before drain. It publishes adoption only after
the seam is submitted. The controller checks queue generation/identity/slot,
advances the queue, and retires the previous decoder away from the render
worker. Seek, manual selection/skip, shuffle and queue replacement withdraw
pending offers or reconcile an already submitted seam first. Stop closes
the worker before freeing any borrowed tracks.

An unavailable/mismatched successor drains and reopens as before. If a
reused stream is invalidated after adoption, the core attempts one normal
reopen of the current track, using its estimated position when seekable.
This is not an acoustic continuity guarantee. The output can stay on the
original device until it is invalidated or reopened; default-device change
notification is not included. Synchronous Media Foundation may still delay
cancellation acknowledgment even after an endpoint is closed.

Optional audible Windows test: pass three generated same-format 4-second
WAVs to `multitrack_native_smoke.exe A.wav B.wav C.wav`. Exit 0 and
`two_same_stream_handoffs` require two adopted seams and no second Start on
either successor. For the actual queue, open the same three files in the GUI,
close during A, reopen during C to check identity/position, and then try seek,
manual skip, Stop, and a different-rate successor. These native paths were
cross-built but have not been executed in Windows by the cloud assistant.
