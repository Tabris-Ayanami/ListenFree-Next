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
A new GUI can attach to the current position, gain and playback state. This
phase does not restore the old queue, metadata, title or previous page.
Without a GUI, the currently playing file finishes, then the idle core exits
after about 15 seconds. Paused playback is retained; reopen the GUI and press
Ctrl+Shift+Q to stop. The core does not persist across logoff or restart.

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
| open | absolute drive-qualified file path (UTF-8) |
| seek | position, 0 to 10,000 basis points of duration |
| volume | gain, 0 to 10,000 basis points |

Pause and resume set an explicit intent. Opening acknowledges the request;
a later status shows playing or the decoder/device error. Replies are
tab-delimited:
`LF1 id result state control_revision rate position duration missing gain seekable pause_requested hresult_hex`.
No file paths or media metadata are returned. The control revision increments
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
