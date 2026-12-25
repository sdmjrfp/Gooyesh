# Third-party notices

This file is maintained for Gooyesh distributions. Before a release, record the exact version or commit, license text, build configuration, and required attribution for every bundled component.

| Component | License | Distribution note |
| --- | --- | --- |
| TinyASR | GPL-3.0 | Record exact version/commit and matching license for each release. |
| Persian TinyASR model | GPL-3.0 (per project architecture) | Record version, source, checksum, and model notice separately from code. |
| Silero VAD | MIT | Include the notice and copyright text for the selected version. |
| FFmpeg | Build-dependent: LGPL; GPL with GPL-enabled components | Record sidecar binary license and build options for each platform release. |
| YODAS training data | CC BY 3.0 | Provide source attribution; review redistribution of the dataset separately. |
| rusqlite | MIT | This workspace uses rusqlite with bundled SQLite; preserve upstream notices in source distributions. The bundled SQLite source is public domain. |
| keyring | MIT OR Apache-2.0 | Native credential-store integration; preserve the selected license notice for the shipped dependency version. |

Gooyesh is licensed under GPL-3.0-or-later. Notices for shipped components must match the exact release contents. API keys, user audio, and transcripts do not belong in this file.
