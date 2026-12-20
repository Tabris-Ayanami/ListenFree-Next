# Native local metadata and artwork

The Windows foreground player can now display the active local MP3 or FLAC track's
title, performing artist, album, and embedded JPEG/PNG in the island. This
does not change playback, core IPC, queue persistence or online providers.

The UI requests metadata after a core track change when it can match the
track slot and filename title to the UI's local file list. An asynchronous
single worker reads a bounded ID3v2.3/v2.4 tag or native FLAC metadata chain and decodes/downscales artwork
using Windows Imaging Component. It prefers front cover. A request
generation prevents late results from an older track replacing a newer
one. No file I/O or image decode in paint, the audio process or render
callbacks. Direct2D uploads a thumbnail when the active artwork changes
and reuses it across frames. No network lookup, writes to music files or
external URL pictures.

Limits: tags up to 8 MiB, JPEG/PNG payload up to 6 MiB, coded image up to
4096 pixels per side, output up to 128 pixels per side. Unsupported or
missing tags fall back to the filename and placeholder. Extended,
compressed, encrypted, unsynchronized tags, other container formats and
metadata after UI-only reconnect without a local list are not yet
supported. Closing the UI waits for its local reader to finish any in-flight
decode. The list itself is not rescanned or reindexed.

Native FLAC metadata follows [RFC 9639 §8](https://www.rfc-editor.org/rfc/rfc9639.html#section-8).
It reads Vorbis comments and PICTURE blocks by file signature, not extension.
The scan stops before compressed audio; at most 256 metadata blocks / 32 MiB
are scanned and at most 1 MiB of comments is interpreted. Ogg-FLAC and linked
artwork are not handled. The Windows playback codec path is unchanged.

Cloud evidence: Linux Release CTest 11/11, plus extraction of Unicode title,
artist/album and embedded PNG bytes from a generated FFmpeg FLAC file. Windows x64
MinGW Release cross-build and link passed; native WIC decoding, rendering,
track changes, Windows DPI, and playback were not executed by this check.
