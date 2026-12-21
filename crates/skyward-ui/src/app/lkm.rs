//! What the runtime tells the module page and the kernel module page.

use super::*;

impl App {
    /// The modules the data partition holds, or why they could not be read.
    pub fn set_modules(&mut self, rows: Result<Vec<ModuleRow>, String>) {
        if self.state.modules.as_ref() != Some(&rows) {
            self.state.modules = Some(rows);
            self.refresh();
        }
    }

    /// The KMI the running kernel is, or why it could not be read.
    pub fn set_lkm_kmi(&mut self, kmi: Result<String, String>) {
        if self.state.lkm_kmi.as_ref() != Some(&kmi) {
            self.state.lkm_kmi = Some(kmi);
            self.refresh();
        }
    }

    /// Patching has begun with `provider`.
    pub fn lkm_started(&mut self, provider: &str, slot: &str, partition: &str) {
        let mut log = Vec::new();
        log.push(format!("{provider}: {partition}{slot}"));
        self.state.lkm = Some(LkmJob { provider: provider.into(), log, stage: LkmStage::Asking, end: None });
        self.refresh();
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
            self.refresh();
        }
    }

    /// What the work is doing now.
    pub fn lkm_stage(&mut self, stage: LkmStage) {
        if let Some(job) = &mut self.state.lkm
            && job.stage != stage
        {
            job.stage = stage;
            self.refresh();
        }
    }

    /// How it ended: the image kept, or why it did not.
    pub fn lkm_ended(&mut self, end: Result<String, String>) {
        if let Some(job) = &mut self.state.lkm {
            job.end = Some(end);
            self.refresh();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::testing::*;

    fn module(id: &str, disabled: bool) -> ModuleRow {
        ModuleRow { id: id.into(), name: id.into(), version: String::new(), author: String::new(), description: String::new(), disabled, removing: false }
    }

    fn lkm_page() -> App {
        let mut app = App::new(Screen::Lkm, W, H, PPD);
        app.state.lkm_kmi = Some(Ok("android16-6.12".into()));
        app
    }

    #[test]
    fn a_module_switch_moves_at_once_and_the_mark_follows() {
        let (f, i) = (fonts(), info());
        let mut app = App::new(Screen::Modules, W, H, PPD);
        app.state.data = Data::Open;
        app.state.modules = Some(Ok(vec![module("busybox", false), module("lsposed", true)]));
        let _ = app.frame(&f, &i);
        app.take_dirty();
        let fx = tap(&mut app, &f, &i, Action::ModuleDisabled(0));
        assert_eq!(fx, vec![Effect::SetModuleDisabled { id: "busybox".into(), disabled: true }]);
        assert!(app.take_dirty(), "the switch is drawn again before the runtime answers");
        let rows = app.state.modules.as_ref().unwrap().as_ref().unwrap();
        assert!(rows[0].disabled, "the switch moved with the touch");
        assert!(rows[1].disabled, "and only the one touched");
        // The runtime answers with what the list holds now: no other
        // change is drawn again.
        app.set_modules(Ok(vec![module("busybox", true), module("lsposed", true)]));
        assert!(!app.take_dirty());
        // A mark that could not be made is put back by the list read again.
        app.set_modules(Ok(vec![module("busybox", false), module("lsposed", true)]));
        assert!(!app.state.modules.as_ref().unwrap().as_ref().unwrap()[0].disabled);
        assert!(app.take_dirty(), "the switch went back");
    }

    #[test]
    fn a_choices_row_opens_a_list_and_the_choice_closes_it() {
        let (f, i) = (fonts(), info());
        let mut app = lkm_page();
        assert!(app.frame(&f, &i).hits.iter().any(|h| h.action == Action::ChooseLkm(LkmChoice::Slot)));
        let fx = tap(&mut app, &f, &i, Action::ChooseLkm(LkmChoice::Slot));
        assert!(fx.is_empty());
        assert_eq!(app.state.lkm_choosing, Some(LkmChoice::Slot));
        let fr = app.frame(&f, &i);
        assert!(fr.hits.iter().any(|h| h.action == Action::PickLkmChoice(0)));
        assert!(fr.hits.iter().any(|h| h.action == Action::PickLkmChoice(1)));
        assert!(fr.hits.iter().all(|h| !matches!(h.action, Action::ChooseLkm(_))), "only the list answers while it is open");
        assert!(fr.hits.iter().any(|h| h.action == Action::CloseLkmChoices));
        let fx = tap(&mut app, &f, &i, Action::PickLkmChoice(1));
        assert!(fx.is_empty());
        assert_eq!((app.state.lkm_slot, app.state.lkm_choosing), (1, None));
        // The next opening shows the choice just taken.
        tap(&mut app, &f, &i, Action::ChooseLkm(LkmChoice::Slot));
        assert_eq!(app.state.lkm_choosing, Some(LkmChoice::Slot));
        assert_eq!(app.state.lkm_slot, 1);
    }

    #[test]
    fn a_touch_off_the_list_closes_it_and_leaves_the_choice_as_it_was() {
        let (f, i) = (fonts(), info());
        let mut app = lkm_page();
        tap(&mut app, &f, &i, Action::ChooseLkm(LkmChoice::Channel));
        assert_eq!(app.state.lkm_choosing, Some(LkmChoice::Channel));
        // A finger on the page left of the list, off every choice of it.
        let _ = app.frame(&f, &i);
        let fx = app.touch(Touch::Down(0, 500.0, 300.0), &f, 0);
        let fx = [fx, app.touch(Touch::Up(0), &f, 0)].concat();
        assert!(fx.is_empty());
        assert_eq!((app.state.lkm_channel, app.state.lkm_choosing), (0, None));
        // Going back closes the list first, and the page stays. The page
        // is opened over another one, so there is one to go back to.
        let mut app = App::new(Screen::Advanced, W, H, PPD);
        app.state.lkm_kmi = Some(Ok("android16-6.12".into()));
        app.open(Screen::Lkm);
        tap(&mut app, &f, &i, Action::ChooseLkm(LkmChoice::Channel));
        app.act(Action::Back, 0);
        assert_eq!((app.screen(), app.state.lkm_choosing), (Screen::Lkm, None));
        app.act(Action::Back, 0);
        assert_eq!(app.screen(), Screen::Advanced);
    }

    #[test]
    fn the_slider_starts_the_patch_and_is_gone_while_it_runs() {
        let (f, i) = (fonts(), info());
        let mut app = lkm_page();
        assert!(!app.frame(&f, &i).hits.iter().any(|h| h.action == Action::Confirm(Confirm::PatchLkm)), "nothing to patch until a provider is picked");
        app.state.lkm_pick = Some(1);
        app.state.lkm_slot = 1;
        app.state.lkm_partition = 1;
        app.state.lkm_channel = 1;
        app.refresh();
        assert_eq!(
            swipe(&mut app, &f, &i, Confirm::PatchLkm),
            vec![Effect::PatchLkm { provider: "SukiSU".into(), slot: "_b".into(), partition: "boot".into(), channel: 1 }]
        );
        assert_eq!(app.state.confirm, 0.0, "the knob springs back");
        app.lkm_started("SukiSU", "_b", "boot");
        assert!(!app.frame(&f, &i).hits.iter().any(|h| h.action == Action::Confirm(Confirm::PatchLkm)), "no second start while it runs");
        assert!(app.confirmed(Confirm::PatchLkm, 0).is_empty());
        app.lkm_ended(Err("boom".into()));
        assert!(app.frame(&f, &i).hits.iter().any(|h| h.action == Action::Confirm(Confirm::PatchLkm)), "the slider is back once it has ended");
    }

    #[test]
    fn the_page_is_drawn_again_when_the_work_tells_how_it_goes() {
        let (f, i) = (fonts(), info());
        let mut app = lkm_page();
        let _ = app.frame(&f, &i);
        app.take_dirty();
        app.lkm_started("KernelSU", "_a", "init_boot");
        assert!(app.take_dirty());
        let _ = app.frame(&f, &i);
        app.take_dirty();
        app.lkm_stage(LkmStage::Patching);
        assert!(app.take_dirty());
        let _ = app.frame(&f, &i);
        app.take_dirty();
        app.lkm_log("a line".into());
        assert!(app.take_dirty());
        let _ = app.frame(&f, &i);
        app.take_dirty();
        app.lkm_ended(Ok("/data/media/0/skyward/lkm".into()));
        assert!(app.take_dirty());
    }
}
