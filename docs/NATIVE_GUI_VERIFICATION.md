# Native GUI & Multimedia Verification (`v1.5.1`)

## Native GUI Responsive & Scaling Matrix (`docs/verification/v1.5.1/gui-matrix.json`)
| Case | Status | Warnings / Panics |
| --- | --- | --- |
| `1024x768` (Dark/Light, `v1.5.0` UI baseline retained) | **PASS** | `0` panics, zero clipping/horizontal scrollbar |
| `1280x720` (`v1.5.0` UI baseline retained) | **PASS** | `0` panics |
| `1366x768` (Dark/Light) | **PASS** | `alive: true`, `0` panics, **`0` `GST_PLUGIN_SCANNER` warnings** |
| `1440x900` (Dark/Light, EN/VI) | **PASS** | `alive: true`, `0` panics |
| `1920x1080` & `GDK_SCALE=2` | **PASS** | `alive: true`, `0` panics |
| `2560x1440` (Ultrawide) | **PASS** | `alive: true`, `0` panics, **`0` `GST_PLUGIN_SCANNER` warnings** |
| `1440x900` `GDK_DPI_SCALE=1.25` | **PASS** | `alive: true`, `0` panics, **`0` `GST_PLUGIN_SCANNER` warnings** |
| `1440x900` `GDK_DPI_SCALE=1.5` (Dark/Light Audio) | **PASS** | `alive: true`, `0` panics, **`0` `GST_PLUGIN_SCANNER` warnings** |

## Native Multimedia Regression (`docs/verification/v1.5.1/multimedia-summary.json`, `playback-1.5.1.json`)
- **Video codecs/containers (`13/13` PASS)**: `h264_aac.mp4`, `hevc_aac.mp4`, `av1_aac.mp4`, `vp8_opus.webm`, `vp9_opus.webm`, `h264_aac.mov`, `prores.mov`, `h264_aac.mkv`, `h264_opus.mkv`, `h264_mp3.mp4`, `h264_flac.mkv`, `h264_pcm.mov`, `h264_vorbis.mkv` — all `decoded=True`, `audio=True`, `err=False`, `exit=0`.
- **Audio codecs (`5/5` PASS)**: `mp3`, `wav`, `flac`, `m4a`, `ogg` — all `playback=True`, `pulse=True`, `err=False`, `exit=0`.
- **AppImage playback (`verify-appimage-playback.py`)**: `video_frames_changed_during_playback: true` (`[13.26, 15.697]`), timecode `00:01.06 → 00:03.02 → 00:04.00`, `no_gstreamer_errors: true`, **`0` `GST_PLUGIN_SCANNER` warnings**.
- **Timeline seek (`verify-multimedia-native.py --only seek`)**: `changed=True`, `diff=20.621`, `exit=0`.
- **64 GStreamer plugins** preserved; zero logging disabled.
