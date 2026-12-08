# librespot-core 0.8.0, patched

This is [librespot-core](https://github.com/librespot-org/librespot) 0.8.0 as published
on crates.io, with one change in `src/session.rs` (`check_catalogue`): an account that
isn't Premium is logged instead of ending the process with `exit(1)`.

Upstream exits because librespot can't play audio for free accounts. noobify doesn't
use librespot for Spotify playback by default (for free or Premium accounts: since
0.5.4-beta.4, Spotify songs resolve via release/YouTube like everything else, and
direct librespot streaming is a deprecated opt-in setting off by default): it reads the
library and metadata through the session. Without this patch, the exit closed noobify
the moment a free account connected, with no crash report, on every start after that.

When upgrading librespot, check whether upstream still exits there; if it does, copy the
new version here and make the same change.

librespot is MIT licensed:

    Copyright (c) 2015 Paul Lietar

    Permission is hereby granted, free of charge, to any person obtaining a copy of this
    software and associated documentation files (the "Software"), to deal in the
    Software without restriction, including without limitation the rights to use, copy,
    modify, merge, publish, distribute, sublicense, and/or sell copies of the Software,
    and to permit persons to whom the Software is furnished to do so, subject to the
    following conditions:

    The above copyright notice and this permission notice shall be included in all
    copies or substantial portions of the Software.

    THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED,
    INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A
    PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT
    HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF
    CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE
    OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
