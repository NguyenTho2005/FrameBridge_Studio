# FrameBridge Studio NLE — Project Schema (v1)

## 1. Timing Model

All timeline timestamps, durations, source trims, keyframe offsets, and transition durations use **integer microseconds** (`TimeUs = i64` in Rust, integer `number` in TypeScript):
- `1 second = 1_000_000 µs`
- Frame rates are represented as rational pairs `RationalFps { num: u32, den: u32 }` (e.g., `30000/1001`, `30/1`, `60/1`, `24/1`, `25/1`, `50/1`, `120/1`).
- Time-to-frame conversion uses integer 128-bit arithmetic to avoid floating-point drift across multi-hour timelines.

## 2. SQLite Database (`<data_dir>/video-editor/nle.db`)

Tables created by `storage::migrations` (schema version `1`):
- `nle_schema_meta(version INTEGER PRIMARY KEY, applied_at TEXT NOT NULL)`
- `nle_projects(id TEXT PRIMARY KEY, name TEXT NOT NULL, width INTEGER NOT NULL, height INTEGER NOT NULL, fps_num INTEGER NOT NULL, fps_den INTEGER NOT NULL, duration_us INTEGER NOT NULL, archived INTEGER NOT NULL DEFAULT 0, timeline_json TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL, last_opened_at TEXT NOT NULL)`
- `nle_media_assets(id TEXT PRIMARY KEY, project_id TEXT NOT NULL, name TEXT NOT NULL, source_path TEXT NOT NULL, managed_copy INTEGER NOT NULL DEFAULT 0, kind TEXT NOT NULL, duration_us INTEGER NOT NULL, width INTEGER, height INTEGER, fps_num INTEGER, fps_den INTEGER, video_codec TEXT, audio_codec TEXT, sample_rate INTEGER, channels INTEGER, file_size INTEGER NOT NULL, proxy_path TEXT, thumbnail_path TEXT, waveform_path TEXT, folder TEXT NOT NULL DEFAULT '', tags_json TEXT NOT NULL DEFAULT '[]', created_at TEXT NOT NULL, FOREIGN KEY(project_id) REFERENCES nle_projects(id) ON DELETE CASCADE)`
- `nle_render_jobs(id TEXT PRIMARY KEY, project_id TEXT NOT NULL, output_path TEXT NOT NULL, format TEXT NOT NULL, video_codec TEXT NOT NULL, audio_codec TEXT, width INTEGER NOT NULL, height INTEGER NOT NULL, fps_num INTEGER NOT NULL, fps_den INTEGER NOT NULL, status TEXT NOT NULL, progress REAL NOT NULL DEFAULT 0.0, error TEXT, hardware_encoder INTEGER NOT NULL DEFAULT 0, started_at TEXT NOT NULL, finished_at TEXT)`
- `nle_templates(id TEXT PRIMARY KEY, name TEXT NOT NULL, category TEXT NOT NULL, description TEXT NOT NULL, aspect TEXT NOT NULL, built_in INTEGER NOT NULL DEFAULT 0, timeline_json TEXT NOT NULL, created_at TEXT NOT NULL)`
- `nle_settings(key TEXT PRIMARY KEY, value_json TEXT NOT NULL, updated_at TEXT NOT NULL)`
- `nle_plugins(id TEXT PRIMARY KEY, name TEXT NOT NULL, version TEXT NOT NULL, kind TEXT NOT NULL, enabled INTEGER NOT NULL DEFAULT 1, manifest_json TEXT NOT NULL, install_dir TEXT NOT NULL, installed_at TEXT NOT NULL)`

## 3. Atomic Autosave & Crash Recovery

- Every project save writes the SQLite row inside a transaction AND atomically writes `<data_dir>/video-editor/projects/<id>/recovery.fbnle.json` via temporary file + `fs::rename`.
- On startup / project open, if `recovery.fbnle.json` has a newer `updated_at` timestamp than SQLite, `nle_recover_project` surfaces and restores the recovery snapshot non-destructively.
- Original source media files are never overwritten or deleted when clearing caches or removing projects.

## 4. Timeline JSON Structure

```json
{
  "schemaVersion": 1,
  "width": 1920,
  "height": 1080,
  "fps": { "num": 30, "den": 1 },
  "aspectPreset": "16:9",
  "backgroundColor": "#111111",
  "durationUs": 0,
  "tracks": [
    {
      "id": "uuid",
      "name": "Video 1",
      "kind": "video",
      "order": 0,
      "locked": false,
      "visible": true,
      "muted": false,
      "solo": false,
      "volume": 1.0,
      "pan": 0.0,
      "clips": []
    }
  ],
  "markers": [],
  "groups": [],
  "compoundSequences": []
}
```
Each `NleClip` stores `startUs`, `durationUs`, `sourceInUs`, `sourceOutUs`, `speed`, `speedRamp`, `reverse`, `freezeFrameUs`, `transform`, `crop`, `flipH`, `flipV`, `opacity`, `blendMode`, `color`, `masks`, `chromaKey`, `lumaKey`, `effects`, `transitionIn`, `transitionOut`, `keyframes`, `audio`, `text`, `subtitles`, `graphic`, `linkedClipId`, `groupId`, and `compoundId`.
