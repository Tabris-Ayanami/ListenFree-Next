# Native playback process, first integration point

`ListenFreeNextCore.exe` is the native headless process. It owns the Media
Foundation decoder, PCM ring and event-driven WASAPI device in the same
`listenfree_audio` library as the GUI. No network listeners, service
installation, other-machine access or PCM transport are involved.

The GUI now starts the adjacent core executable with only its three standard
handles listed for inheritance. A broker thread owns pipe I/O; the GUI submits
bounded commands and reads a cached snapshot. PCM never crosses the pipe.
The GUI quits the core by closing its private input after stopping the broker.
Closing the window still stops playback; reconnect and persistent background
lifetime remain separate milestones. A disconnected core is not restarted
automatically.

The executable location is resolved from the GUI image path, not PATH or the
working directory. See Microsoft's [handle inheritance guidance](https://learn.microsoft.com/en-us/windows/win32/procthread/creating-processes).

## LF1 local protocol

An LF-terminated UTF-8 line, at most 16,384 bytes before LF, contains fields
separated by tabs. CRLF is accepted. No embedded control characters, NULs,
or extra fields. Syntax: `LF1<TAB>id<TAB>operation[<TAB>argument]<LF>`.
Request IDs are strictly increasing positive uint64 values per process;
duplicate and out-of-order valid commands do not mutate playback. A malformed
request does not consume an ID. A well-formed request that fails execution
does consume its ID. A truncated final line is discarded. Closing stdin
stops playback and closes the process.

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


The Windows CTest `core_client_smoke` launches a real child and waits for a
volume control acknowledgement without needing a sound device. It is compiled
but not executed by the Linux cross-build.
