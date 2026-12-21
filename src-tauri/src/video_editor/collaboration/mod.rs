use crate::video_editor::types::CollaborationConfig;

pub fn get_collaboration_status() -> CollaborationConfig {
    CollaborationConfig::default()
}

pub fn detect_revision_conflict(local_revision: i64, remote_revision: i64) -> Option<String> {
    if local_revision != remote_revision {
        Some(format!(
            "Revision conflict: local={local_revision}, remote={remote_revision}. Create a checkpoint or reload before merging."
        ))
    } else {
        None
    }
}
