use crate::video_editor::types::{
    CompoundSequence, NleClip, NleMarker, NleTimeline, NleTrack, TimeUs, TrackKind,
    MAX_HISTORY_ENTRIES,
};

#[derive(Debug, Default)]
pub struct TimelineHistory {
    undo_stack: Vec<NleTimeline>,
    redo_stack: Vec<NleTimeline>,
}

impl TimelineHistory {
    pub fn push_snapshot(&mut self, snapshot: NleTimeline) {
        self.undo_stack.push(snapshot);
        if self.undo_stack.len() > MAX_HISTORY_ENTRIES {
            let overflow = self.undo_stack.len() - MAX_HISTORY_ENTRIES;
            self.undo_stack.drain(0..overflow);
        }
        self.redo_stack.clear();
    }

    pub fn undo(&mut self, current: NleTimeline) -> Option<NleTimeline> {
        let prev = self.undo_stack.pop()?;
        self.redo_stack.push(current);
        Some(prev)
    }

    pub fn redo(&mut self, current: NleTimeline) -> Option<NleTimeline> {
        let next = self.redo_stack.pop()?;
        self.undo_stack.push(current);
        Some(next)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn len(&self) -> usize {
        self.undo_stack.len()
    }
}

pub fn add_track(tl: &mut NleTimeline, name: String, kind: TrackKind) -> String {
    let id = uuid::Uuid::new_v4().to_string();
    let order = tl.tracks.iter().map(|t| t.order).max().unwrap_or(-1) + 1;
    tl.tracks.push(NleTrack {
        id: id.clone(),
        name,
        kind,
        order,
        locked: false,
        visible: true,
        muted: false,
        solo: false,
        volume: 1.0,
        pan: 0.0,
        clips: Vec::new(),
    });
    id
}

pub fn remove_track(tl: &mut NleTimeline, track_id: &str) -> bool {
    let before = tl.tracks.len();
    tl.tracks.retain(|t| t.id != track_id);
    if tl.tracks.len() != before {
        tl.recompute_duration();
        true
    } else {
        false
    }
}

pub fn check_collision(track: &NleTrack, start_us: TimeUs, duration_us: TimeUs, exclude_clip_id: Option<&str>) -> bool {
    let end_us = start_us.saturating_add(duration_us);
    track.clips.iter().any(|c| {
        if exclude_clip_id == Some(c.id.as_str()) {
            return false;
        }
        start_us < c.end_us() && end_us > c.start_us
    })
}

pub fn snap_time_us(tl: &NleTimeline, raw_us: TimeUs, threshold_us: TimeUs, playhead_us: TimeUs) -> TimeUs {
    let mut best = raw_us.max(0);
    let mut best_dist = threshold_us.saturating_add(1);
    let mut consider = |candidate: TimeUs| {
        let d = (candidate - raw_us).abs();
        if d <= threshold_us && d < best_dist {
            best_dist = d;
            best = candidate.max(0);
        }
    };
    consider(0);
    consider(playhead_us);
    for m in &tl.markers {
        consider(m.time_us);
    }
    for tr in &tl.tracks {
        for c in &tr.clips {
            consider(c.start_us);
            consider(c.end_us());
        }
    }
    best
}

pub fn split_clip(tl: &mut NleTimeline, clip_id: &str, split_time_us: TimeUs) -> Result<(String, String), String> {
    let min_slice = tl.fps.frame_duration_us().max(16_666);
    for track in &mut tl.tracks {
        if track.locked {
            if track.clips.iter().any(|c| c.id == clip_id) {
                return Err("Track is locked".into());
            }
            continue;
        }
        if let Some(pos) = track.clips.iter().position(|c| c.id == clip_id) {
            let clip = &track.clips[pos];
            if split_time_us <= clip.start_us + min_slice || split_time_us >= clip.end_us() - min_slice {
                return Err("Split position is too close to clip boundary".into());
            }
            let left_dur = split_time_us - clip.start_us;
            let right_dur = clip.end_us() - split_time_us;
            let src_delta = (left_dur as f64 * clip.speed.clamp(0.1, 10.0)).round() as TimeUs;

            let mut left = clip.clone();
            let mut right = clip.clone();
            left.duration_us = left_dur;
            left.source_out_us = left.source_in_us + src_delta;
            left.transition_out = None;

            right.id = uuid::Uuid::new_v4().to_string();
            right.start_us = split_time_us;
            right.duration_us = right_dur;
            right.source_in_us = left.source_out_us;
            right.transition_in = None;
            right.linked_clip_id = None;

            let left_id = left.id.clone();
            let right_id = right.id.clone();
            track.clips[pos] = left;
            track.clips.insert(pos + 1, right);
            tl.recompute_duration();
            return Ok((left_id, right_id));
        }
    }
    Err("Clip not found".into())
}

pub fn trim_clip(
    tl: &mut NleTimeline,
    clip_id: &str,
    new_start_us: TimeUs,
    new_duration_us: TimeUs,
    ripple: bool,
) -> Result<(), String> {
    let min_dur = tl.fps.frame_duration_us().max(16_666);
    if new_duration_us < min_dur {
        return Err("Clip duration cannot be shorter than one frame".into());
    }
    for track in &mut tl.tracks {
        if let Some(pos) = track.clips.iter().position(|c| c.id == clip_id) {
            if track.locked {
                return Err("Track is locked".into());
            }
            let old_start = track.clips[pos].start_us;
            let old_end = track.clips[pos].end_us();
            let speed = track.clips[pos].speed.clamp(0.1, 10.0);

            let start_delta = new_start_us - old_start;
            let new_src_in = (track.clips[pos].source_in_us + (start_delta as f64 * speed).round() as TimeUs).max(0);
            let new_src_out = new_src_in + (new_duration_us as f64 * speed).round() as TimeUs;

            track.clips[pos].start_us = new_start_us.max(0);
            track.clips[pos].duration_us = new_duration_us;
            track.clips[pos].source_in_us = new_src_in;
            track.clips[pos].source_out_us = new_src_out;

            if ripple {
                let end_delta = track.clips[pos].end_us() - old_end;
                for c in &mut track.clips {
                    if c.id != clip_id && c.start_us >= old_end {
                        c.start_us = (c.start_us + end_delta).max(0);
                    }
                }
            }
            track.clips.sort_by_key(|c| c.start_us);
            tl.recompute_duration();
            return Ok(());
        }
    }
    Err("Clip not found".into())
}

pub fn ripple_delete_clip(tl: &mut NleTimeline, clip_id: &str) -> Result<(), String> {
    for track in &mut tl.tracks {
        if let Some(pos) = track.clips.iter().position(|c| c.id == clip_id) {
            if track.locked {
                return Err("Track is locked".into());
            }
            let removed = track.clips.remove(pos);
            let shift = removed.duration_us;
            for c in &mut track.clips {
                if c.start_us >= removed.end_us() {
                    c.start_us = (c.start_us - shift).max(0);
                }
            }
            tl.recompute_duration();
            return Ok(());
        }
    }
    Err("Clip not found".into())
}

/// Roll edit: moves the shared edit point between two adjacent clips by `delta_us`.
pub fn roll_edit(tl: &mut NleTimeline, left_id: &str, right_id: &str, delta_us: TimeUs) -> Result<(), String> {
    let min_dur = tl.fps.frame_duration_us().max(16_666);
    for track in &mut tl.tracks {
        let li = track.clips.iter().position(|c| c.id == left_id);
        let ri = track.clips.iter().position(|c| c.id == right_id);
        if let (Some(l_idx), Some(r_idx)) = (li, ri) {
            if track.locked {
                return Err("Track is locked".into());
            }
            let max_left = track.clips[l_idx].duration_us - min_dur;
            let max_right = track.clips[r_idx].duration_us - min_dur;
            let clamped = delta_us.clamp(-max_left, max_right);
            track.clips[l_idx].duration_us += clamped;
            track.clips[l_idx].source_out_us += (clamped as f64 * track.clips[l_idx].speed).round() as TimeUs;
            track.clips[r_idx].start_us += clamped;
            track.clips[r_idx].duration_us -= clamped;
            track.clips[r_idx].source_in_us =
                (track.clips[r_idx].source_in_us + (clamped as f64 * track.clips[r_idx].speed).round() as TimeUs).max(0);
            tl.recompute_duration();
            return Ok(());
        }
    }
    Err("Adjacent clips not found on same track".into())
}

/// Slip edit: shifts source in/out window without changing timeline start/duration.
pub fn slip_edit(tl: &mut NleTimeline, clip_id: &str, source_delta_us: TimeUs, source_max_us: TimeUs) -> Result<(), String> {
    for track in &mut tl.tracks {
        if let Some(c) = track.clips.iter_mut().find(|c| c.id == clip_id) {
            if track.locked {
                return Err("Track is locked".into());
            }
            let span = c.source_out_us - c.source_in_us;
            let max_in = (source_max_us - span).max(0);
            c.source_in_us = (c.source_in_us + source_delta_us).clamp(0, max_in);
            c.source_out_us = c.source_in_us + span;
            return Ok(());
        }
    }
    Err("Clip not found".into())
}

/// Slide edit: moves a middle clip while trimming its left & right neighbors to fill gaps.
pub fn slide_edit(tl: &mut NleTimeline, clip_id: &str, delta_us: TimeUs) -> Result<(), String> {
    let min_dur = tl.fps.frame_duration_us().max(16_666);
    for track in &mut tl.tracks {
        track.clips.sort_by_key(|c| c.start_us);
        if let Some(idx) = track.clips.iter().position(|c| c.id == clip_id) {
            if track.locked {
                return Err("Track is locked".into());
            }
            let min_delta = if idx > 0 {
                -(track.clips[idx - 1].duration_us - min_dur)
            } else {
                -track.clips[idx].start_us
            };
            let max_delta = if idx + 1 < track.clips.len() {
                track.clips[idx + 1].duration_us - min_dur
            } else {
                delta_us.max(0)
            };
            let clamped = delta_us.clamp(min_delta, max_delta);
            track.clips[idx].start_us += clamped;
            if idx > 0 {
                track.clips[idx - 1].duration_us += clamped;
                track.clips[idx - 1].source_out_us += clamped;
            }
            if idx + 1 < track.clips.len() {
                track.clips[idx + 1].start_us += clamped;
                track.clips[idx + 1].duration_us -= clamped;
                track.clips[idx + 1].source_in_us = (track.clips[idx + 1].source_in_us + clamped).max(0);
            }
            tl.recompute_duration();
            return Ok(());
        }
    }
    Err("Clip not found".into())
}

pub fn add_marker(tl: &mut NleTimeline, time_us: TimeUs, label: String, color: String, marker_type: String) -> NleMarker {
    let marker = NleMarker {
        id: uuid::Uuid::new_v4().to_string(),
        time_us: time_us.max(0),
        label,
        color,
        marker_type,
    };
    tl.markers.push(marker.clone());
    tl.markers.sort_by_key(|m| m.time_us);
    marker
}

pub fn create_compound_clip(tl: &mut NleTimeline, clip_ids: &[String], name: String) -> Result<CompoundSequence, String> {
    if clip_ids.is_empty() {
        return Err("Select at least one clip to create a compound clip".into());
    }
    let mut extracted_tracks = Vec::new();
    let mut min_start = TimeUs::MAX;
    let mut max_end = 0;
    for tr in &mut tl.tracks {
        let matched: Vec<NleClip> = tr.clips.iter().filter(|c| clip_ids.contains(&c.id)).cloned().collect();
        if !matched.is_empty() {
            for c in &matched {
                min_start = min_start.min(c.start_us);
                max_end = max_end.max(c.end_us());
            }
            tr.clips.retain(|c| !clip_ids.contains(&c.id));
            let mut copy = tr.clone();
            copy.id = uuid::Uuid::new_v4().to_string();
            copy.clips = matched;
            extracted_tracks.push(copy);
        }
    }
    if extracted_tracks.is_empty() {
        return Err("Matching clips not found".into());
    }
    for tr in &mut extracted_tracks {
        for c in &mut tr.clips {
            c.start_us -= min_start;
        }
    }
    let seq = CompoundSequence {
        id: uuid::Uuid::new_v4().to_string(),
        name: name.clone(),
        width: tl.width,
        height: tl.height,
        fps: tl.fps,
        tracks: extracted_tracks,
    };
    let mut compound = NleClip::new_basic(
        uuid::Uuid::new_v4().to_string(),
        name,
        crate::video_editor::types::ClipKind::Compound,
        None,
        min_start,
        (max_end - min_start).max(tl.fps.frame_duration_us()),
    );
    compound.compound_id = Some(seq.id.clone());
    if let Some(first_video) = tl.tracks.iter_mut().find(|t| t.kind == TrackKind::Video) {
        first_video.clips.push(compound);
        first_video.clips.sort_by_key(|c| c.start_us);
    }
    tl.compound_sequences.push(seq.clone());
    tl.recompute_duration();
    Ok(seq)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::video_editor::types::{ClipKind, RationalFps};

    #[test]
    fn rational_fps_and_timecode_math_avoid_drift() {
        let fps = RationalFps { num: 30, den: 1 };
        let frame_9000 = fps.frame_to_us(9000);
        assert_eq!(frame_9000, 300_000_000); // exact 5 minutes
        assert_eq!(fps.us_to_frame(frame_9000), 9000);
        assert_eq!(fps.format_timecode(65_500_000), "00:01:05:15");
    }

    #[test]
    fn split_trim_ripple_roll_slip_slide_and_undo_redo() {
        let mut tl = NleTimeline::default_for_resolution(1920, 1080, RationalFps::default(), "16:9");
        let vid_idx = tl.tracks.iter().position(|t| t.kind == TrackKind::Video).unwrap();
        let c1 = NleClip::new_basic("c1".into(), "Clip 1".into(), ClipKind::Video, None, 0, 4_000_000);
        tl.tracks[vid_idx].clips.push(c1);
        tl.recompute_duration();

        let mut hist = TimelineHistory::default();
        hist.push_snapshot(tl.clone());

        let (l, r) = split_clip(&mut tl, "c1", 2_000_000).unwrap();
        assert_eq!(tl.tracks[vid_idx].clips.len(), 2);
        assert_eq!(snap_time_us(&tl, 2_050_000, 100_000, 0), 2_000_000);

        roll_edit(&mut tl, &l, &r, 500_000).unwrap();
        assert_eq!(tl.tracks[vid_idx].clips[0].duration_us, 2_500_000);
        assert_eq!(tl.tracks[vid_idx].clips[1].start_us, 2_500_000);

        slip_edit(&mut tl, &l, 300_000, 10_000_000).unwrap();
        assert_eq!(tl.tracks[vid_idx].clips[0].source_in_us, 300_000);

        let c3 = NleClip::new_basic("c3".into(), "Clip 3".into(), ClipKind::Video, None, 4_000_000, 2_000_000);
        tl.tracks[vid_idx].clips.push(c3);
        slide_edit(&mut tl, &r, 300_000).unwrap();
        assert_eq!(tl.tracks[vid_idx].clips[1].start_us, 2_800_000);

        ripple_delete_clip(&mut tl, &l).unwrap();
        assert_eq!(tl.tracks[vid_idx].clips[0].start_us, 0);

        let restored = hist.undo(tl).unwrap();
        assert_eq!(restored.tracks[vid_idx].clips.len(), 1);
        assert!(hist.can_redo());
    }

    #[test]
    fn history_bounds_at_max_entries() {
        let mut hist = TimelineHistory::default();
        let tl = NleTimeline::default_for_resolution(640, 360, RationalFps::default(), "16:9");
        for _ in 0..(MAX_HISTORY_ENTRIES + 25) {
            hist.push_snapshot(tl.clone());
        }
        assert_eq!(hist.len(), MAX_HISTORY_ENTRIES);
    }
}
