# Native Windows milestone 01: local playback

The project root now builds the native application, not the experiments.
`dot/native-m1` integrates the private prototype history; legacy code is unchanged.
The archived `experiments/` directories are references, not shipped dependencies.
The implementation reuses the verified SPSC cursor/ordering algorithm and the
legacy floating-island control placement. Source/queue and visual measurements
remain reference evidence, not runtime modules.

## Build

Windows 11 x64: Visual Studio 2022 Build Tools (Desktop development with C++,
latest supported Windows SDK) and CMake 3.23+ in PATH. In a developer prompt:

```powershell
cmake -S . -B build -A x64
cmake --build build --config Release
ctest --test-dir build -C Release --output-on-failure
.\build\Release\ListenFreeNext.exe
```

Linux portable PCM regression:

```sh
cmake -S . -B build-test -DCMAKE_BUILD_TYPE=Release
cmake --build build-test
ctest --test-dir build-test --output-on-failure
```

Linux x64 cross-build (GCC/MinGW-w64 POSIX compiler in PATH):

```sh
cmake -S . -B build-win -DCMAKE_SYSTEM_NAME=Windows \
  -DCMAKE_CXX_COMPILER=x86_64-w64-mingw32-g++-posix \
  -DCMAKE_BUILD_TYPE=Release -DBUILD_TESTING=OFF
cmake --build build-win
```

## Windows smoke test

1. Extract the build ZIP and start `ListenFreeNext.exe` as a standard user.
   No installer or administrator rights are needed. Windows N requires Media
   Feature Pack for Media Foundation; the app requires a working D3D11 graphics
   driver and a default WASAPI playback endpoint.
2. Click **打开音乐** (Ctrl+O), select a known-good PCM WAV from local storage,
   and check that sound comes from the selected Windows default device. Start
   with low speaker volume. Drag-and-drop or passing file paths on the
   command line also loads local files. For a known 48 kHz stereo PCM file,
   run the supplied `New-SmokeWave.ps1` locally in a PowerShell session
   where scripts are allowed; it creates a new 2.5 s tone in TEMP and
   refuses to overwrite.
3. With a longer file, pause/resume with Space, adjust volume using the right
   control and slider, and check that the end does not stall. Select two local
   files to check row selection and previous/next. Do not share the files; a
   short result and the HRESULT if shown are sufficient.
4. Optional audio-only check, without initializing D3D11. From the unpacked
   directory in PowerShell:
   ```powershell
   $wav = .\New-SmokeWave.ps1 -Path (Join-Path $env:TEMP ("lf-smoke-" + [guid]::NewGuid() + ".wav"))
   .\ListenFreeNextCheck.exe $wav 120000
   $LASTEXITCODE
   ```
   It uses the same audio object as the GUI, plays at 20% stream gain, and
   outputs no file paths. Expect exit 0 and `result=wasapi_drained` with
   120,000 decoded/submitted/drained frames and zero inserted frames. A
   successful result confirms that frames were accepted and no longer queued
   in WASAPI, not that speakers/headphones were audible. Run it only on a
   short local file. Audio-stage failures print an HRESULT.
5. Resize and scroll a list of files behind the floating island. Check that
   text on the island does not blur with the background. Treat display
   scaling, material quality, and target refresh as unverified until observed.

## Implementation and limits

- Win32/DXGI composition swap chain, D3D11 scene texture, Direct2D +
  DirectWrite text, DirectComposition visual, and an HLSL pass sampling only
  the app's own surface (refraction, blur, tint and highlight). Native
  window chrome; document-aligned placements are the starting point, not
  final Apple Music material/interaction acceptance.
- Media Foundation PCM decoding on the producer thread; preallocated
  frame-aligned SPSC ring; event-driven shared WASAPI on its own thread.
  WASAPI may convert to the default device format. No bit-perfect or gapless
  claim. The progress display estimates a conservative lower bound from
  submitted frames minus [WASAPI endpoint padding](https://learn.microsoft.com/windows/win32/api/audioclient/nf-audioclient-iaudioclient-getcurrentpadding).
  This is not acoustic output time or a device-clock measurement.
- The producer now sleeps on a buffer-space event rather than polling a full
  ring, and the render thread wakes it after a successful transfer. Power and
  scheduling overhead have not been benchmarked.
- Wave/MP3/FLAC/AAC decode availability depends on installed Windows
  codecs; exact format coverage is unverified. Audio is currently a separate
  library and threads, not a persistent process. File switching waits for the
  previous local decode to exit. Device changes require reopening the track.
- Search and in-memory queue are intentionally local. Other sidebar pages,
  real metadata/cover rendering, accurate seeking, persistent playback
  identity/queue and source adapters are not yet implemented. This is a
  Windows smoke build, not the final player or a visual tradeoff decision.
- Cloud cross-compilation and Linux ring tests do not verify actual audio,
  GPU presentation, 165 Hz, performance, power or visual fidelity.
