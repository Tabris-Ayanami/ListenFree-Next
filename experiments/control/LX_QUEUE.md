# Phase 1: synthetic source-to-queue bridge (Linux)
Run from the repository root with Python 3.11+ and Node 22+:

```sh
python experiments/control/check_lx_queue.py /tmp/lx-queue.json
node --test experiments/sources/check_lx_contract.mjs
python experiments/control/check_queue.py /tmp/lx-queue-regression.json
```

A separate Node process runs the trusted, built-in source fixture per ticket. The
existing mailbox carries the queue edit. Each ticket captures the selection when
it starts; an accepted queue edit replaces that plan even if the track ID is
the same. Invalid or stale edits do not update the plan. A result needs the
current ticket, exact source and quality, and exact synthetic URL. That URL is
never fetched: the bridge maps valid results to distinct PCM markers.

The test changes source only, quality only, or both with the same pending ID.
It releases old/new callbacks in both orders, checks exact A→B PCM bytes, and
checks an unsupported quality leaves the prior track intact and fails rather
than silently choosing a different quality.

This is not the production process/IPC design. Per-ticket process overhead is not
a benchmark, and this neither downloads nor decodes online audio or opens an
audio endpoint. Production script-host acceptance should include reversed and
deferred initialization, status-versus-transport failures, scalar JSON, raw
bytes and form encoding, as pinned in legacy v0.3.8
`tools/test_sourcehost_contract.py`; this synthetic fixture does not cover parity.
