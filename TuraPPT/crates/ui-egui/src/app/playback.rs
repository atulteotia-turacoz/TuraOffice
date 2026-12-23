use super::{AnimPreview, SlideApp, Value, ViewMode, json, media, preview, show};
use craft::ui::runtime::{frame, windows::WindowHost};
use craft::web_host::link::LinkState;

/// The longest a hidden show waits between logic passes, in seconds: a hidden event loop has no
/// draw to piggyback on, so a delayed repaint is the only thing that keeps its clock ticking.
const HIDDEN_WAKE_CAP_SECS: f64 = 0.1;

/// Whether a second display can take Presenter View. Like PowerPoint, one display shows only
/// the slides: the presenter window would open on the same screen, and whichever of the two
/// windows ends up behind the other stalls the show (the compositor stops pacing a hidden
/// window). Hosts that can't count displays keep Presenter View.
pub(crate) fn second_display(ctx: &egui::Context) -> bool {
    let n = WindowHost::of(ctx).monitors().len();
    n == 0 || n >= 2
}

impl SlideApp {
    /// First slide Play from Start should open: the custom show or range, skipping hidden slides.
    pub fn show_start_index(&self) -> usize {
        self.session.active().and_then(|d| turappt_anim::show_order(&d.doc).first().copied()).unwrap_or(0)
    }

    /// The slide `show.start {from}` names: `Ok(None)` when absent, `Err` when it is not a slide of
    /// the open deck (negative, non-integer, past the end), so a bad index never plays slide 0 or
    /// opens on the end screen. Hidden slides are allowed, as in "from current slide".
    pub(crate) fn show_from(&self, p: &Value) -> Result<Option<usize>, String> {
        let from = match p.get("from") {
            None | Some(Value::Null) => return Ok(None),
            Some(v) => v.as_u64().and_then(|v| usize::try_from(v).ok()).ok_or_else(|| format!("`from` is not a valid index: {v}"))?,
        };
        let count = self.session.active().map_or(0, |d| d.doc.slides.len());
        if from >= count {
            return Err(format!("no slide {from}"));
        }
        Ok(Some(from))
    }

    /// Leave animation preview, stop editor-owned media, and create a show at the requested slide
    /// with the current reading/presenter configuration; an out-of-range slide starts an ended show.
    pub fn start_show(&mut self, from: usize, reading: bool) {
        self.start_show_with(from, reading, if self.ui.presenter_view { show::PresenterStart::Setting } else { show::PresenterStart::Off });
    }

    /// Play custom show `name` from its first slide. Set Up Slide Show is left as it was.
    pub fn start_custom_show(&mut self, name: &str, reading: bool) {
        let state = self.session.active().and_then(|d| turappt_anim::ShowState::play_custom(&d.doc, name));
        let Some(state) = state else { return };
        let from = state.slide;
        self.start_show(from, reading);
        if let Some(show) = self.show.as_mut() {
            show.state = state;
        }
    }

    /// The current slide's animations are playing on the editor canvas.
    pub fn anim_preview_active(&self) -> bool {
        self.anim_preview.is_some()
    }

    /// `(slide, seconds played, sequence length)` while a preview is running.
    pub fn anim_preview_report(&self) -> Option<(usize, f64, f64)> {
        self.anim_preview.as_ref().map(|p| (p.slide, p.elapsed, p.timeline.total_duration()))
    }

    pub fn stop_anim_preview(&mut self) {
        self.anim_preview = None;
    }

    /// Timeline and playhead for this frame's canvas raster. `None` when the editor should draw the slide at rest.
    pub fn anim_preview_draw(&self) -> Option<(turappt_anim::Timeline, f64)> {
        self.anim_preview.as_ref().map(|p| (p.timeline.clone(), p.elapsed))
    }

    /// Advance the preview clock. Stops when the slide changes, the slide is edited, or the sequence
    /// (plus a short hold) has finished.
    pub fn tick_anim_preview(&mut self, now: f64) -> bool {
        let Some(p) = self.anim_preview.as_ref() else { return false };
        let (uid, slide, ptr) = (p.uid, p.slide, p.slide_ptr);
        let alive = self.show.is_none()
            && self.session.active().is_some_and(|d| {
                d.uid == uid
                    && d.selection.target == turappt_engine::Target::Slides
                    && d.selection.slide == slide
                    && d.doc.slides.get(slide).is_some_and(|s| std::sync::Arc::as_ptr(s) as usize == ptr)
            });
        if !alive {
            self.anim_preview = None;
            return false;
        }
        let Some(p) = self.anim_preview.as_mut() else { return false };
        if let Some(t) = p.held {
            p.elapsed = t;
            return true;
        }
        let now = if now.is_finite() { now } else { p.started.unwrap_or(0.0) };
        let start = *p.started.get_or_insert(now);
        let elapsed = p.from + (now - start).max(0.0);
        let end = p.until.unwrap_or(f64::INFINITY).min(p.timeline.total_duration());
        if !elapsed.is_finite() || elapsed > end + preview::HOLD_SECS {
            self.anim_preview = None;
            return false;
        }
        p.elapsed = elapsed;
        true
    }

    /// Play the current slide's animations on the canvas, from effect `from` (index into the slide's
    /// animations) or from the start.
    pub(super) fn start_anim_preview(&mut self, from: Option<usize>) -> Result<Value, String> {
        let (uid, slide, ptr, timeline) = {
            let Some(d) = self.session.active() else {
                return Err("no presentation is open".into());
            };
            if d.selection.target != turappt_engine::Target::Slides {
                return Err("animation preview plays the current slide".into());
            }
            let slide = d.selection.slide;
            let Some(slide_arc) = d.doc.slides.get(slide) else {
                return Err("no slide to preview".into());
            };
            let ptr = std::sync::Arc::as_ptr(slide_arc) as usize;
            let timeline = turappt_anim::ShowState::timeline(&d.doc, slide);
            (d.uid, slide, ptr, timeline)
        };
        if timeline.is_empty() {
            self.anim_preview = None;
            self.set_status("This slide has no animations");
            return Ok(json!({"playing": false}));
        }
        let from_secs = match from {
            Some(i) => timeline.start_of(i).ok_or_else(|| format!("no effect {i} in this slide's click sequence"))?,
            None => 0.0,
        };
        if matches!(self.ui.view, ViewMode::Sorter | ViewMode::NotesPage) {
            self.ui.view = ViewMode::Normal;
        }
        self.close_backstage();
        let duration = timeline.total_duration();
        self.anim_preview =
            Some(AnimPreview { held: None, until: None, uid, slide, slide_ptr: ptr, started: None, from: from_secs, elapsed: from_secs, timeline });
        self.set_status("Previewing animations");
        Ok(json!({"playing": true, "slide": slide, "duration": duration, "from": from_secs}))
    }

    /// Keep a hidden show playing from logic alone. `run_logic` does not refresh
    /// `InputState::time`, so the show anchors its last visible time to this monotonic instant
    /// and advances from there. A forced hidden paint draws the current state but does not
    /// advance it a second time, and no paused-show product policy is invented.
    pub(crate) fn tick_hidden_show(&mut self, ctx: &egui::Context, now: web_time::Instant) {
        let visible = WindowHost::of(ctx).visible();
        let Some(doc) = self.session.active().map(|d| d.doc.clone()) else { return };
        let Some(show) = self.show.as_mut() else { return };
        if show.presenter_grid && self.services.presenter.as_ref().is_some_and(|host| !matches!(host.state(), LinkState::Open | LinkState::Opening)) {
            // A web popup closed with its grid open must not hold auto-advance while this tab is hidden (#1866).
            show.presenter_grid = false;
        }
        if visible {
            // A visible logic-only pass (`run_logic`) carries the last full frame's input time.
            // Anchoring that stale time to `now` would move the hidden clock backwards if the
            // window hides before the next full pass. The show page body calls
            // `observe_visible_frame` on every visible full pass with the current pass time.
            return;
        }
        if !show.hidden_started() {
            return;
        }
        let input_time = frame::clock(ctx);
        let show_time = show.hidden_logic_time(input_time, now);
        let keep = show.advance_hidden(&doc, show_time);
        if !keep {
            self.show = None;
            return;
        }
        if let Some(deadline) = show.next_wake(&doc, show_time) {
            // A delayed repaint keeps the logic clock ticking; with no paint request pending
            // eframe services it as a logic-only pass, not a visible frame.
            frame::request_repaint_after(ctx, (deadline - show_time).clamp(0.0, HIDDEN_WAKE_CAP_SECS));
        }
    }
}

impl crate::SlideApp {
    /// AutoPreview: plays effects `anims` (indices into the current slide's animations) on the
    /// canvas, from the first of them to the end of the last, as PowerPoint does when an effect is
    /// applied. Does nothing when AutoPreview is off or none of them is on the click sequence.
    pub(crate) fn auto_preview_effects(&mut self, anims: &[usize]) {
        if !self.ui.auto_preview || anims.is_empty() || self.show.is_some() {
            return;
        }
        let Some(d) = self.session.active() else { return };
        if d.selection.target != turappt_engine::Target::Slides {
            return;
        }
        let timeline = turappt_anim::ShowState::timeline(&d.doc, d.selection.slide);
        let Some((first, from)) = anims.iter().filter_map(|&i| timeline.start_of(i).map(|t| (i, t))).min_by(|a, b| a.1.total_cmp(&b.1)) else {
            return;
        };
        let until = effects_end(&timeline, anims);
        if self.start_anim_preview(Some(first)).is_ok()
            && let Some(p) = self.anim_preview.as_mut()
        {
            p.until = until.filter(|end| *end >= from);
        }
    }

    /// AutoPreview of the current slide's transition.
    pub(crate) fn auto_preview_transition(&mut self, now: f64) {
        if !self.ui.auto_preview || self.show.is_some() {
            return;
        }
        let Some(to) = self.session.active().filter(|d| d.selection.target == turappt_engine::Target::Slides).map(|d| d.selection.slide) else {
            return;
        };
        self.start_show(to, true);
        if let (Some(show), Some(doc)) = (self.show.as_mut(), self.session.active()) {
            show.start_transition_preview(&doc.doc, now);
        }
    }

    /// Holds animation preview at a requested time; `None` resumes from the playhead.
    pub fn hold_anim_preview(&mut self, time: Option<f64>) -> Result<Value, String> {
        if time.is_some() && self.anim_preview.is_none() {
            self.start_anim_preview(None)?;
        }
        let Some(p) = self.anim_preview.as_mut() else { return Ok(json!({"held": false})) };
        if let Some(t) = time {
            let t = t.clamp(0.0, p.timeline.total_duration());
            p.held = Some(t);
            p.elapsed = t;
        } else {
            p.from = p.elapsed;
            p.started = None;
            p.held = None;
        }
        Ok(json!({"held": p.held.is_some(), "time": p.elapsed}))
    }
}

impl crate::SlideApp {
    /// Moves the show's main window to its display before it fills it, carries out Swap Displays, and puts the window
    /// back once the show has ended. Returns whether the show stays out of full screen this pass.
    pub(crate) fn place_show_windows(&mut self, ctx: &egui::Context) -> bool {
        let remote = self.services.presenter.is_some();
        let doc = self.session.active().map(|d| d.doc.clone());
        let (Some(show), Some(doc)) = (self.show.as_mut(), doc) else {
            show::screens::restore_main(ctx, &mut self.show_restore);
            return false;
        };
        let fills = show.page_kind(&doc, remote) == craft::ui::shell::PageKind::Presentation;
        let presenter = if show.hidden_started() {
            show.presenter
        } else {
            !show.reading
                && match show.presenter_start {
                    show::PresenterStart::Off => false,
                    show::PresenterStart::Forced => true,
                    show::PresenterStart::Setting => second_display(ctx),
                }
        };
        show::screens::place_audience(ctx, &mut show.placement, &mut self.show_restore, &self.ui.show_monitor, presenter, fills)
    }

    /// Starts a show with an explicit presenter mode.
    pub(crate) fn start_show_with(&mut self, from: usize, reading: bool, presenter: crate::show::PresenterStart) {
        self.anim_preview = None;
        self.media.stop_owned(media::Owner::Editor);
        if let Some(d) = self.session.active() {
            self.show_instance = self.show_instance.wrapping_add(1).max(1);
            let mut show = show::Show::new(&d.doc, from, reading, false);
            show.presenter_start = if presenter == show::PresenterStart::Setting && reading { show::PresenterStart::Off } else { presenter };
            show.instance = self.show_instance;
            show.keep_cursor = self.ui.show_keep_cursor;
            self.show = Some(show);
        }
    }
}

/// Where the last of effects `anims` ends on the play-everything clock.
fn effects_end(timeline: &turappt_anim::Timeline, anims: &[usize]) -> Option<f64> {
    timeline
        .effects()
        .iter()
        .filter(|e| anims.contains(&e.anim) && e.sequence == turappt_anim::Sequence::Main)
        .map(|e| (0..e.step).map(|k| timeline.step_duration(k)).sum::<f64>() + e.start + e.span)
        .max_by(f64::total_cmp)
}
