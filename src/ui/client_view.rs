use egui::{Align, Color32, CornerRadius, Layout, RichText, Sense, Stroke, Ui, Vec2};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::domain::config::{load_ui_settings, save_ui_settings};
use crate::domain::scoring::LANES;
use crate::engine::controller::Controller;
use crate::engine::views::{AllySlotView, ClientScreen, EnemySlotView, OddsView, PicksView};

use crate::images::ImageCache;
use crate::ui::bans_view::render_bans;
use crate::ui::build_view::{BuildUiState, render_build};
use crate::ui::explore_view::{ExploreUiState, render_explore};
use crate::ui::pro_tab::{ProTabState, render_pro_tab};
use crate::ui::probuilds_view::{pro_switch, render_probuilds};
use crate::ui::picks_view::{PicksUiState, render_best_picks, render_blind_picks, render_comp_chips};
use crate::ui::review_view::{IdleView, ReviewUiState, idle_toggle, render_review};
use crate::ui::theme::{ACCENT, AD, ALLY, ALLY_TEXT, AP, BG, BG2, CORAL, DIM, ENEMY, ENEMY_TEXT, LINE2, MUTED, NEG, PANEL, POS, RAISED, TEXT, fmt_signed, short_lane, strong};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DraftTab {
    Bans,
    Picks,
    Build,
    /// Pro games on the champion you hover or locked; never the auto tab.
    Pro,
    /// Idle views, reachable during the draft but never the auto tab.
    Explore,
    Review,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickMode {
    Blind,
    Best,
}

pub struct ClientUiState {
    pub chosen_tab: Option<DraftTab>,
    pub last_auto: Option<DraftTab>,
    pub chosen_mode: Option<PickMode>,
    pub lane_picker_enemy: Option<i32>,
    pub copied_until: Option<Instant>,
    pub last_auto_copied_url: Option<String>,
    pub picks: PicksUiState,
    pub build: BuildUiState,
    /// The Build tab shows the pro games instead of the usual build.
    pub build_pro: bool,
    pub explore: ExploreUiState,
    pub idle_view: IdleView,
    pub review: ReviewUiState,
    pub pro_tab: ProTabState,
}

impl Default for ClientUiState {
    fn default() -> Self {
        Self {
            chosen_tab: None,
            last_auto: None,
            chosen_mode: None,
            lane_picker_enemy: None,
            copied_until: None,
            last_auto_copied_url: None,
            picks: {
                let ui_cfg = load_ui_settings();
                PicksUiState::new(ui_cfg.detailed_rows, ui_cfg.include_stats, ui_cfg.include_comp)
            },
            build: BuildUiState::default(),
            build_pro: false,
            explore: ExploreUiState::default(),
            idle_view: IdleView::default(),
            review: ReviewUiState::default(),
            pro_tab: ProTabState::default(),
        }
    }
}

#[derive(Clone, Copy)]
struct TabFlags {
    bans: bool,
    picks: bool,
    blind: bool,
    build: bool,
    pro: bool,
    explore: bool,
}

// Returns (auto tab, active tab, pick mode); resets stale choices in `st`.
fn resolve_tabs(st: &mut ClientUiState, f: TabFlags) -> (Option<DraftTab>, Option<DraftTab>, PickMode) {
    let auto_tab = if f.build {
        Some(DraftTab::Build)
    } else if f.bans {
        Some(DraftTab::Bans)
    } else if f.picks {
        Some(DraftTab::Picks)
    } else {
        None
    };
    if auto_tab != st.last_auto {
        st.last_auto = auto_tab;
        st.chosen_tab = None;
    }
    if let Some(ch) = st.chosen_tab {
        let valid = match ch {
            DraftTab::Bans => f.bans,
            DraftTab::Picks => f.picks,
            DraftTab::Build => f.build,
            DraftTab::Pro => f.pro,
            DraftTab::Explore | DraftTab::Review => f.explore,
        };
        if !valid {
            st.chosen_tab = None;
        }
    }
    if !f.picks {
        st.chosen_mode = None;
    }
    let mode = match st.chosen_mode {
        Some(PickMode::Blind) if f.blind => PickMode::Blind,
        Some(PickMode::Best) => PickMode::Best,
        _ if f.blind => PickMode::Blind,
        _ => PickMode::Best,
    };
    (auto_tab, st.chosen_tab.or(auto_tab), mode)
}

fn cap_first(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        None => String::new(),
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
    }
}

pub fn render_client(
    ui: &mut Ui,
    s: &ClientScreen,
    st: &mut ClientUiState,
    ctl: &Arc<Controller>,
    imgs: &mut ImageCache,
    open_settings: &mut bool,
) {
    // 1. Title bar
    egui::Frame::new()
        .fill(BG)
        .inner_margin(egui::Margin::symmetric(14, 7))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(strong("DRAFTLY").size(12.5).color(ACCENT));
                let mut parts = Vec::new();
                if !s.header.role.is_empty() && !(s.explore && s.picks.is_none()) {
                    parts.push(cap_first(&s.header.role));
                }
                if !s.header.tier.is_empty() {
                    parts.push(s.header.tier.clone());
                }
                parts.push(s.header.window.clone());
                ui.label(RichText::new(parts.join(" · ")).size(11.5).color(MUTED));

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add(egui::Button::new(RichText::new("⚙").size(14.0).color(MUTED)).frame(false))
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text("Settings")
                        .clicked()
                    {
                        *open_settings = true;
                    }
                    ui.label(RichText::new("hide").size(10.5).color(DIM));
                    egui::Frame::new()
                        .stroke(Stroke::new(1.0, LINE2))
                        .corner_radius(CornerRadius::same(3))
                        .inner_margin(egui::Margin::symmetric(4, 1))
                        .show(ui, |ui| {
                            ui.label(RichText::new(crate::domain::hotkey::current().to_string()).size(10.0).strong().color(MUTED));
                        });

                    if s.explore && !s.message.is_empty() && s.picks.is_none() {
                        ui.add_space(6.0);
                        let txt = if s.detail.is_empty() {
                            s.message.clone()
                        } else {
                            format!("{} · {}", s.message, s.detail)
                        };
                        ui.label(RichText::new(txt).size(11.0).color(MUTED));
                        let dot_col = if s.status == "error" { NEG } else { ACCENT };
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(7.0), Sense::hover());
                        ui.painter().circle_filled(r.center(), 3.5, dot_col);
                    } else if !s.updated_hms.is_empty() && s.picks.is_some() {
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(format!("lolalytics · updated {}", s.updated_hms))
                                .size(10.5)
                                .color(MUTED),
                        );
                    }

                    if let Some(url) = &s.live_url {
                        if s.auto_copy_live_url
                            && st.last_auto_copied_url.as_deref() != Some(url.as_str())
                        {
                            ui.ctx().copy_text(url.clone());
                            st.last_auto_copied_url = Some(url.clone());
                            st.copied_until = Some(Instant::now() + Duration::from_secs(2));
                        }
                        let copied = st.copied_until.is_some_and(|t| Instant::now() < t);
                        if copied {
                            ui.ctx().request_repaint_after(Duration::from_millis(250));
                        }
                        ui.add_space(6.0);
                        let (label, txt_col, border_col) = if copied {
                            ("Copied!", POS, POS)
                        } else {
                            ("Copy Live Link", ACCENT, ACCENT)
                        };
                        let btn = egui::Button::new(
                            RichText::new(label).size(10.5).strong().color(txt_col),
                        )
                        .fill(RAISED)
                        .stroke(Stroke::new(1.0, border_col))
                        .corner_radius(CornerRadius::same(10));
                        if ui
                            .add(btn)
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(url)
                            .clicked()
                        {
                            ui.ctx().copy_text(url.clone());
                            st.copied_until = Some(Instant::now() + Duration::from_secs(2));
                        }
                    } else {
                        st.copied_until = None;
                        st.last_auto_copied_url = None;
                    }
                });
            });
        });
    ui.separator();

    // 2. Draft bar (when in champ select with picks)
    if let Some(p) = &s.picks {
        render_draft_bar(ui, p, &s.header.role, st, ctl, imgs);
        ui.separator();
    }

    // 3. Step tabs row
    let has_bans = s.bans.is_some();
    let has_blind = s
        .picks
        .as_ref()
        .is_some_and(|p| !p.blind.is_empty() && p.locked.is_none());
    let has_picks = s.picks.is_some();
    let has_build = s.build.is_some();

    let (auto_tab, active_tab, pick_mode) = resolve_tabs(
        st,
        TabFlags { bans: has_bans, picks: has_picks, blind: has_blind, build: has_build, pro: s.pro.is_some(), explore: s.explore },
    );

    if auto_tab.is_some() {
        egui::Frame::new()
            .fill(BG)
            .inner_margin(egui::Margin::symmetric(14, 5))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let has_idle = s.explore;
                    let tabs = [
                        (DraftTab::Bans, "Bans", has_bans),
                        (DraftTab::Picks, "Picks", has_picks),
                        (
                            DraftTab::Build,
                            if has_build { "Build" } else { "Build · after lock-in" },
                            has_build,
                        ),
                        (
                            DraftTab::Pro,
                            if s.pro.is_some() { "Pro builds" } else { "Pro builds · pick a champion" },
                            s.pro.is_some(),
                        ),
                        (DraftTab::Explore, "Explore", has_idle),
                        (DraftTab::Review, "Review", has_idle),
                    ];
                    for (tab, lbl, enabled) in tabs {
                        if matches!(tab, DraftTab::Explore | DraftTab::Review) && !enabled {
                            continue;
                        }
                        if tab == DraftTab::Explore {
                            ui.label(RichText::new("|").size(12.0).color(DIM));
                            ui.add_space(10.0);
                        }
                        let active = active_tab == Some(tab);
                        let is_auto = auto_tab == Some(tab);
                        ui.add_enabled_ui(enabled, |ui| {
                            let resp = ui.horizontal(|ui| {
                                ui.add(
                                    egui::Label::new(
                                        strong(lbl)
                                            .size(12.0)
                                            .strong()
                                            .color(if active { TEXT } else if enabled { MUTED } else { DIM }),
                                    )
                                    .selectable(false),
                                );
                                // Reserved on every tab so widths stay put when the auto tab moves.
                                let (dot, _) = ui.allocate_exact_size(Vec2::splat(6.0), Sense::hover());
                                if is_auto {
                                    ui.painter().circle_filled(dot.center(), 3.0, CORAL);
                                }
                            })
                            .response
                            .interact(Sense::click())
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                            let resp = if is_auto { resp.on_hover_text("The draft is at this step") } else { resp };
                            if active {
                                let y = resp.rect.bottom() + 4.0;
                                ui.painter().line_segment(
                                    [egui::pos2(resp.rect.left(), y), egui::pos2(resp.rect.right(), y)],
                                    Stroke::new(2.0, ACCENT),
                                );
                            }
                            if resp.clicked() && enabled {
                                st.chosen_tab = if is_auto { None } else { Some(tab) };
                                if tab == DraftTab::Review {
                                    st.review.activate(ctl, ui.ctx());
                                }
                            }
                        });
                        ui.add_space(10.0);
                    }

                    if let Some(p) = &s.picks {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            for b in p.bans.iter().rev() {
                                imgs.paint_icon(ui, &b.name, &b.icon, Vec2::splat(22.0), 4.0, Color32::from_rgba_unmultiplied(255, 255, 255, 170))
                                    .on_hover_text(format!("Banned: {}", b.name));
                            }
                            if !p.bans.is_empty() {
                                ui.label(RichText::new("Bans").size(10.5).color(MUTED));
                            }
                            if let Some(ad) = p.enemy_ad_pct {
                                ui.add_space(12.0);
                                let ap = 100 - ad;
                                ui.label(RichText::new(format!("{ap}% AP")).size(10.5).strong().color(AP));
                                ui.label(RichText::new("·").size(10.5).color(DIM));
                                ui.label(RichText::new(format!("{ad}% AD")).size(10.5).strong().color(AD));
                                let (bar_r, resp) = ui.allocate_exact_size(Vec2::new(72.0, 5.0), Sense::hover());
                                let w_ad = bar_r.width() * (ad as f32 / 100.0);
                                ui.painter().rect_filled(
                                    egui::Rect::from_min_size(bar_r.min, Vec2::new(w_ad, bar_r.height())),
                                    CornerRadius::same(2),
                                    AD,
                                );
                                ui.painter().rect_filled(
                                    egui::Rect::from_min_size(
                                        egui::pos2(bar_r.left() + w_ad, bar_r.top()),
                                        Vec2::new(bar_r.width() - w_ad, bar_r.height()),
                                    ),
                                    CornerRadius::same(2),
                                    AP,
                                );
                                resp.on_hover_text(format!("Enemy damage estimate: {ad}% AD / {ap}% AP"));
                                ui.label(RichText::new("Their damage").size(10.5).color(MUTED));
                            }
                        });
                    }
                });
            });
        ui.separator();
    }

    // 4. Main content area
    egui::Frame::new()
        .fill(BG)
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            let content_h = ui.available_height().max(160.0);
            ui.allocate_ui(Vec2::new(ui.available_width(), content_h), |ui| {
                if !s.message.is_empty() && !s.explore && active_tab.is_none() {
                    ui.centered_and_justified(|ui| {
                        ui.vertical_centered(|ui| {
                            let col = if s.status == "error" { NEG } else { TEXT };
                            ui.label(RichText::new(&s.message).size(14.0).color(col));
                            if !s.detail.is_empty() {
                                ui.label(RichText::new(&s.detail).size(11.5).color(MUTED));
                            }
                        });
                    });
                } else if let Some(tab) = active_tab {
                    match tab {
                        DraftTab::Bans => {
                            if let Some(b) = &s.bans {
                                render_bans(ui, b, imgs);
                            }
                        }
                        DraftTab::Picks => {
                            if let Some(p) = &s.picks {
                                render_picks_controls(ui, has_blind, pick_mode, st);
                                ui.add_space(4.0);
                                match pick_mode {
                                    PickMode::Blind => render_blind_picks(ui, p, &mut st.picks, imgs),
                                    PickMode::Best => render_best_picks(ui, p, &mut st.picks, imgs),
                                }
                            }
                        }
                        DraftTab::Build => {
                            if let Some(b) = &s.build {
                                if let Some(t) = &s.pro {
                                    pro_switch(ui, &mut st.build_pro, "Build");
                                    ui.add_space(4.0);
                                    if st.build_pro {
                                        render_probuilds(ui, &ctl.probuilds, t, imgs);
                                    } else {
                                        render_build(ui, b, &mut st.build, imgs);
                                    }
                                } else {
                                    st.build_pro = false;
                                    render_build(ui, b, &mut st.build, imgs);
                                }
                            }
                        }
                        DraftTab::Pro => {
                            if let Some(t) = &s.pro {
                                render_probuilds(ui, &ctl.probuilds, t, imgs);
                            }
                        }
                        DraftTab::Explore => render_explore(ui, ctl, &s.header.tier_id, &mut st.explore, imgs),
                        DraftTab::Review => render_review(ui, ctl, &mut st.review, imgs),
                    }
                } else if s.explore {
                    ui.horizontal(|ui| {
                        if idle_toggle(ui, &mut st.idle_view) && st.idle_view == IdleView::Review {
                            st.review.activate(ctl, ui.ctx());
                        }
                        if st.idle_view == IdleView::Review && st.review.backfilling && st.review.list.is_some() {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    RichText::new("Rebuilding older drafts from saved snapshots...")
                                        .size(11.0)
                                        .color(MUTED),
                                );
                            });
                        }
                    });
                    ui.add_space(6.0);
                    match st.idle_view {
                        IdleView::Blind => render_explore(ui, ctl, &s.header.tier_id, &mut st.explore, imgs),
                        IdleView::Review => render_review(ui, ctl, &mut st.review, imgs),
                        IdleView::ProBuilds => render_pro_tab(ui, ctl, &mut st.pro_tab, imgs),
                    }
                }
            });
        });
}

fn render_picks_controls(ui: &mut Ui, has_blind: bool, mode: PickMode, st: &mut ClientUiState) {
    // Fixed height so nothing shifts when the segment toggle appears or disappears.
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::hover());
    let mut left = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(Layout::left_to_right(Align::Center)));
    if has_blind {
        left.spacing_mut().item_spacing.x = 2.0;
        for (m, label) in [(PickMode::Blind, "Blind-safe"), (PickMode::Best, "Best matchup")] {
            if left
                .selectable_label(mode == m, label)
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                st.chosen_mode = Some(m);
            }
        }
    }
    let mut right = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(Layout::right_to_left(Align::Center)));
    right.spacing_mut().item_spacing.x = 4.0;
    let on = st.picks.detailed_rows;
    if right
        .selectable_label(on, "Details")
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Show the full breakdown for each pick")
        .clicked()
    {
        st.picks.detailed_rows = !on;
        let v = st.picks.detailed_rows;
        save_ui_settings(|s| s.detailed_rows = v);
    }
    right.label(RichText::new("·").size(12.0).color(LINE2));
    let comp_on = st.picks.include_comp;
    let comp_tip = if comp_on {
        "Team comp traits are included in Score. Click to remove Comp from the formula."
    } else {
        "Comp is removed from Score. Click to add Comp back to the formula."
    };
    if right
        .selectable_label(comp_on, "Comp")
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(comp_tip)
        .clicked()
    {
        st.picks.toggle_comp();
        let (is, ic) = (st.picks.include_stats, st.picks.include_comp);
        save_ui_settings(|s| {
            s.include_stats = is;
            s.include_comp = ic;
        });
    }
    let stats_on = st.picks.include_stats;
    let stats_tip = if stats_on {
        "Empirical Stats (Base + Vs + With + Comfort) are included in Score. Click to remove Stats from the formula."
    } else {
        "Stats are removed from Score. Click to add Stats back to the formula."
    };
    if right
        .selectable_label(stats_on, "Stats")
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(stats_tip)
        .clicked()
    {
        st.picks.toggle_stats();
        let (is, ic) = (st.picks.include_stats, st.picks.include_comp);
        save_ui_settings(|s| {
            s.include_stats = is;
            s.include_comp = ic;
        });
    }
    right.label(RichText::new("Formula:").size(11.0).color(MUTED));
}

fn place_five<T: Clone>(items: &[T], lane_fn: impl Fn(&T) -> &str) -> [Option<T>; 5] {
    let mut out: [Option<T>; 5] = [None, None, None, None, None];
    let mut rest = Vec::new();
    let short_idx = |l: &str| match short_lane(l) {
        "TOP" => Some(0),
        "JG" => Some(1),
        "MID" => Some(2),
        "BOT" => Some(3),
        "SUP" => Some(4),
        _ => None,
    };
    for it in items {
        if let Some(i) = short_idx(lane_fn(it))
            && out[i].is_none()
        {
            out[i] = Some(it.clone());
        } else {
            rest.push(it.clone());
        }
    }
    for it in rest {
        if let Some(slot) = out.iter_mut().find(|s| s.is_none()) {
            *slot = Some(it);
        }
    }
    out
}

fn render_draft_bar(
    ui: &mut Ui,
    p: &PicksView,
    role: &str,
    st: &mut ClientUiState,
    ctl: &Arc<Controller>,
    imgs: &mut ImageCache,
) {
    let mut allies = p.allies.clone();
    if !allies.iter().any(|a| a.is_me) {
        allies.push(AllySlotView {
            champ: crate::engine::views::ChampRef {
                id: 0,
                name: String::new(),
                icon: String::new(),
            },
            lane: role.to_string(),
            tentative: false,
            is_me: true,
        });
    }
    let ally_slots = place_five(&allies, |a| &a.lane);
    let enemy_slots = place_five(&p.enemies, |e| &e.lane);

    if st.lane_picker_enemy.is_some_and(|id| !p.enemies.iter().any(|e| e.champ.id == id)) {
        st.lane_picker_enemy = None;
    }

    egui::Frame::new()
        .fill(BG2)
        .inner_margin(egui::Margin::symmetric(12, 6))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                // Allies
                for (i, slot) in ally_slots.iter().enumerate() {
                    paint_ally_slot(ui, slot.as_ref(), i, imgs);
                }

                // Odds center bar (enemies occupy ~255px on the right)
                let rem_w = (ui.available_width() - 260.0).max(160.0);
                ui.allocate_ui(Vec2::new(rem_w, 58.0), |ui| {
                    render_odds(ui, p.odds.as_ref(), &p.note);
                });

                // Enemies
                for (i, slot) in enemy_slots.iter().enumerate() {
                    if let Some(e) = slot {
                        let clicked = paint_enemy_slot(ui, Some(e), i, st.lane_picker_enemy == Some(e.champ.id), imgs);
                        if clicked {
                            st.lane_picker_enemy = if st.lane_picker_enemy == Some(e.champ.id) {
                                None
                            } else {
                                Some(e.champ.id)
                            };
                        }
                    } else {
                        paint_enemy_slot(ui, None, i, false, imgs);
                    }
                }
            });

            // Team composition identities and characteristic chips for both sides
            let has_ally_comp = !p.ally_comp.identities.is_empty() || !p.ally_comp.tags.is_empty();
            let has_enemy_comp = !p.enemy_comp.identities.is_empty() || !p.enemy_comp.tags.is_empty();
            if has_ally_comp || has_enemy_comp {
                ui.add_space(4.0);
                ui.columns(2, |cols| {
                    cols[0].horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 3.0);
                        ui.label(strong("Your comp").size(10.0).color(ALLY_TEXT));
                        if has_ally_comp {
                            render_comp_chips(ui, &p.ally_comp, 5);
                        } else {
                            ui.label(RichText::new("Waiting for picks…").size(10.0).color(DIM));
                        }
                    });
                    cols[1].horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 3.0);
                        ui.label(strong("Their comp").size(10.0).color(ENEMY_TEXT));
                        if has_enemy_comp {
                            render_comp_chips(ui, &p.enemy_comp, 5);
                        } else {
                            ui.label(RichText::new("Waiting for picks…").size(10.0).color(DIM));
                        }
                    });
                });
            }

            // Enemy lane picker inline drawer when an enemy is selected
            if let Some(eid) = st.lane_picker_enemy
                && let Some(e) = p.enemies.iter().find(|e| e.champ.id == eid)
            {
                ui.add_space(4.0);
                egui::Frame::new()
                    .fill(PANEL)
                    .stroke(Stroke::new(1.0, LINE2))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(egui::Margin::symmetric(10, 6))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&e.champ.name).size(11.5).strong().color(TEXT));
                            ui.label(
                                RichText::new(if e.manual {
                                    "· lane set by you"
                                } else {
                                    "· lane guessed from play rate"
                                })
                                .size(10.5)
                                .color(MUTED),
                            );
                            ui.add_space(12.0);
                            for &l in LANES {
                                let on = e.lane == l;
                                let r = e.rates.get(l).copied().unwrap_or(0);
                                let lbl = format!("{} ({r}%)", short_lane(l));
                                if ui.selectable_label(on, lbl).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                    st.lane_picker_enemy = None;
                                    let ctl_c = Arc::clone(ctl);
                                    let lane_s = l.to_string();
                                    tokio::spawn(async move {
                                        ctl_c.set_enemy_lane(eid, &lane_s).await;
                                    });
                                }
                            }
                            if ui.selectable_label(!e.manual, "AUTO").on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                st.lane_picker_enemy = None;
                                if e.manual {
                                    let ctl_c = Arc::clone(ctl);
                                    tokio::spawn(async move {
                                        ctl_c.set_enemy_lane(eid, "").await;
                                    });
                                }
                            }
                        });
                    });
            }
        });
}

fn paint_ally_slot(ui: &mut Ui, slot: Option<&AllySlotView>, idx: usize, imgs: &mut ImageCache) {
    let default_lanes = ["TOP", "JG", "MID", "BOT", "SUP"];
    ui.allocate_ui_with_layout(Vec2::new(42.0, 58.0), Layout::top_down(Align::Center), |ui| {
        if let Some(a) = slot {
            let border = if a.is_me { ACCENT } else { ALLY };
            let tint = if a.tentative {
                Color32::from_rgba_unmultiplied(255, 255, 255, 145)
            } else {
                Color32::WHITE
            };
            let (rect, resp) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::hover());
            ui.painter().rect_filled(rect, CornerRadius::same(6), RAISED);
            if !a.champ.icon.is_empty() {
                let mut sub = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink(2.0)));
                imgs.paint_icon(&mut sub, &a.champ.name, &a.champ.icon, Vec2::splat(40.0), 5.0, tint);
            } else if a.is_me {
                ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "YOU", egui::FontId::proportional(10.0), ACCENT);
            }
            ui.painter().rect_stroke(rect, CornerRadius::same(6), Stroke::new(1.5, border), egui::StrokeKind::Inside);
            let cap = if a.is_me && !a.champ.icon.is_empty() {
                "YOU".into()
            } else {
                format!("{}{}", short_lane(&a.lane), if a.tentative && !a.is_me { "?" } else { "" })
            };
            ui.label(RichText::new(cap).size(9.5).strong().color(if a.is_me { ACCENT } else { MUTED }));
            resp.on_hover_text(if a.champ.name.is_empty() {
                format!("You ({})", a.lane)
            } else {
                format!("{}{}", a.champ.name, if a.tentative { " (hovering)" } else { "" })
            });
        } else {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::hover());
            ui.painter().rect_filled(rect, CornerRadius::same(6), RAISED);
            ui.painter().rect_stroke(rect, CornerRadius::same(6), Stroke::new(1.0, LINE2), egui::StrokeKind::Inside);
            ui.label(RichText::new(default_lanes[idx]).size(9.5).color(DIM));
        }
    });
}

fn paint_enemy_slot(
    ui: &mut Ui,
    slot: Option<&EnemySlotView>,
    idx: usize,
    selected: bool,
    imgs: &mut ImageCache,
) -> bool {
    let default_lanes = ["TOP", "JG", "MID", "BOT", "SUP"];
    let mut clicked = false;
    ui.allocate_ui_with_layout(Vec2::new(46.0, 64.0), Layout::top_down(Align::Center), |ui| {
        if let Some(e) = slot {
            let border = if selected { ACCENT } else { ENEMY };
            let (rect, resp) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::click());
            ui.painter().rect_filled(rect, CornerRadius::same(6), RAISED);
            let mut sub = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink(2.0)));
            imgs.paint_icon(&mut sub, &e.champ.name, &e.champ.icon, Vec2::splat(40.0), 5.0, Color32::WHITE);
            ui.painter().rect_stroke(rect, CornerRadius::same(6), Stroke::new(1.5, border), egui::StrokeKind::Inside);
            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            clicked = resp.clicked();
            let cap = format!("{}{}", short_lane(&e.lane), if e.flex && !e.manual { "?" } else { "" });
            let cap_col = if e.manual { TEXT } else if e.flex { ACCENT } else { MUTED };
            ui.label(RichText::new(cap).size(9.5).strong().color(cap_col));
            resp.on_hover_text(format!("{} ({}) · click to set lane", e.champ.name, e.lane));
        } else {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::hover());
            ui.painter().rect_filled(rect, CornerRadius::same(6), RAISED);
            ui.painter().rect_stroke(rect, CornerRadius::same(6), Stroke::new(1.0, LINE2), egui::StrokeKind::Inside);
            ui.label(RichText::new(default_lanes[idx]).size(9.5).color(DIM));
        }
    });
    clicked
}

fn render_odds(ui: &mut Ui, o: Option<&OddsView>, note: &str) {
    let win = o.map_or(50.0, |x| x.win);
    let known = o.map_or(0, |x| x.known);
    let pending = o.map_or(0, |x| x.pending);

    let w = ui.available_width();
    ui.vertical_centered(|ui| {
        ui.horizontal(|ui| {
            let side_lbl = 116.0_f32.min(w * 0.28);
            let mid_w = (w - side_lbl * 2.0 - 16.0).max(80.0);
            ui.add_sized(
                [side_lbl, 24.0],
                egui::Label::new(strong(format!("{win:.1}% you")).size(20.0).color(ALLY_TEXT)),
            );
            let mid = if pending > 0 {
                format!("draft estimate · {known} of 10 · loading {pending}")
            } else {
                format!("draft estimate · {known} of 10 picked")
            };
            ui.add_sized([mid_w, 24.0], egui::Label::new(RichText::new(mid).size(10.0).color(MUTED)));
            ui.add_sized(
                [side_lbl, 24.0],
                egui::Label::new(strong(format!("{:.1}% them", 100.0 - win)).size(20.0).color(ENEMY_TEXT)),
            );
        });

        let (bar, _) = ui.allocate_exact_size(Vec2::new(w, 5.0), Sense::hover());
        ui.painter().rect_filled(bar, CornerRadius::same(3), ENEMY);
        let fill_w = bar.width() * (win as f32 / 100.0).clamp(0.0, 1.0);
        ui.painter().rect_filled(
            egui::Rect::from_min_size(bar.min, Vec2::new(fill_w, bar.height())),
            CornerRadius::same(3),
            ALLY,
        );

        ui.add_space(4.0);
        if let Some(ov) = o
            && (!ov.reasons.is_empty() || !note.is_empty())
        {
            ui.horizontal(|ui| {
                for r in ov.reasons.iter().take(4) {
                    let col = if r.value >= 0.0 { POS } else { NEG };
                    egui::Frame::new()
                        .fill(RAISED)
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(egui::Margin::symmetric(6, 2))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(fmt_signed(r.value, 1)).size(10.0).strong().color(col));
                                ui.label(RichText::new(&r.label).size(10.0).color(TEXT));
                            });
                        });
                }
                if !note.is_empty() {
                    ui.label(RichText::new(note).size(10.0).color(ACCENT));
                }
            });
        } else {
            ui.label(RichText::new("The estimate moves once champions are locked in").size(10.0).color(MUTED));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flags(bans: bool, picks: bool, blind: bool, build: bool) -> TabFlags {
        TabFlags { bans, picks, blind, build, pro: false, explore: true }
    }

    fn state() -> ClientUiState {
        ClientUiState::default()
    }

    #[test]
    fn blind_mode_falls_back_to_best_when_laner_picked() {
        let mut st = state();
        let (auto, active, mode) = resolve_tabs(&mut st, flags(false, true, true, false));
        assert_eq!((auto, active, mode), (Some(DraftTab::Picks), Some(DraftTab::Picks), PickMode::Blind));
        st.chosen_mode = Some(PickMode::Blind);
        let (auto, active, mode) = resolve_tabs(&mut st, flags(false, true, false, false));
        assert_eq!((auto, active, mode), (Some(DraftTab::Picks), Some(DraftTab::Picks), PickMode::Best));
    }

    #[test]
    fn chosen_best_is_kept_while_blind_available() {
        let mut st = state();
        st.chosen_mode = Some(PickMode::Best);
        let (_, _, mode) = resolve_tabs(&mut st, flags(false, true, true, false));
        assert_eq!(mode, PickMode::Best);
    }

    #[test]
    fn idle_tab_stays_until_draft_step_changes() {
        let mut st = ClientUiState::default();
        resolve_tabs(&mut st, flags(true, true, false, false));
        st.chosen_tab = Some(DraftTab::Review);
        let (_, active, _) = resolve_tabs(&mut st, flags(true, true, false, false));
        assert_eq!(active, Some(DraftTab::Review));
        let (auto, active, _) = resolve_tabs(&mut st, flags(false, true, false, false));
        assert_eq!((auto, active), (Some(DraftTab::Picks), Some(DraftTab::Picks)));
    }

    #[test]
    fn auto_tab_change_resets_choice_and_new_draft_clears_mode() {
        let mut st = state();
        resolve_tabs(&mut st, flags(true, true, false, false));
        st.chosen_tab = Some(DraftTab::Picks);
        st.chosen_mode = Some(PickMode::Best);
        let (auto, active, _) = resolve_tabs(&mut st, flags(false, true, false, true));
        assert_eq!((auto, active), (Some(DraftTab::Build), Some(DraftTab::Build)));
        resolve_tabs(&mut st, flags(false, false, false, false));
        assert_eq!(st.chosen_mode, None);
    }
}
