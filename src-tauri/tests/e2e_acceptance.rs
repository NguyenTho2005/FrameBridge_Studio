use chrono::Utc;
use framebridge_rust_studio_lib::agents::discovery::discover_installed_agents;
use framebridge_rust_studio_lib::agents::models::discover_models_for_profile;
use framebridge_rust_studio_lib::agents::runner::{
    execute_agent_job, AgentExecutionParams, AgentRunManager,
};
use framebridge_rust_studio_lib::db::models::{AgentProfile, ChatSession, Project};
use framebridge_rust_studio_lib::db::Database;
use framebridge_rust_studio_lib::engines::media_probe::{extract_waveform_peaks, probe_media};
use framebridge_rust_studio_lib::engines::{EngineRegistry, RenderManager};
use framebridge_rust_studio_lib::media_protocol::serve_media_request;
use framebridge_rust_studio_lib::paths::{resolve_executable, AppPaths, SecretStore};
use framebridge_rust_studio_lib::skills::{build_skill_prompt_context, discover_skills};
use framebridge_rust_studio_lib::snapshots::create_project_snapshot;
use framebridge_rust_studio_lib::terminal::TerminalManager;
use framebridge_rust_studio_lib::timeline::{build_project_timeline, update_clip_timing_in_source};
use framebridge_rust_studio_lib::watcher::ProjectWatcher;
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{mpsc, Arc};
use std::time::Duration;

fn temp_env(label: &str) -> (PathBuf, AppPaths, Arc<Database>, Arc<SecretStore>) {
    let base = std::env::temp_dir().join(format!("fb_e2e_{label}_{}", uuid::Uuid::new_v4()));
    let paths = AppPaths::from_roots(base.join("data"), base.join("config")).unwrap();
    let db = Arc::new(Database::open(&paths).unwrap());
    let secrets = Arc::new(SecretStore::new(paths.secrets_path.clone()));
    (base, paths, db, secrets)
}

#[tokio::test]
async fn e2e_project_persistence_engines_timeline_media_and_cancel() {
    let (base, paths, db, secrets) = temp_env("core");
    let paths = Arc::new(paths);
    let registry = EngineRegistry::load(&paths.custom_engines_dir);

    // 1. Engine detection (HyperFrames + RAEA)
    let statuses = registry.list_statuses();
    let hf_status = statuses.iter().find(|s| s.id == "hyperframes").unwrap();
    let raea_status = statuses.iter().find(|s| s.id == "raea").unwrap();
    println!(
        "[E2E] HyperFrames installed={}, cli={:?}, studio_gui={:?}",
        hf_status.installed, hf_status.cli_path, hf_status.studio_gui_path
    );
    println!(
        "[E2E] RAEA installed={}, cli={:?}, version={:?}",
        raea_status.installed, raea_status.cli_path, raea_status.version
    );

    // 2. Initialize HyperFrames project + RAEA project
    let hf_dir = paths.projects_dir.join("hf-e2e");
    fs::create_dir_all(&hf_dir).unwrap();
    registry
        .get("hyperframes")
        .unwrap()
        .init_project(&hf_dir, "vertical-short-hyperframes")
        .unwrap();
    assert!(hf_dir.join("index.html").is_file());

    let raea_dir = paths.projects_dir.join("raea-e2e");
    fs::create_dir_all(&raea_dir).unwrap();
    registry
        .get("raea")
        .unwrap()
        .init_project(&raea_dir, "blank-raea")
        .unwrap();
    assert!(raea_dir.join("brief.ts").is_file());
    assert!(raea_dir.join("compositions/main.tsx").is_file());

    // 3. Persist project in SQLite, close DB, reopen and verify persistence
    let now = Utc::now().to_rfc3339();
    let proj = Project {
        id: "e2e-proj-1".into(),
        name: "E2E HyperFrames Short".into(),
        root_path: hf_dir.to_string_lossy().into_owned(),
        engine_id: "hyperframes".into(),
        agent_profile_id: None,
        model_id: None,
        selected_skills: vec![],
        archived: false,
        template_id: Some("vertical-short-hyperframes".into()),
        created_at: now.clone(),
        updated_at: now.clone(),
        last_opened_at: now.clone(),
    };
    db.insert_project(&proj).unwrap();

    // Generate real MP4 output in out/draft_preview.mp4 via ffmpeg
    if resolve_executable("ffmpeg").is_some() {
        let out_mp4 = hf_dir.join("out/draft_preview.mp4");
        let st = Command::new("ffmpeg")
            .args([
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "color=c=0x0f172a:s=540x960:d=2.0:r=30",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=523:duration=2.0",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
            ])
            .arg(&out_mp4)
            .status()
            .unwrap();
        assert!(st.success());

        // Probe real video metadata + audio waveform peaks
        let meta = probe_media(&out_mp4).unwrap();
        assert_eq!(meta.width, Some(540));
        assert_eq!(meta.height, Some(960));
        assert_eq!(meta.aspect_ratio.as_deref(), Some("9:16"));
        let peaks = extract_waveform_peaks(&out_mp4, 100).unwrap();
        assert!(!peaks.peaks.is_empty());

        // Verify fbmedia:// protocol serves Range 206 for registered project file
        let resp =
            serve_media_request(&out_mp4.to_string_lossy(), Some("bytes=0-255"), &db, &paths);
        assert_eq!(resp.status, 206);
        assert_eq!(resp.body.len(), 256);

        // Verify timeline builds honestly from composition + audio peaks
        let tl = build_project_timeline(&hf_dir, "hyperframes").unwrap();
        assert_eq!(tl.source_kind, "composition");
        assert!(tl.editable);
        assert!(!tl.audio_peaks.is_empty());
        assert!(tl.tracks.len() >= 3);

        // Verify validated timeline edit creates snapshot and updates index.html
        let scene_clip = tl
            .tracks
            .iter()
            .flat_map(|t| t.clips.iter())
            .find(|c| c.editable && c.source_file.is_some())
            .unwrap();
        update_clip_timing_in_source(
            &db,
            &paths.snapshots_dir,
            &proj.id,
            &hf_dir,
            std::path::Path::new(scene_clip.source_file.as_ref().unwrap()),
            scene_clip.source_line.unwrap(),
            0.5,
            5.0,
            tl.fps,
        )
        .unwrap();
        let html_after = fs::read_to_string(hf_dir.join("index.html")).unwrap();
        assert!(html_after.contains("data-start=\"0.50\""));
        assert!(html_after.contains("data-duration=\"5.00\""));
        assert!(!db.list_snapshots(&proj.id).unwrap().is_empty());
    }

    // 4. Verify watcher detects new asset created externally (e.g. from terminal)
    let watcher = ProjectWatcher::default();
    let (w_tx, w_rx) = mpsc::channel();
    watcher
        .watch_project(proj.id.clone(), &hf_dir, move |ev| {
            let _ = w_tx.send(ev);
        })
        .unwrap();
    tokio::time::sleep(Duration::from_millis(120)).await;
    fs::write(hf_dir.join("assets/added_from_shell.png"), b"png-data").unwrap();
    let watch_ev = w_rx.recv_timeout(Duration::from_secs(3)).unwrap();
    assert!(watch_ev.has_media_change);
    watcher.stop();

    // 5. Verify RenderManager cancellation kills long-running custom render subprocess
    fs::write(
        paths.custom_engines_dir.join("sleep_render.json"),
        serde_json::json!({
            "id": "sleep_render",
            "displayName": "Sleep Cancel Test",
            "executable": "sleep",
            "renderArgs": ["30"]
        })
        .to_string(),
    )
    .unwrap();
    let custom_reg = EngineRegistry::load(&paths.custom_engines_dir);
    let sleep_adapter = custom_reg.get("sleep_render").unwrap();
    let rm = Arc::new(RenderManager::default());
    let (job_tx, mut job_rx) = tokio::sync::mpsc::unbounded_channel();
    let started = tokio::time::timeout(
        Duration::from_secs(3),
        rm.start_render(
            sleep_adapter,
            db.clone(),
            proj.id.clone(),
            hf_dir.clone(),
            "draft".into(),
            move |ev| {
                let _ = job_tx.send(ev);
            },
        ),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(started.status, "running");
    assert!(started.output_path.is_none());
    assert!(rm.cancel(&started.id).await);
    let job_res = tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let event = job_rx.recv().await.unwrap();
            if event.status != "running" {
                break event;
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(job_res.status, "cancelled");
    assert_eq!(job_res.job_id, started.id);
    assert!(job_res.output_path.is_none());

    // A previous draft must never make a zero-exit renderer look successful.
    fs::write(hf_dir.join("out/draft_preview.mp4"), b"previous draft").unwrap();
    fs::write(
        paths.custom_engines_dir.join("empty_render.json"),
        serde_json::json!({
            "id": "empty_render",
            "displayName": "Empty Render Test",
            "executable": "true",
            "renderArgs": []
        })
        .to_string(),
    )
    .unwrap();
    let empty_adapter = EngineRegistry::load(&paths.custom_engines_dir)
        .get("empty_render")
        .unwrap();
    let (event_tx, mut event_rx) = tokio::sync::mpsc::unbounded_channel();
    rm.start_render(
        empty_adapter,
        db.clone(),
        proj.id.clone(),
        hf_dir.clone(),
        "draft".into(),
        move |event| {
            let _ = event_tx.send(event);
        },
    )
    .await
    .unwrap();
    let failed = tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let event = event_rx.recv().await.unwrap();
            if event.status != "running" {
                break event;
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(failed.status, "failed");
    assert!(failed.output_path.is_none());
    assert_eq!(
        fs::read(hf_dir.join("out/draft_preview.mp4")).unwrap(),
        b"previous draft"
    );

    // 6. Verify AgentRunner detects permission_denied AND unchanged-source exit 0
    let perm_script = base.join("mock_perm_denied.sh");
    fs::write(
        &perm_script,
        "#!/usr/bin/env bash\necho 'Error: permission denied writing file' >&2\nexit 1\n",
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&perm_script, fs::Permissions::from_mode(0o755)).unwrap();
    }

    let noop_script = base.join("mock_noop.sh");
    fs::write(&noop_script, "#!/usr/bin/env bash\necho 'Done' \nexit 0\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&noop_script, fs::Permissions::from_mode(0o755)).unwrap();
    }

    let agent_mgr = Arc::new(AgentRunManager::default());
    let sess = ChatSession {
        id: "s-e2e".into(),
        project_id: proj.id.clone(),
        agent_profile_id: Some("prof-perm".into()),
        external_session_id: None,
        title: "E2E".into(),
        created_at: now.clone(),
        updated_at: now.clone(),
    };
    db.upsert_session(&sess).unwrap();

    let perm_profile = AgentProfile {
        deadline_policy: None,
        adapter_options: None,
        id: "prof-perm".into(),
        name: "PermCheck".into(),
        adapter_kind: "custom_cli".into(),
        executable_path: Some(perm_script.to_string_lossy().into_owned()),
        args: vec![],
        input_mode: "arg".into(),
        model_arg_flag: None,
        env: BTreeMap::new(),
        working_dir_override: None,
        timeout_secs: 30,
        endpoint_url: None,
        secret_ref: None,
        has_secret: false,
        default_model: None,
        last_used_model: None,
        manual_models: vec![],
        is_default: false,
        created_at: now.clone(),
        updated_at: now.clone(),
    };
    let res_perm = execute_agent_job(
        AgentExecutionParams {
            audio_tools: None,
            run_id: "r-perm".into(),
            project: proj.clone(),
            profile: perm_profile,
            session: sess.clone(),
            user_message_id: "u1".into(),
            assistant_message_id: "a1".into(),
            prompt: "test".into(),
            full_prompt: "test".into(),
            model_id: None,
            attachments: vec![],
            reasoning_effort: None,
            mode: framebridge_rust_studio_lib::agents::adapters::TaskMode::Generate,
            full_access: false,
            initial_logs: vec![],
        },
        Arc::clone(&db),
        Arc::clone(&paths),
        Arc::clone(&secrets),
        Arc::clone(&agent_mgr),
        |_| {},
    )
    .await
    .unwrap();
    assert_eq!(res_perm.status, "permission_denied");

    let noop_profile = AgentProfile {
        id: "prof-noop".into(),
        name: "NoopCheck".into(),
        executable_path: Some(noop_script.to_string_lossy().into_owned()),
        ..AgentProfile {
            deadline_policy: None,
            adapter_options: None,
            id: "".into(),
            name: "".into(),
            adapter_kind: "custom_cli".into(),
            executable_path: None,
            args: vec![],
            input_mode: "arg".into(),
            model_arg_flag: None,
            env: BTreeMap::new(),
            working_dir_override: None,
            timeout_secs: 30,
            endpoint_url: None,
            secret_ref: None,
            has_secret: false,
            default_model: None,
            last_used_model: None,
            manual_models: vec![],
            is_default: false,
            created_at: now.clone(),
            updated_at: now,
        }
    };
    let res_noop = execute_agent_job(
        AgentExecutionParams {
            audio_tools: None,
            run_id: "r-noop".into(),
            project: proj.clone(),
            profile: noop_profile,
            session: sess,
            user_message_id: "u2".into(),
            assistant_message_id: "a2".into(),
            prompt: "test".into(),
            full_prompt: "test".into(),
            model_id: None,
            attachments: vec![],
            reasoning_effort: None,
            mode: framebridge_rust_studio_lib::agents::adapters::TaskMode::Generate,
            full_access: false,
            initial_logs: vec![],
        },
        Arc::clone(&db),
        Arc::clone(&paths),
        Arc::clone(&secrets),
        Arc::clone(&agent_mgr),
        |_| {},
    )
    .await
    .unwrap();
    // Crucial: exit code 0 without file changes MUST NOT report completed when expect_code_changes=true
    assert_eq!(res_noop.status, "source_unchanged");

    // 7. Re-open SQLite DB to verify persistence across restarts
    let db_reopened = Database::open(&paths).unwrap();
    let persisted = db_reopened.get_project(&proj.id).unwrap().unwrap();
    assert_eq!(persisted.name, "E2E HyperFrames Short");

    // 8. Real PTY interactive test inside project directory
    let term_mgr = TerminalManager::default();
    let (pty_tx, pty_rx) = mpsc::channel();
    term_mgr
        .create_tab(
            Some("e2e-term".into()),
            Some("E2E".into()),
            &hf_dir,
            24,
            80,
            None,
            move |ev| {
                use base64::Engine as _;
                if let Ok(b) = base64::engine::general_purpose::STANDARD.decode(&ev.data_b64) {
                    let _ = pty_tx.send(String::from_utf8_lossy(&b).into_owned());
                }
            },
            |_| {},
        )
        .unwrap();
    term_mgr.write("e2e-term", b"pwd\n").unwrap();
    let mut pwd_out = String::new();
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    while std::time::Instant::now() < deadline {
        if let Ok(s) = pty_rx.recv_timeout(Duration::from_millis(150)) {
            pwd_out.push_str(&s);
            if pwd_out.contains("hf-e2e") {
                break;
            }
        }
    }
    assert!(pwd_out.contains("hf-e2e"), "PTY pwd output: {pwd_out}");
    term_mgr.close_tab("e2e-term").unwrap();

    // 9. Snapshot check
    let snap =
        create_project_snapshot(&db_reopened, &paths.snapshots_dir, &proj.id, &hf_dir, "e2e")
            .unwrap();
    assert!(snap.file_count >= 1);

    let _ = fs::remove_dir_all(&base);
}

#[tokio::test]
async fn e2e_host_agents_models_skills_and_raea_probe() {
    let (base, _paths, _db, secrets) = temp_env("host");

    let agents = discover_installed_agents();
    for a in &agents {
        println!(
            "[HOST AGENT] {} ({}) installed={} path={:?} ver={:?} auth={}",
            a.display_name,
            a.adapter_kind_placeholder(),
            a.installed,
            a.executable_path,
            a.version,
            a.auth_status
        );
    }

    // Check OpenCode dynamic models if installed & writable XDG exists (outside sandbox)
    if let Some(oc) = agents
        .iter()
        .find(|a| a.adapter_kind == "opencode" && a.installed)
    {
        let profile = AgentProfile {
            deadline_policy: None,
            adapter_options: None,
            id: "oc-host".into(),
            name: "OpenCode".into(),
            adapter_kind: "opencode".into(),
            executable_path: oc.executable_path.clone(),
            args: vec![],
            input_mode: "arg".into(),
            model_arg_flag: Some("-m".into()),
            env: BTreeMap::new(),
            working_dir_override: None,
            timeout_secs: 60,
            endpoint_url: None,
            secret_ref: None,
            has_secret: false,
            default_model: None,
            last_used_model: None,
            manual_models: vec!["manual/test-model".into()],
            is_default: true,
            created_at: "".into(),
            updated_at: "".into(),
        };
        let disc = discover_models_for_profile(&profile, &secrets, false).await;
        println!(
            "[HOST MODELS: opencode] status={} count={} default={:?} msg={:?}",
            disc.status,
            disc.models.len(),
            disc.default_model,
            disc.message
        );
        assert!(disc.models.iter().any(|m| m.id == "manual/test-model"));
    }

    // Codex uses model/list where the host app-server can start.
    if let Some(cx) = agents.iter().find(|a| a.adapter_kind == "codex") {
        let profile = AgentProfile {
            deadline_policy: None,
            adapter_options: None,
            id: "cx-host".into(),
            name: "Codex".into(),
            adapter_kind: "codex".into(),
            executable_path: cx.executable_path.clone(),
            args: vec![],
            input_mode: "arg".into(),
            model_arg_flag: Some("-m".into()),
            env: BTreeMap::new(),
            working_dir_override: None,
            timeout_secs: 60,
            endpoint_url: None,
            secret_ref: None,
            has_secret: false,
            default_model: None,
            last_used_model: None,
            manual_models: vec!["o4-mini".into()],
            is_default: false,
            created_at: "".into(),
            updated_at: "".into(),
        };
        let disc = discover_models_for_profile(&profile, &secrets, false).await;
        assert!(["ok", "error"].contains(&disc.status.as_str()));
        if disc.status == "ok" {
            assert!(disc.models.iter().any(|model| model.source == "rpc"));
        }
        println!(
            "[HOST MODELS: codex] status={} count={}",
            disc.status,
            disc.models.len()
        );
        assert!(disc
            .models
            .iter()
            .any(|m| m.id == "o4-mini" && m.source == "manual"));
    }

    let skills = discover_skills(&[]);
    println!("[HOST SKILLS] discovered {} skill(s)", skills.len());
    if let Some(mech) = skills.iter().find(|s| s.is_mech_pixel) {
        let ctx = build_skill_prompt_context(&[mech.id.clone()], &skills, "hyperframes");
        assert!(ctx.contains("mech-pixel"));
    }

    let _ = fs::remove_dir_all(&base);
}

trait AdapterKindHelper {
    fn adapter_kind_placeholder(&self) -> &str;
}
impl AdapterKindHelper for framebridge_rust_studio_lib::agents::discovery::DiscoveredAgent {
    fn adapter_kind_placeholder(&self) -> &str {
        &self.adapter_kind
    }
}

fn acceptance_profile(kind: &str, id: &str) -> AgentProfile {
    AgentProfile {
        id: id.into(),
        name: kind.into(),
        adapter_kind: kind.into(),
        deadline_policy: None,
        adapter_options: None,
        executable_path: None,
        args: vec![],
        input_mode: "arg".into(),
        model_arg_flag: None,
        env: BTreeMap::new(),
        working_dir_override: None,
        timeout_secs: 100,
        endpoint_url: None,
        secret_ref: None,
        has_secret: false,
        default_model: None,
        last_used_model: None,
        manual_models: vec![],
        is_default: false,
        created_at: Utc::now().to_rfc3339(),
        updated_at: Utc::now().to_rfc3339(),
    }
}

fn acceptance_project(root: &std::path::Path, db: &Database) -> Project {
    let now = Utc::now().to_rfc3339();
    let project = Project {
        id: uuid::Uuid::new_v4().to_string(),
        name: "Agent acceptance".into(),
        root_path: root.to_string_lossy().into_owned(),
        engine_id: "hyperframes".into(),
        agent_profile_id: None,
        model_id: None,
        selected_skills: vec![],
        archived: false,
        template_id: None,
        created_at: now.clone(),
        updated_at: now.clone(),
        last_opened_at: now,
    };
    db.insert_project(&project).unwrap();
    project
}

async fn acceptance_run(
    profile: AgentProfile,
    project: Project,
    session_id: String,
    prompt: &str,
    mode: framebridge_rust_studio_lib::agents::adapters::TaskMode,
    db: Arc<Database>,
    paths: Arc<AppPaths>,
    secrets: Arc<SecretStore>,
) -> framebridge_rust_studio_lib::db::models::ChatMessage {
    let session = db
        .list_sessions(&project.id)
        .unwrap()
        .into_iter()
        .find(|session| session.id == session_id)
        .unwrap_or_else(|| {
            let now = Utc::now().to_rfc3339();
            let session = ChatSession {
                id: session_id,
                project_id: project.id.clone(),
                agent_profile_id: Some(profile.id.clone()),
                external_session_id: None,
                title: "Agent acceptance".into(),
                created_at: now.clone(),
                updated_at: now,
            };
            db.upsert_session(&session).unwrap();
            session
        });
    let model_id = profile.default_model.clone();
    let manager = Arc::new(AgentRunManager::default());
    let approvals = manager.clone();
    let audio_tools = framebridge_rust_studio_lib::agents::adapters::contract::AdapterContract::for_profile(&profile)
        .capabilities.native_tool_broker.then(|| {
            use framebridge_rust_studio_lib::{
                audio_studio::{agent_bridge::AudioToolContext, AudioStudioManager}, tts::TtsManager,
            };
            AudioToolContext {
                db: db.clone(), paths: paths.clone(), secrets: secrets.clone(),
                tts: Arc::new(TtsManager::new(&paths.data_dir)), audio: Arc::new(AudioStudioManager::new()),
            }
        });
    // Match Studio's running row so streamed tool checkpoints can persist.
    let assistant_message_id = uuid::Uuid::new_v4().to_string();
    db.upsert_message(&framebridge_rust_studio_lib::db::models::ChatMessage {
        id: assistant_message_id.clone(),
        session_id: session.id.clone(),
        role: "assistant".into(),
        status: "running".into(),
        content: String::new(),
        attachments: vec![],
        logs: vec![],
        changed_files: vec![],
        output_path: None,
        created_at: Utc::now().to_rfc3339(),
    }).unwrap();
    execute_agent_job(
        AgentExecutionParams {
            audio_tools,
            run_id: uuid::Uuid::new_v4().to_string(),
            project,
            profile,
            session,
            user_message_id: uuid::Uuid::new_v4().to_string(),
            assistant_message_id,
            prompt: prompt.into(),
            full_prompt: prompt.into(),
            model_id,
            attachments: vec![],
            reasoning_effort: None,
            mode,
            full_access: false,
            initial_logs: vec![],
        },
        db,
        paths,
        secrets,
        manager,
        move |event| {
            if let Some(id) = event.approval_id {
                let approvals = approvals.clone();
                println!("[REAL] approval declined by unattended test");
                tokio::spawn(async move {
                    approvals.resolve_approval(&id, false).await;
                });
            }
        },
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn imported_json_cli_runs_a_real_process_and_completes_chat_without_source_changes() {
    use framebridge_rust_studio_lib::agents::{adapters::TaskMode, manifest::AdapterManifest};
    let (base, paths, db, secrets) = temp_env("portable-adapter");
    let manifest = AdapterManifest::parse(
        r#"{
        "version":1,"name":"Local JSON CLI","transport":"cli","executable":"/usr/bin/printf",
        "args":["{\"answer\":\"%s\"}","{prompt}"],"output":"json","response":{"text":"/answer"}
    }"#,
    )
    .unwrap();
    let mut profile = acceptance_profile("custom_cli", "portable-adapter");
    manifest.apply_to(&mut profile);
    db.upsert_agent_profile(&profile).unwrap();
    let saved = db
        .get_agent_profile(&profile.id, &secrets)
        .unwrap()
        .unwrap();
    let exported = AdapterManifest::from_profile(&saved).unwrap();
    AdapterManifest::parse(&serde_json::to_string(&exported).unwrap()).unwrap();
    let project = acceptance_project(&paths.projects_dir, &db);
    let message = acceptance_run(
        saved,
        project,
        "adapter-chat".into(),
        "Xin chào",
        TaskMode::Chat,
        db,
        Arc::new(paths),
        secrets,
    )
    .await;
    assert_eq!(message.status, "completed");
    assert_eq!(message.content, "Xin chào");
    assert!(message.changed_files.is_empty());
    assert!(message
        .logs
        .iter()
        .any(|line| line.contains(r#"{"answer":"Xin chào"}"#)));
    let _ = fs::remove_dir_all(base);
}

#[tokio::test]
#[ignore = "uses configured agent accounts and may consume provider quota"]
async fn real_agent_conversation_and_optional_generation() {
    use framebridge_rust_studio_lib::agents::adapters::TaskMode;
    let kind = std::env::var("FB_E2E_AGENT").expect("Set FB_E2E_AGENT to a built-in adapter kind");
    let (base, paths, db, secrets) = temp_env(&kind);
    let paths = Arc::new(paths);
    let mut profile = acceptance_profile(&kind, &kind);
    profile.default_model = std::env::var("FB_E2E_MODEL").ok();
    if kind == "gemini" && std::env::var_os("FB_E2E_TRUST_FIXTURE").is_some() {
        // Applies only to this fresh isolated test working directory.
        profile.args.push("--skip-trust".into());
    }
    let project = acceptance_project(&paths.projects_dir, &db);
    let session = format!("{kind}-conversation");
    println!("[REAL] project {}", base.display());
    let models = discover_models_for_profile(&profile, &secrets, false).await;
    println!(
        "[REAL] {kind} catalog status={} entries={}",
        models.status,
        models.models.len()
    );
    let message = acceptance_run(
        profile.clone(),
        project.clone(),
        session.clone(),
        "Xin chào, hãy cho tôi biết bạn đang sử dụng agent và model nào.",
        TaskMode::Chat,
        db.clone(),
        paths.clone(),
        secrets.clone(),
    )
    .await;
    println!(
        "[REAL] chat status={} content={}",
        message.status, message.content
    );
    for usage in message
        .logs
        .iter()
        .filter(|line| line.starts_with("[agent usage]"))
    {
        println!("{usage}");
    }
    assert_eq!(message.status, "completed");
    assert!(!message.content.trim().is_empty());
    assert!(message.changed_files.is_empty());
    if matches!(kind.as_str(), "opencode" | "codex" | "agy") {
        assert!(db.list_sessions(&project.id).unwrap()[0]
            .external_session_id
            .is_some());
        if std::env::var_os("FB_E2E_RESUME").is_some() {
            let followup = acceptance_run(
                profile.clone(),
                project.clone(),
                session,
                "Tóm tắt bằng một câu ngắn nội dung câu trả lời trước của bạn.",
                TaskMode::Chat,
                db.clone(),
                paths.clone(),
                secrets.clone(),
            )
            .await;
            println!(
                "[REAL] continuation status={} content={}",
                followup.status, followup.content
            );
            assert_eq!(followup.status, "completed");
        }
    }
    if std::env::var_os("FB_E2E_GENERATE").is_some() {
        let registry = EngineRegistry::load(&paths.custom_engines_dir);
        let engine = registry.get("hyperframes").unwrap();
        let directory = PathBuf::from(&project.root_path);
        engine
            .init_project(&directory, "vertical-short-hyperframes")
            .unwrap();
        profile.timeout_secs = 420;
        let skills = discover_skills(&[]);
        let selected: Vec<_> = skills
            .iter()
            .filter(|skill| skill.name == "hyperframes")
            .take(1)
            .map(|skill| skill.id.clone())
            .collect();
        let context: String = build_skill_prompt_context(&selected, &skills, "hyperframes")
            .chars()
            .take(4500)
            .collect();
        let prompt = format!("Create an original five-second motion graphics composition using the selected engine and installed skills. Update index.html directly. Use the starter's HyperFrames structure and a paused GSAP timeline. Animate an abstract lighthouse with a sweeping beam and animated ocean waves. Keep everything in the project. Make the source edits directly. Skip all shell validation, external downloads, and rendering. FrameBridge will verify and render it after the turn.\n\n{context}");
        let generated = acceptance_run(
            profile,
            project.clone(),
            format!("{kind}-video"),
            &prompt,
            TaskMode::Generate,
            db.clone(),
            paths,
            secrets,
        )
        .await;
        println!(
            "[REAL] generation status={} files={:?} reply={}",
            generated.status, generated.changed_files, generated.content
        );
        assert_eq!(generated.status, "completed");
        assert!(generated
            .changed_files
            .iter()
            .any(|path| path == "index.html"));
        let report = engine.validate_project(&directory).unwrap();
        println!("[REAL] validation: {report:?}");
        assert!(report.valid);
        let manager = Arc::new(RenderManager::default());
        let job = manager
            .start_render(
                engine,
                db.clone(),
                project.id.clone(),
                directory,
                "draft".into(),
                |_| {},
            )
            .await
            .unwrap();
        let rendered = tokio::time::timeout(Duration::from_secs(150), async {
            loop {
                if let Some(job) = db
                    .list_render_jobs(&project.id)
                    .unwrap()
                    .into_iter()
                    .find(|record| record.id == job.id && record.status != "running")
                {
                    break job;
                }
                tokio::time::sleep(Duration::from_millis(300)).await;
            }
        })
        .await
        .unwrap();
        println!(
            "[REAL] rendering status={} output={:?} error={:?}",
            rendered.status, rendered.output_path, rendered.error
        );
        assert_eq!(rendered.status, "completed");
        let output = rendered.output_path.unwrap();
        let video = probe_media(std::path::Path::new(&output)).unwrap();
        println!("[REAL] ffprobe: {video:?}");
        assert!((video.duration_secs - 5.0).abs() < 0.2);
    }
}

#[tokio::test]
async fn portable_rpc_retains_events_sent_before_the_request_response() {
    use framebridge_rust_studio_lib::agents::{adapters::TaskMode, manifest::AdapterManifest};
    let (base, paths, db, secrets) = temp_env("portable-rpc");
    let program = base.join("rpc.py");
    fs::write(
        &program,
        r#"
import json
import sys

def send(message):
    print(json.dumps({"jsonrpc": "2.0", **message}), flush=True)

for line in sys.stdin:
    request = json.loads(line)
    assert request["jsonrpc"] == "2.0"
    if request["method"] == "models":
        send({"id": request["id"], "result": [{"id": "local-test", "name": "Local test"}]})
    elif request["method"] == "reply":
        send({"method": "update", "params": {"delta": request["params"]["prompt"]}})
        send({"id": request["id"], "result": {}})
        send({"method": "update", "params": {"done": True}})
"#,
    )
    .unwrap();
    let description = serde_json::json!({
        "version": 1, "name": "Local RPC", "transport": "rpc", "executable": "python3",
        "args": [program],
        "rpc": {"method":"reply","params":{"prompt":"{prompt}"},"eventMethod":"update","modelsMethod":"models"},
        "response": {"delta":"/delta","completion":"/done"}
    });
    let mut profile = acceptance_profile("custom_rpc", "portable-rpc");
    AdapterManifest::parse(&description.to_string())
        .unwrap()
        .apply_to(&mut profile);
    let catalog = discover_models_for_profile(&profile, &secrets, false).await;
    assert_eq!(catalog.status, "ok");
    assert_eq!(catalog.models[0].id, "local-test");
    let project = acceptance_project(&paths.projects_dir, &db);
    let message = acceptance_run(
        profile,
        project,
        "rpc-chat".into(),
        "Xin chào",
        TaskMode::Chat,
        db,
        Arc::new(paths),
        secrets,
    )
    .await;
    assert_eq!(message.status, "completed");
    assert_eq!(message.content, "Xin chào");
    let _ = fs::remove_dir_all(base);
}

#[tokio::test]
async fn custom_rpc_broker_discovery_and_user_denial_are_enforced() {
    use framebridge_rust_studio_lib::agents::{adapters::TaskMode, manifest::AdapterManifest};
    let (base, paths, db, secrets) = temp_env("broker-rpc");
    let program = base.join("broker.py");
    fs::write(&program, r#"
import json
import sys

def send(**packet):
    print(json.dumps({"jsonrpc": "2.0", **packet}), flush=True)

start = json.loads(sys.stdin.readline())
send(id=start["id"], result={})
send(id="list", method="framebridge/tools/list")
tools = json.loads(sys.stdin.readline())
assert tools["id"] == "list"
names = {tool["name"] for tool in tools["result"]["tools"]}
assert "framebridge_web_read" in names
send(id="decline", method="framebridge/tools/call", params={
    "name": "framebridge_web_read", "arguments": {"url": "https://example.com"},
})
answer = json.loads(sys.stdin.readline())
assert answer["id"] == "decline"
assert answer["error"]["data"]["code"] == "PERMISSION_DENIED"
send(id="unregistered", method="framebridge/tools/call", params={
    "name": "audio.delete_model", "arguments": {"model_id": "zerotts-vi-onnx"},
})
answer = json.loads(sys.stdin.readline())
assert answer["error"]["data"]["code"] == "VALIDATION_FAILED"
send(method="update", params={"delta": "broker policy verified", "done": True})
"#).unwrap();
    let manifest = serde_json::json!({
        "version":1,"name":"Broker fixture","transport":"rpc","executable":"python3",
        "args":[program],"timeoutSeconds":15,
        "rpc":{"method":"reply","eventMethod":"update","toolBroker":true},
        "response":{"delta":"/delta","completion":"/done"}
    });
    let mut profile = acceptance_profile("custom_rpc", "broker-rpc");
    AdapterManifest::parse(&manifest.to_string()).unwrap().apply_to(&mut profile);
    db.upsert_agent_profile(&profile).unwrap();
    let project = acceptance_project(&paths.projects_dir, &db);
    let message = acceptance_run(
        profile, project, "broker-chat".into(), "Broker policy", TaskMode::Chat,
        db, Arc::new(paths), secrets,
    ).await;
    assert_eq!(message.status, "completed", "{:?}", message.logs);
    assert_eq!(message.content, "broker policy verified");
    let _ = fs::remove_dir_all(base);
}

#[tokio::test]
async fn custom_http_streams_sse_over_loopback() {
    use framebridge_rust_studio_lib::agents::{adapters::TaskMode, manifest::AdapterManifest};
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut stream = BufReader::new(stream);
        let mut line = String::new();
        stream.read_line(&mut line).await.unwrap();
        assert!(line.starts_with("POST /v1/chat/completions "));
        let mut size = 0;
        loop {
            line.clear();
            stream.read_line(&mut line).await.unwrap();
            if line.trim().is_empty() {
                break;
            }
            if let Some((name, value)) = line.split_once(':') {
                if name.eq_ignore_ascii_case("content-length") {
                    size = value.trim().parse().unwrap();
                }
            }
        }
        let mut request = vec![0; size];
        stream.read_exact(&mut request).await.unwrap();
        let request: serde_json::Value = serde_json::from_slice(&request).unwrap();
        assert_eq!(request["messages"][0]["content"], "Xin chào");
        assert_eq!(request["model"], "local-protocol-test");
        assert_eq!(request["stream"], true);
        stream
            .write_all(
                b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n",
            )
            .await
            .unwrap();
        stream
            .write_all(b"data: {\"choices\":[{\"delta\":{\"content\":\"Xin ")
            .await
            .unwrap();
        tokio::task::yield_now().await;
        stream
            .write_all("chào\"}}]}\r\n\r\ndata: [DONE]\r\n\r\n".as_bytes())
            .await
            .unwrap();
    });
    let (base, paths, db, secrets) = temp_env("http-sse");
    let mut profile = acceptance_profile("custom_http", "http-sse");
    let manifest = serde_json::json!({
        "version":1,"name":"Local SSE","transport":"http","endpoint":format!("http://{address}/v1"),
        "defaultModel":"local-protocol-test","inputMode":"sse"
    });
    AdapterManifest::parse(&manifest.to_string())
        .unwrap()
        .apply_to(&mut profile);
    let project = acceptance_project(&paths.projects_dir, &db);
    let message = acceptance_run(
        profile,
        project,
        "http-chat".into(),
        "Xin chào",
        TaskMode::Chat,
        db,
        Arc::new(paths),
        secrets,
    )
    .await;
    server.await.unwrap();
    assert_eq!(message.status, "completed");
    assert_eq!(message.content, "Xin chào");
    let _ = fs::remove_dir_all(base);
}

#[test]
fn legacy_tool_discovery_does_not_interrupt_active_studio_jobs() {
    use framebridge_rust_studio_lib::{db::models::RenderJobRecord, paths::APP_SLUG};

    let base = std::env::temp_dir().join(format!("fb-cli-recovery-{}", uuid::Uuid::new_v4()));
    let paths = AppPaths::from_roots_with_cache(
        base.join("data").join(APP_SLUG),
        base.join("config").join(APP_SLUG),
        base.join("cache").join(APP_SLUG),
    )
    .unwrap();
    let db = Database::open(&paths).unwrap();
    let project = acceptance_project(&paths.projects_dir, &db);
    let job = RenderJobRecord {
        id: "in-flight".into(),
        project_id: project.id.clone(),
        engine_id: "hyperframes".into(),
        quality: "draft".into(),
        entry_file: None,
        output_path: None,
        status: "running".into(),
        error: None,
        started_at: Utc::now().to_rfc3339(),
        finished_at: None,
    };
    db.upsert_render_job(&job).unwrap();

    for flag in ["--audio-tools", "--tts-tools", "--studio-tools", "--media-tools"] {
        let result = std::process::Command::new(env!("CARGO_BIN_EXE_framebridge-rust-studio"))
            .arg(flag)
            .env("XDG_DATA_HOME", base.join("data"))
            .env("XDG_CONFIG_HOME", base.join("config"))
            .env("XDG_CACHE_HOME", base.join("cache"))
            .output()
            .unwrap();
        assert!(result.status.success(), "{flag}: {:?}", result.stderr);
        assert_eq!(db.list_render_jobs(&project.id).unwrap()[0].status, "running", "{flag}");
    }

    // The stdio bridge resolves desktop paths from XDG, so isolate the full
    // process before calling tools that open the application database.
    let mut mcp = Command::new(env!("CARGO_BIN_EXE_framebridge-rust-studio"))
        .arg("--nle-mcp")
        .env("XDG_DATA_HOME", base.join("data"))
        .env("XDG_CONFIG_HOME", base.join("config"))
        .env("XDG_CACHE_HOME", base.join("cache"))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    use std::io::Write;
    writeln!(
        mcp.stdin.take().unwrap(),
        "{}",
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "subtitle.extract_spoken_text",
                "arguments": {"text": r"{\pos(10,20)\kf40}Xin {\c&H00FFFF&}chào"}
            }
        })
    )
    .unwrap();
    let response = mcp.wait_with_output().unwrap();
    assert!(response.status.success());
    let result: serde_json::Value = serde_json::from_slice(&response.stdout).unwrap();
    assert_eq!(result["result"]["isError"], false, "{result}");
    assert!(result["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("Xin chào"), "{result}");
    assert_eq!(db.list_render_jobs(&project.id).unwrap()[0].status, "running");

    drop(db);
    let _ = fs::remove_dir_all(base);
}

#[cfg(unix)]
#[tokio::test]
async fn codex_detached_scene_gets_one_scoped_correction_unless_declined() {
    use framebridge_rust_studio_lib::agents::adapters::TaskMode;
    use std::os::unix::fs::PermissionsExt;
    let (base, paths, db, secrets) = temp_env("studio-follow-through");
    let paths = Arc::new(paths);
    let agent = base.join("app-server");
    fs::write(&agent, r#"#!/usr/bin/python3
import json, sys, pathlib
def emit(**packet):
    print(json.dumps(packet), flush=True)
for raw in sys.stdin:
    msg=json.loads(raw)
    method=msg.get('method')
    if method=='initialize': emit(id=msg['id'],result={})
    read_only = pathlib.Path('plan').exists()
    if method=='thread/start':
        tools = {tool["name"] for tool in msg["params"]["dynamicTools"]}
        assert {"framebridge_generate_speech", "framebridge_render_video", "framebridge_audio_models"} <= tools
        if read_only:
            assert msg["params"]["sandbox"] == "read-only"
        emit(id=msg['id'],result={'thread':{'id':'movie'}})
    if method=='turn/start':
        assert msg['params']['threadId']=='movie'
        n=len(pathlib.Path('turns').read_text()) if pathlib.Path('turns').exists() else 0
        pathlib.Path('turns').write_text('x'*(n+1))
        assert n < 2
        emit(id=msg['id'],result={'turn':{'id':str(n)}})
        if n == 1:
            assert msg['params']['sandboxPolicy']['type']=='workspaceWrite'
            assert not msg['params']['sandboxPolicy']['networkAccess']
            assert msg['params']['approvalPolicy']=='never'
            emit(id=99,method='item/tool/call',params={'threadId':'movie','turnId':str(n),'tool':'framebridge_render_video','arguments':{}})
            reply=json.loads(sys.stdin.readline())['result']
            assert not reply['success'] and 'Automatic integration' in str(reply)
        if read_only:
            for tool, allowed in [('framebridge_generate_speech', False), ('framebridge_audio_models', True)]:
                emit(id=97, method='item/tool/call', params={'threadId':'movie','turnId':str(n),'tool':tool,'arguments':{}})
                assert json.loads(sys.stdin.readline())['result']['success'] == allowed
            emit(method='item/agentMessage/delta', params={'itemId':'plan','delta':'Read-only plan'})
            emit(method='turn/completed', params={'turn':{'id':str(n),'status':'completed'}})
            continue
        if n == 0:
            pathlib.Path('compositions/demo.tsx').write_text('export const scene = 1')
            if pathlib.Path('decline').exists():
                emit(id=91,method='item/fileChange/requestApproval',params={'reason':'decline fixture'})
                assert json.loads(sys.stdin.readline())['result']['decision']=='decline'
        elif pathlib.Path('integrate').exists():
            pathlib.Path('compositions/main.tsx').write_text("import {scene} from './demo'; render(scene)")
        emit(method='item/completed',params={'threadId':'movie','turnId':str(n),'item':{'type':'fileChange','status':'completed','changes':[{'path':'compositions/demo.tsx'}]}})
        emit(method='item/agentMessage/delta',params={'itemId':'first','delta':'Step'})
        emit(method='item/agentMessage/delta',params={'itemId':'last','delta':'Report'})
        emit(method='turn/completed',params={'turn':{'id':str(n),'status':'completed'}})
"#).unwrap();
    fs::set_permissions(&agent, fs::Permissions::from_mode(0o700)).unwrap();
    for (scenario, turns, status) in [
        ("integrate", "xx", "completed"),
        ("detached", "xx", "incomplete"),
        ("decline", "x", "incomplete"),
        ("plan", "x", "completed"),
    ] {
        let root = base.join(scenario);
        fs::create_dir_all(root.join("compositions")).unwrap();
        fs::write(root.join(scenario), "").unwrap();
        fs::write(root.join("compositions/main.tsx"), "const opening = 1").unwrap();
        let mut project = acceptance_project(&root, &db);
        project.engine_id = "raea".into();
        db.update_project(&project).unwrap();
        let mut profile = acceptance_profile("codex", scenario);
        profile.executable_path = Some(agent.display().to_string());
        let (prompt, mode) = if scenario == "plan" {
            ("Lập kế hoạch video, chưa sửa tệp", TaskMode::Plan)
        } else {
            ("vậy làm đi, tạo 36 cảnh đó đi", TaskMode::Edit)
        };
        let result = acceptance_run(profile, project, scenario.into(), prompt, mode,
            db.clone(), paths.clone(), secrets.clone()).await;
        assert_eq!(fs::read_to_string(root.join("turns")).unwrap(), turns, "{scenario}: {}", result.content);
        assert_eq!(result.status, status, "{scenario}: {:?} {}", result.logs, result.content);
        if scenario == "plan" {
            assert_eq!(result.content, "Read-only plan");
            assert!(!root.join("compositions/demo.tsx").exists());
        } else {
            assert!(result.content.ends_with("Step\n\nReport"));
        }
    }
    fs::remove_dir_all(base).unwrap();
}
