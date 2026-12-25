# Gooyesh migration base

## Upstream snapshot

- Source project: https://github.com/amirrezamortazavifard/VoxaLocal
- Imported release tag: v2.0.1
- Tag commit: 8d642644def2aa88ed47908db3bb71163f25b207
- License: GPL-3.0-or-later

This branch imports the desktop Tauri/React application, the pinned TinyASR source, and its documentation. The Android project and the large multilingual model catalog were not imported. Model files are expected to be installed through Model Manager or imported by the user.

## Gooyesh work still required

The imported release is a substantial working baseline, not a finished implementation of the Gooyesh architecture:

- Split the monolithic Tauri backend into gooyesh-core, gooyesh-platform, and the desktop shell.
- Move the Gemini API key out of SQLite and into the OS credential store.
- Make Gemini Transcribe 1 the file-mode default, with the required long-file/background handling, while retaining local TinyASR as the push-to-talk default.
- Replace the current 20 MB inline Gemini audio path with a file upload/background job pipeline.
- Add the five-minute idle model unload policy and confirm the worker-thread default.
- Replace upstream release and model-download URLs with Gooyesh-owned release metadata before publishing.
- Rebuild and review desktop CI. The upstream v2.0.1 Rust CI run failed because the wake-word resources were absent; its release workflow staged those assets separately.

The existing Gooyesh Swift application remains on main. This migration branch is isolated for review.
