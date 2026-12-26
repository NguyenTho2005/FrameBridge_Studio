//! Process-local admission for the desktop. Waiting jobs own no worker or DB transaction.
use super::Database;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::watch;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Agent,
    Render,
    Speech,
    Download,
    Image,
}
#[derive(Default)]
pub struct Production(Mutex<Vec<(String, Kind)>>);
pub struct Permit {
    pool: Arc<Production>,
    project: String,
    kind: Kind,
}
impl Drop for Permit {
    fn drop(&mut self) {
        let mut jobs = self
            .pool
            .0
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if let Some(i) = jobs
            .iter()
            .position(|(p, k)| p == &self.project && *k == self.kind)
        {
            jobs.swap_remove(i);
        }
    }
}
fn available() -> Option<u64> {
    std::fs::read_to_string("/proc/meminfo")
        .ok()?
        .lines()
        .find(|l| l.starts_with("MemAvailable:"))?
        .split_whitespace()
        .nth(1)?
        .parse::<u64>()
        .ok()
        .map(|v| v / 1024)
}
impl Production {
    pub fn has_active(&self, project: &str, kind: Kind) -> bool {
        self.0
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .iter()
            .any(|(p, k)| p == project && *k == kind)
    }

    fn admit(
        self: &Arc<Self>,
        project: &str,
        kind: Kind,
        limits: &serde_json::Value,
        mem: Option<u64>,
        cores: usize,
    ) -> Option<Permit> {
        let mut jobs = self.0.lock().unwrap();
        let limit = |name: &str, auto: usize| {
            limits[name]
                .as_u64()
                .filter(|n| *n > 0)
                .map(|n| n as usize)
                .unwrap_or(auto)
        };
        let active: std::collections::HashSet<_> = jobs.iter().map(|(p, _)| p.as_str()).collect();
        if !active.contains(project) && active.len() >= limit("projects", 2) {
            return None;
        }
        let (max, headroom) = match kind {
            Kind::Agent => (limit("agents", 2), 512),
            Kind::Render => (
                limit(
                    "renders",
                    if cores >= 8 && mem.unwrap_or(0) >= 12288 {
                        2
                    } else {
                        1
                    },
                ),
                2048,
            ),
            Kind::Speech => (limit("speech", 1), 1536),
            Kind::Download => (4, 128),
            Kind::Image => (2, 512),
        };
        if jobs.iter().filter(|(_, k)| *k == kind).count() >= max
            || mem.is_some_and(|m| m < headroom)
        {
            return None;
        }
        jobs.push((project.to_owned(), kind));
        Some(Permit {
            pool: self.clone(),
            project: project.to_owned(),
            kind,
        })
    }
}
impl Database {
    pub fn has_active_production(&self, project: &str, kind: Kind) -> bool {
        self.production.has_active(project, kind)
    }

    /// Standalone speech commands have no manager run id. Hold a sender for the
    /// duration of admission so dropping the IPC future also drops its wait.
    pub async fn speech_permit(&self, project: &str) -> crate::error::AppResult<Permit> {
        let (_sender, cancel) = watch::channel(false);
        self.acquire_production(project, Kind::Speech, cancel, || {})
            .await
            .ok_or_else(|| crate::error::AppError::Process("Speech admission cancelled".into()))
    }

    pub fn try_production(&self, project: &str, kind: Kind) -> Option<Permit> {
        let limits = self
            .get_preference("productionConcurrency")
            .ok()
            .flatten()
            .unwrap_or_default();
        self.production.admit(
            project,
            kind,
            &limits,
            available(),
            std::thread::available_parallelism()
                .map(usize::from)
                .unwrap_or(1),
        )
    }

    pub async fn acquire_production(
        &self,
        project: &str,
        kind: Kind,
        mut cancel: watch::Receiver<bool>,
        mut queued: impl FnMut(),
    ) -> Option<Permit> {
        let mut waiting = false;
        loop {
            if *cancel.borrow() {
                return None;
            }
            if let Some(p) = self.try_production(project, kind) {
                return Some(p);
            }
            if !waiting {
                queued();
                waiting = true;
            }
            tokio::select! {_ = tokio::time::sleep(Duration::from_millis(500))=>{},_ = cancel.changed()=>return None}
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parallel_projects_and_resource_pressure() {
        let s = Arc::new(Production::default());
        let config = serde_json::json!({"renders":1});
        let take = |id, k, m| s.admit(id, k, &config, Some(m), 8);
        let a = take("A", Kind::Agent, 8000).unwrap();
        let _b = take("B", Kind::Agent, 8000).unwrap();
        assert!(take("C", Kind::Agent, 8000).is_none());
        assert!(take("B", Kind::Render, 1000).is_none());
        let r = take("A", Kind::Render, 8000).unwrap();
        assert!(take("B", Kind::Render, 8000).is_none());
        drop(r);
        assert!(take("B", Kind::Render, 8000).is_some());
        drop(a);
        assert!(take("C", Kind::Agent, 8000).is_some());
    }
}
