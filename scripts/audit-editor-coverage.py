#!/usr/bin/env python3
"""Write the advanced editing audit from an isolated native CLI tool catalog."""
import argparse
import json
import subprocess
import os
from pathlib import Path
from tempfile import TemporaryDirectory

REQUESTED = {
    "timeline": """get_timeline get_track get_clip get_selection add_track remove_track rename_track
        reorder_track lock_track mute_track solo_track add_clip move_clip split_clip trim_clip duplicate_clip
        ripple_delete ripple_trim roll_edit slip_edit slide_edit group_clips ungroup_clips create_compound_clip
        create_nested_sequence""",
    "transform": """set_position set_scale set_rotation set_anchor_point set_opacity set_crop set_blend_mode
        flip_horizontal flip_vertical set_canvas_background set_aspect_ratio""",
    "keyframes": """add_keyframe remove_keyframe move_keyframe update_keyframe copy_keyframes paste_keyframes
        set_interpolation set_easing set_bezier_handles set_motion_path query_animated_value apply_animation_preset""",
    "speed": """set_clip_speed set_speed_curve add_speed_point update_speed_point remove_speed_point
        set_speed_interpolation freeze_frame reverse_clip preserve_audio_pitch enable_frame_interpolation enable_optical_flow""",
    "masking": """create_mask update_mask remove_mask set_mask_shape set_mask_path set_mask_position
        set_mask_feather set_mask_expansion invert_mask animate_mask apply_chroma_key set_chroma_tolerance
        set_spill_suppression apply_luma_key apply_alpha_mask set_track_matte""",
    "effects": """list_effects get_effect_parameters add_effect remove_effect update_effect reorder_effects
        enable_effect disable_effect set_effect_intensity set_effect_duration animate_effect_parameter apply_effect_preset""",
    "transitions": """list_transitions add_transition remove_transition set_transition_duration
        set_transition_parameters apply_transition_to_all""",
    "color": """set_exposure set_brightness set_contrast set_saturation set_temperature set_tint
        set_highlights set_shadows set_whites set_blacks set_sharpness set_vignette set_hsl set_rgb_curve
        set_color_wheels apply_lut set_lut_intensity auto_color_correct reset_color""",
    "audio": """set_volume set_pan set_audio_fade normalize_audio apply_equalizer apply_compressor apply_limiter
        reduce_noise enhance_voice adjust_pitch apply_ducking detect_beats add_beat_markers sync_to_beats
        detect_silence remove_silence separate_vocals measure_loudness""",
    "text": """add_text update_text set_font set_font_size set_font_weight set_text_color set_text_alignment
        set_letter_spacing set_line_height set_text_stroke set_text_shadow set_text_background set_text_gradient apply_text_animation""",
    "subtitles": """add_subtitle edit_subtitle split_subtitle merge_subtitles generate_captions translate_captions
        set_caption_style set_caption_timing generate_word_timestamps apply_karaoke_highlight export_subtitles""",
    "graphics": """add_shape add_sticker add_svg add_logo_overlay create_lower_third create_countdown create_progress_bar animate_graphic""",
    "tracking": """detect_objects detect_faces track_object track_face track_motion_point attach_text_to_track
        attach_mask_to_track blur_tracked_object replace_tracked_screen""",
    "ai_processing": """remove_background replace_background remove_object segment_object detect_scenes
        auto_reframe enhance_video upscale_video interpolate_frames restore_video generate_voiceover
        generate_image generate_music generate_sound_effect auto_edit""",
    "templates": """create_template apply_template replace_template_media replace_template_text replace_template_audio export_template""",
    "workflow": """get_capabilities validate_plan preview_changes apply_transaction undo redo create_checkpoint
        restore_checkpoint save_project render_preview get_job_status export_video cancel_job""",
}

ALIASES = {
    **dict.fromkeys(["set_position", "set_scale", "set_rotation"], "set_transform"),
    **dict.fromkeys(["move_keyframe", "set_interpolation", "set_easing", "set_bezier_handles"], "update_keyframe"),
    **dict.fromkeys(["set_mask_shape", "set_mask_position", "set_mask_feather", "set_mask_expansion", "invert_mask"], "update_mask"),
    **dict.fromkeys(["reorder_effects", "enable_effect", "disable_effect", "set_effect_intensity"], "update_effect"),
    **dict.fromkeys(["set_exposure", "set_contrast", "set_saturation", "set_temperature", "set_vignette"], "set_color_grading"),
    "get_selection": "get_selected_clips", "set_crop": "crop", "set_clip_speed": "set_speed",
    "create_mask": "apply_mask", "set_chroma_tolerance": "apply_chroma_key", "set_spill_suppression": "apply_chroma_key",
    "set_audio_fade": "set_fade", "apply_ducking": "perform_ducking", "add_beat_markers": "sync_to_beats",
    "edit_subtitle": "update_subtitle", "set_caption_style": "apply_caption_style",
}

GUI = set("""
get_timeline get_track get_clip get_selection add_track remove_track lock_track mute_track solo_track
add_clip move_clip split_clip trim_clip duplicate_clip ripple_delete ripple_trim roll_edit slip_edit slide_edit
group_clips ungroup_clips create_compound_clip set_position set_scale set_rotation set_opacity set_crop set_blend_mode
flip_horizontal flip_vertical set_aspect_ratio add_keyframe remove_keyframe set_clip_speed freeze_frame reverse_clip
preserve_audio_pitch create_mask update_mask remove_mask set_mask_feather apply_chroma_key set_chroma_tolerance
set_spill_suppression apply_luma_key list_effects add_effect remove_effect update_effect enable_effect disable_effect
set_effect_intensity list_transitions add_transition set_exposure set_brightness set_contrast set_saturation
set_temperature set_tint set_highlights set_shadows set_sharpness set_vignette set_volume set_pan set_audio_fade
normalize_audio apply_equalizer apply_compressor reduce_noise enhance_voice adjust_pitch detect_beats detect_silence
measure_loudness add_text update_text set_font_size set_text_color set_text_stroke apply_text_animation
add_subtitle edit_subtitle export_subtitles add_sticker create_template apply_template undo redo save_project
render_preview get_job_status export_video cancel_job
""".split())

# The named evidence covers the indicated suboperation. Render/GUI parity is tracked independently.
CONTROLLED = dict.fromkeys("""
add_keyframe remove_keyframe move_keyframe update_keyframe set_interpolation set_easing set_bezier_handles set_speed_curve
create_mask update_mask remove_mask set_mask_feather invert_mask
add_effect update_effect remove_effect reorder_effects enable_effect disable_effect set_effect_intensity set_pan set_audio_fade
""".split(), "nle_advanced_contract")
CONTROLLED.update(dict.fromkeys("""
get_timeline add_track add_clip move_clip split_clip trim_clip ripple_delete add_transition set_saturation
set_volume add_text add_subtitle validate_plan preview_changes apply_transaction create_checkpoint restore_checkpoint
get_job_status export_video cancel_job detect_beats detect_silence detect_scenes
""".split(), "existing native integration suites"))
PROVIDERS = set("""
generate_captions translate_captions generate_word_timestamps detect_objects detect_faces track_object
track_face track_motion_point attach_text_to_track attach_mask_to_track blur_tracked_object replace_tracked_screen
remove_background replace_background remove_object segment_object separate_vocals upscale_video
restore_video generate_voiceover generate_image generate_music generate_sound_effect enable_optical_flow
""".split())


def catalog(executable):
    with TemporaryDirectory(prefix="fb_editor_inventory_") as profile:
        environment = dict(os.environ)
        for category in ("DATA", "CACHE", "CONFIG"):
            environment[f"XDG_{category}_HOME"] = str(Path(profile, category.lower()))
        result = subprocess.check_output([str(executable.resolve()), "--nle-tools"], env=environment, text=True)
        return {tool["name"]: tool for tool in json.loads(result)}


def inventory(tools, live_keyframe=False):
    rows = []
    for category, names in REQUESTED.items():
        for name in names.split():
            tool_name = "editor." + ALIASES.get(name, name)
            tool = tools.get(tool_name)
            gui = name in GUI
            ready = bool(tool and tool["available"])
            contract = CONTROLLED.get(name)
            live = live_keyframe and name in {"add_keyframe", "move_keyframe", "update_keyframe", "restore_checkpoint"}
            blocked = name in PROVIDERS
            backend = ("editor core" if ready else "GUI/native route" if gui else
                       "provider integration unavailable" if blocked else "no complete route identified")
            render = ("PASS (sampled position, scale, rotation and opacity in MP4)" if name in {"add_keyframe", "set_bezier_handles"}
                      else "PASS (forward video only, five frame-index samples)" if name == "set_speed_curve"
                      else "PASS (ellipse and rectangle, intersected FFmpeg alpha before encode)" if name == "create_mask"
                      else "PASS (native render queue output)" if name == "export_video" else "UNVERIFIED")
            preview = ("Canvas keyframe evaluator" if category == "keyframes" and ready else
                       "Canvas source-time mapping" if name == "set_speed_curve" else "UNVERIFIED")
            status = ("FAIL" if gui and not ready else
                      "BLOCKED" if blocked else "UNVERIFIED" if ready or gui else "UNSUPPORTED")
            rows.append({
                "function": name, "category": category, "guiAvailable": gui, "backend": backend,
                "aiAvailable": ready, "tool": tool_name if tool else None,
                "inputSchema": tool.get("inputSchema") if tool else None,
                "outputSchema": tool.get("outputSchema") if tool else None,
                "permission": tool.get("permission") if tool else None,
                "runtimeDependencies": ["optional provider"] if blocked else
                    ["FFmpeg", "FFprobe"] if name in {"export_video", "detect_beats", "detect_silence", "detect_scenes"} else [],
                "automaticSkill": "selective; registry sourced" if ready else "unavailable",
                "liveAi": "PASS (structured plan and persisted timeline)" if live else "BLOCKED" if blocked else "UNVERIFIED",
                "controlledContract": ("PASS · " + contract) if contract else "UNVERIFIED",
                "preview": preview, "render": render,
                "undo": "pre-edit transaction checkpoint" if ready and tool["permission"] == "write" and category != "workflow" else "UNVERIFIED",
                "status": status,
            })
    counts = {
        "requestedOperations": len(rows),
        "nativeCatalogEntries": len(tools),
        "nativeCatalogAvailable": sum(bool(t["available"]) for t in tools.values()),
        "aiAccessibleRequested": sum(row["aiAvailable"] for row in rows),
        "verifiedControlled": sum(row["controlledContract"].startswith("PASS") for row in rows),
        "liveAiVerified": sum(row["liveAi"].startswith("PASS") for row in rows),
        "guiOnly": sum(row["guiAvailable"] and not row["aiAvailable"] for row in rows),
        "unsupported": sum(row["status"] == "UNSUPPORTED" for row in rows),
        "modelDependentBlocked": sum(row["status"] == "BLOCKED" for row in rows),
    }
    return {"counts": counts, "operations": rows, "nativeToolCatalog": list(tools.values())}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--live-keyframe", action="store_true", help="Record an independently confirmed live keyframe result")
    args = parser.parse_args()
    args.output.write_text(json.dumps(inventory(catalog(args.binary), args.live_keyframe), indent=2, ensure_ascii=False) + "\n")
