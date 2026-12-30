//! Evidence for production turns. A renderer can accept a perfectly valid title card.
use super::adapters::TaskMode;
use crate::engines::{hyperframes::find_html_entry, raea::RaeaAdapter};
use sha2::{Digest, Sha256};
use std::{io::Read, path::Path};

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct MovieCheck {
    required: bool,
    initial: Option<[u8; 32]>,
}

impl MovieCheck {
    pub fn start(mode: TaskMode, prompt: &str, root: &Path, engine: &str) -> Self {
        let text = prompt.to_lowercase();
        let movie = matches!(mode, TaskMode::Generate)
            || (matches!(mode, TaskMode::Edit) && regex::Regex::new(
                r"(?:\d+\s+(?:cảnh|phân cảnh|scenes?|shots?)|(?:làm|dựng|tạo|hoàn thiện|hoàn thành|finish|complete) (?:the |this |một )?(?:video|phim|clip))"
            ).unwrap().is_match(&text));
        if !movie
            || !matches!(engine, "raea" | "hyperframes" | "remotion")
            || [
                "cảnh thử",
                "bản thử",
                "test scene",
                "standalone demo",
                "storyboard only",
                "chỉ tạo storyboard",
            ]
            .iter()
            .any(|s| text.contains(s))
        {
            return Self::default();
        }
        Self {
            required: true,
            initial: source(root, engine).map(|s| Sha256::digest(s).into()),
        }
    }

    pub fn issue(self, root: &Path, engine: &str) -> Option<&'static str> {
        if !self.required {
            return None;
        }
        let Some(src) = source(root, engine) else {
            return Some("Could not verify the active entry. Check its location and registration before claiming completion.");
        };
        if src.contains("BẢN DỰNG SƠ BỘ · CẢNH")
            || src.contains("Ready for AI Generation</div>")
            || src.contains(">FrameBridge RAEA</span>")
            || (engine == "remotion"
                && src.contains(">FrameBridge</div>")
                && src.contains("function Title()"))
        {
            return Some("The active entry still contains starter or storyboard cards. Replace them with the requested scenes, connect them to the active timeline and validate again.");
        }
        // Only infer a detached change for a self-contained entry. An imported scene may
        // legitimately change without touching the entry itself.
        let unchanged = self.initial == Some(Sha256::digest(&src).into());
        if unchanged
            && match engine {
                "hyperframes" => !src.contains("src=") && !src.contains("href="),
                _ => !regex::Regex::new(
                    r#"(?:from\s*|import\s*\(?\s*|require\s*\(\s*)["'](?:\.|/|@/)"#,
                )
                .unwrap()
                .is_match(&src),
            }
        {
            return Some("The active composition is unchanged. Connect the new scene to the actual entry used for playback, then validate it. A separate test file does not update the movie.");
        }
        None
    }
}

fn source(root: &Path, engine: &str) -> Option<String> {
    let path = match engine {
        "raea" => RaeaAdapter::find_entry_tsx(root)?,
        "hyperframes" => find_html_entry(root)?,
        "remotion" => root.join("src/index.tsx"),
        _ => return None,
    };
    let dir = cap_std::fs::Dir::open_ambient_dir(root, cap_std::ambient_authority()).ok()?;
    let relative = path.strip_prefix(root).ok()?;
    if !dir.metadata(relative).ok()?.is_file() {
        return None;
    }
    let mut text = String::new();
    dir.open(relative)
        .ok()?
        .take(2 * 1024 * 1024)
        .read_to_string(&mut text)
        .ok()?;
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn production_followups_do_not_confuse_a_demo_with_the_movie() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        fs::create_dir_all(root.join("compositions")).unwrap();
        let entry = root.join("compositions/main.tsx");
        fs::write(
            &entry,
            "import {Composition} from 'raea'; const film = 'opening';",
        )
        .unwrap();
        let check = MovieCheck::start(
            TaskMode::Edit,
            "vậy làm đi, tạo 36 cảnh đó đi",
            &root,
            "raea",
        );
        fs::write(root.join("compositions/demo.tsx"), "export const scene = 1").unwrap();
        assert!(check.issue(&root, "raea").is_some());
        fs::write(
            &entry,
            "const card = <div>BẢN DỰNG SƠ BỘ · CẢNH {scene.id}</div>",
        )
        .unwrap();
        assert!(check.issue(&root, "raea").is_some());
        fs::write(&entry, "import {scene} from './demo'; render(scene)").unwrap();
        assert!(check.issue(&root, "raea").is_none());
        let modular = MovieCheck::start(TaskMode::Generate, "Dựng video", &root, "raea");
        fs::write(root.join("compositions/demo.tsx"), "export const scene = 2").unwrap();
        assert!(modular.issue(&root, "raea").is_none());
        for (mode, prompt) in [
            (TaskMode::Chat, "tạo video?"),
            (TaskMode::Edit, "Thêm giọng đọc"),
            (TaskMode::Generate, "Tạo cảnh thử riêng"),
        ] {
            assert!(MovieCheck::start(mode, prompt, &root, "raea")
                .issue(&root, "raea")
                .is_none());
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn production_followups_detect_unchanged_starters() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        use crate::engines::{raea::RaeaAdapter, remotion::RemotionAdapter, VideoEngineAdapter};
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join("index.html"),
            "<div>Ready for AI Generation</div>",
        )
        .unwrap();
        RaeaAdapter
            .init_project(&root, "vertical-short-raea")
            .unwrap();
        RemotionAdapter {
            runtime: root.join("runtime"),
        }
        .init_project(&root, "blank-remotion")
        .unwrap();
        for (engine, entry) in [
            ("hyperframes", "index.html"),
            ("raea", "compositions/main.tsx"),
            ("remotion", "src/index.tsx"),
        ] {
            let check = MovieCheck::start(TaskMode::Generate, "Create a movie", &root, engine);
            assert!(check.issue(&root, engine).is_some());
            fs::write(root.join(entry), "render(originalMovie)").unwrap();
            assert!(check.issue(&root, engine).is_none());
        }
        fs::remove_dir_all(root).unwrap();
    }
}
