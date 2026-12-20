//! What the runtime tells the module page and the kernel module page.

use super::*;

impl App {
    /// The modules the data partition holds, or why they could not be read.
    pub fn set_modules(&mut self, rows: Result<Vec<ModuleRow>, String>) {
        self.state.modules = Some(rows);
    }

    /// The KMI the running kernel is, or why it could not be read.
    pub fn set_lkm_kmi(&mut self, kmi: Result<String, String>) {
        self.state.lkm_kmi = Some(kmi);
    }

    /// Patching has begun with `provider`.
    pub fn lkm_started(&mut self, provider: &str, slot: &str, partition: &str) {
        let mut log = Vec::new();
        log.push(format!("{provider}: {partition}{slot}"));
        self.state.lkm = Some(LkmJob { provider: provider.into(), log, stage: LkmStage::Asking, end: None });
    }

    /// A line the work or the patcher printed.
    pub fn lkm_log(&mut self, line: String) {
        if let Some(job) = &mut self.state.lkm {
            job.log.push(line);
            // The page shows the newest lines; an unbounded log would hold
            // what nothing can show.
            let over = job.log.len().saturating_sub(200);
            if over > 0 {
                job.log.drain(..over);
            }
        }
    }

    /// What the work is doing now.
    pub fn lkm_stage(&mut self, stage: LkmStage) {
        if let Some(job) = &mut self.state.lkm {
            job.stage = stage;
        }
    }

    /// How it ended: the image kept, or why it did not.
    pub fn lkm_ended(&mut self, end: Result<String, String>) {
        if let Some(job) = &mut self.state.lkm {
            job.end = Some(end);
        }
    }
}
