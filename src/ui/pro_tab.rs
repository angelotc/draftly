//! "Pro builds" idle tab: pick a role and a champion, then browse its pro builds from solo queue
//! (op.gg) or competitive play (the local GRID builds).

use egui::{Align, Color32, CornerRadius, Layout, RichText, Sense, Stroke, Ui, Vec2};
use std::collections::HashMap;
use std::sync::Arc;

use crate::domain::champions::norm;
use crate::domain::comp_builds::{CompBuilds, CompGame};
use crate::domain::ddragon::Assets;
use crate::domain::probuilds::{ItemAction, ItemEvent, MetaItem, ProBuild, ProMeta, clock};
use crate::domain::scoring::LANES;
use crate::engine::controller::{CompLoad, Controller};
use crate::engine::recommender::Recommender;
use crate::engine::views::{ChampRef, ProTarget};
use crate::images::ImageCache;
use crate::ui::probuilds_view::{render_build_path, render_probuilds, role_label};
use crate::ui::theme::{ACCENT, BG, BG2, DIM, LINE, LINE2, MUTED, NEG, PANEL, POS, RAISED, TEXT, TEXT2, strong};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum ProSource {
    #[default]
    Solo,
    Competitive,
}

pub struct ProTabState {
    pub role: String,
    pub search: String,
    pub selected: Option<i32>,
    pub source: ProSource,
    pub expanded: Option<String>,
    /// Competitive games drawn so far; grows as the list end scrolls into view.
    comp_shown: usize,
    started: bool,
    /// Roles whose Master+ pool was asked for (to order the champions).
    pool_requested: std::collections::HashSet<String>,
}

impl Default for ProTabState {
    fn default() -> Self {
        Self {
            role: "support".into(),
            search: String::new(),
            selected: None,
            source: ProSource::Solo,
            expanded: None,
            comp_shown: COMP_PAGE,
            started: false,
            pool_requested: Default::default(),
        }
    }
}

const CELL: Vec2 = Vec2::new(66.0, 78.0);
/// Competitive games drawn at first and added per step while scrolling.
const COMP_PAGE: usize = 20;

pub fn render_pro_tab(ui: &mut Ui, ctl: &Arc<Controller>, st: &mut ProTabState, imgs: &mut ImageCache) {
    let Some(rec) = ctl.get_rec() else {
        ui.label(RichText::new("Loading champion data...").color(MUTED));
        return;
    };
    if !st.started {
        st.started = true;
        if let Some(r) = ctl.main_role()
            && LANES.contains(&r.as_str())
        {
            st.role = r;
        }
    }
    let comp = ctl.comp_builds(ui.ctx());
    let counts = match &comp {
        CompLoad::Ready(b) => b.counts(&st.role),
        _ => HashMap::new(),
    };

    ui.horizontal(|ui| {
        ui.label(strong("Pro builds").size(19.0).color(TEXT));
        ui.add_space(6.0);
        ui.label(
            RichText::new("Pick a champion: solo queue games from op.gg, competitive games from GRID.")
                .size(11.5)
                .color(MUTED),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if role_pills(ui, &mut st.role) {
                st.expanded = None;
                st.selected = None;
                st.comp_shown = COMP_PAGE;
            }
        });
    });
    ui.add_space(8.0);

    // Champions most played in this role (Master+) first, then by competitive games and name.
    let played: HashMap<i32, u32> = match rec.cached_pool(&st.role, None) {
        Some(p) => p.iter().map(|(&id, s)| (id, s.games)).collect(),
        None => {
            if st.pool_requested.insert(st.role.clone()) {
                let (rec, role, ctx) = (Arc::clone(&rec), st.role.clone(), ui.ctx().clone());
                tokio::spawn(async move {
                    rec.pool(&role, None, |_| {}).await;
                    ctx.request_repaint();
                });
            }
            HashMap::new()
        }
    };
    let q = norm(&st.search);
    let mut champs: Vec<ChampRef> = rec
        .champs
        .all_ids()
        .into_iter()
        .map(|id| ChampRef::from_id(id, &rec.champs))
        .filter(|c| q.is_empty() || norm(&c.name).contains(&q))
        .collect();
    let key = |id: &i32| (played.get(id).copied().unwrap_or(0), counts.get(id).copied().unwrap_or(0));
    champs.sort_by(|a, b| key(&b.id).cmp(&key(&a.id)).then_with(|| a.name.cmp(&b.name)));
    if st.selected.is_none() && !played.is_empty() {
        st.selected = champs.first().map(|c| c.id);
    }

    let avail = ui.available_size();
    let grid_w = (avail.x * 0.38).clamp(300.0, 470.0);
    let detail_w = (avail.x - grid_w - 16.0).max(200.0);
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(Vec2::new(grid_w, avail.y), Layout::top_down(Align::Min), |ui| {
            ui.set_min_size(Vec2::new(grid_w, avail.y));
            render_grid(ui, st, &champs, &counts, imgs);
        });
        ui.add_space(16.0);
        ui.allocate_ui_with_layout(Vec2::new(detail_w, avail.y), Layout::top_down(Align::Min), |ui| {
            ui.set_min_size(Vec2::new(detail_w, avail.y));
            ui.set_max_height(avail.y);
            if let Some(cid) = st.selected {
                render_detail(ui, ctl, &rec, st, cid, &comp, imgs);
            }
        });
    });
}

/// Segmented role pill, the Blind picks look. True when the role changed.
fn role_pills(ui: &mut Ui, role: &mut String) -> bool {
    let mut changed = false;
    egui::Frame::new()
        .fill(BG2)
        .stroke(Stroke::new(1.0, LINE2))
        .corner_radius(CornerRadius::same(16))
        .inner_margin(egui::Margin::symmetric(4, 3))
        .show(ui, |ui| {
            for &r in LANES.iter().rev() {
                let on = role == r;
                let btn = egui::Button::new(
                    RichText::new(role_label(r)).size(11.5).strong().color(if on { BG } else { MUTED }),
                )
                .fill(if on { ACCENT } else { Color32::TRANSPARENT })
                .stroke(Stroke::NONE)
                .min_size(Vec2::new(44.0, 22.0))
                .corner_radius(CornerRadius::same(13));
                if ui.add(btn).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !on {
                    *role = r.to_string();
                    changed = true;
                }
            }
        });
    changed
}

fn render_grid(
    ui: &mut Ui,
    st: &mut ProTabState,
    champs: &[ChampRef],
    counts: &HashMap<i32, u32>,
    imgs: &mut ImageCache,
) {
    ui.add(
        egui::TextEdit::singleline(&mut st.search)
            .hint_text("Search champions")
            .desired_width(f32::INFINITY),
    );
    ui.add_space(6.0);
    egui::ScrollArea::vertical()
        .id_salt("pro_tab_grid")
        .auto_shrink([false, false])
        .max_height(ui.available_height())
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                for c in champs {
                    let on = st.selected == Some(c.id);
                    let n = counts.get(&c.id).copied().unwrap_or(0);
                    let (rect, resp) = ui.allocate_exact_size(CELL, Sense::click());
                    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                    let fill = if on {
                        RAISED
                    } else if resp.hovered() {
                        BG2
                    } else {
                        Color32::TRANSPARENT
                    };
                    ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
                    if on {
                        ui.painter().rect_stroke(rect, CornerRadius::same(6), Stroke::new(1.0, ACCENT), egui::StrokeKind::Inside);
                    }
                    let mut cell = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink(3.0)).layout(Layout::top_down(Align::Center)));
                    cell.spacing_mut().item_spacing.y = 1.0;
                    imgs.paint_icon(&mut cell, &c.name, &c.icon, Vec2::splat(42.0), 6.0, Color32::WHITE);
                    cell.add(egui::Label::new(RichText::new(&c.name).size(10.5).color(if on { TEXT } else { TEXT2 })).truncate());
                    let games = if n > 0 { format!("{n} comp") } else { String::new() };
                    cell.label(RichText::new(games).size(9.0).color(DIM));
                    if resp.clicked() && !on {
                        st.selected = Some(c.id);
                        st.expanded = None;
                        st.comp_shown = COMP_PAGE;
                    }
                }
            });
        });
}

fn render_detail(
    ui: &mut Ui,
    ctl: &Arc<Controller>,
    rec: &Recommender,
    st: &mut ProTabState,
    cid: i32,
    comp: &CompLoad,
    imgs: &mut ImageCache,
) {
    let champ = ChampRef::from_id(cid, &rec.champs);
    ui.horizontal(|ui| {
        imgs.paint_icon(ui, &champ.name, &champ.icon, Vec2::splat(36.0), 6.0, Color32::WHITE);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.label(strong(&champ.name).size(16.0).color(TEXT));
            ui.label(RichText::new(role_label(&st.role)).size(11.0).color(MUTED));
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (src, label, tip) in [
                (ProSource::Competitive, "Competitive", "Pro league games (GRID data on this computer)"),
                (ProSource::Solo, "Solo queue", "Recent ranked games of pro players (op.gg)"),
            ] {
                if ui
                    .selectable_label(st.source == src, label)
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text(tip)
                    .clicked()
                {
                    st.source = src;
                }
            }
        });
    });
    ui.add_space(6.0);

    match st.source {
        ProSource::Solo => {
            let t = ProTarget { champ, role: st.role.clone(), opponent: None, region: ctl.probuilds_region() };
            render_probuilds(ui, &ctl.probuilds, &t, imgs);
        }
        ProSource::Competitive => match comp {
            CompLoad::Ready(b) => render_comp_games(ui, b, rec, st, cid, imgs),
            CompLoad::Unavailable(why) => {
                ui.label(RichText::new("Competitive builds are not available.").size(11.5).color(MUTED));
                ui.label(RichText::new(why).size(10.5).color(DIM));
            }
            CompLoad::Loading | CompLoad::NotLoaded => {
                ui.label(RichText::new("Loading competitive builds...").size(11.5).color(MUTED));
            }
        },
    }
}

/// Item names and icons from Data Dragon, in the shape the build path renderer takes.
fn meta_items(assets: &Assets, ids: impl Iterator<Item = i32>) -> HashMap<i32, MetaItem> {
    ids.filter_map(|id| {
        assets.items.get(&id).map(|it| {
            (id, MetaItem { name: it.name.clone(), icon: it.icon.clone(), ..Default::default() })
        })
    })
    .collect()
}

fn render_comp_games(ui: &mut Ui, b: &CompBuilds, rec: &Recommender, st: &mut ProTabState, cid: i32, imgs: &mut ImageCache) {
    let games = b.for_champ(cid, &st.role);
    let name = rec.champs.name(cid);
    if games.is_empty() {
        ui.label(
            RichText::new(format!("No competitive games on {name} {} in the GRID data.", role_label(&st.role)))
                .size(11.5)
                .color(MUTED),
        );
        return;
    }
    let wins = games.iter().filter(|g| g.win).count();
    ui.label(
        RichText::new(format!(
            "{} games · {:.0}% win rate · newest {}",
            games.len(),
            wins as f64 * 100.0 / games.len() as f64,
            games[0].date
        ))
        .size(11.0)
        .color(MUTED),
    );
    ui.add_space(4.0);
    egui::ScrollArea::vertical()
        .id_salt(("pro_tab_comp", cid, st.role.as_str()))
        .auto_shrink([false, false])
        .max_height(ui.available_height())
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(4.0, 3.0);
            let total = games.len();
            for g in games.into_iter().take(st.comp_shown) {
                let open = st.expanded.as_deref() == Some(g.key.as_str());
                if comp_row(ui, g, rec, imgs, open) {
                    st.expanded = if open { None } else { Some(g.key.clone()) };
                }
                if open {
                    comp_detail(ui, g, rec, &name, imgs);
                }
            }
            if st.comp_shown < total {
                let r = ui
                    .label(RichText::new(format!("Showing {} of {total}...", st.comp_shown)).size(10.5).color(DIM))
                    .rect;
                if ui.is_rect_visible(r) {
                    st.comp_shown += COMP_PAGE;
                    ui.ctx().request_repaint();
                }
            } else {
                ui.label(RichText::new(format!("All {total} games shown.")).size(10.5).color(DIM));
            }
            ui.add_space(6.0);
        });
}

fn item_icon(ui: &mut Ui, imgs: &mut ImageCache, assets: &Assets, id: i32, size: f32) {
    let (_, name, icon, _) = assets.item_info(id);
    imgs.paint_icon(ui, &name, &icon, Vec2::splat(size), 3.0, Color32::WHITE).on_hover_text(name);
}

/// One game, two lines. Returns true when clicked.
fn comp_row(ui: &mut Ui, g: &CompGame, rec: &Recommender, imgs: &mut ImageCache, open: bool) -> bool {
    let out = egui::Frame::new()
        .fill(if open { RAISED } else { BG2 })
        .stroke(Stroke::new(1.0, if open { LINE2 } else { LINE }))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(egui::Margin::symmetric(6, 4))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = Vec2::new(4.0, 2.0);
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let when = [g.date.as_str(), g.league.as_str()].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" · ");
                    ui.label(RichText::new(when).size(10.0).color(DIM));
                    ui.label(strong(g.kda_text()).size(11.0).color(TEXT2));
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        let (label, col) = if g.win { ("W", POS) } else { ("L", NEG) };
                        ui.label(strong(label).size(12.0).color(col));
                        let who = if g.team.is_empty() { g.player.clone() } else { format!("{} · {}", g.player, g.team) };
                        ui.add(egui::Label::new(strong(who).size(11.5).color(TEXT)).truncate());
                    });
                });
            });
            ui.horizontal_wrapped(|ui| {
                if let Some(o) = g.opponent_id {
                    let c = ChampRef::from_id(o, &rec.champs);
                    imgs.paint_icon(ui, &c.name, &c.icon, Vec2::splat(18.0), 3.0, Color32::WHITE)
                        .on_hover_text(format!("vs {}", c.name));
                    ui.add_space(2.0);
                }
                for &id in &g.items {
                    item_icon(ui, imgs, &rec.assets, id, 18.0);
                }
            });
        });
    ui.interact(out.response.rect, ui.id().with(("comp_row", &g.key)), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

fn comp_detail(ui: &mut Ui, g: &CompGame, rec: &Recommender, champ_name: &str, imgs: &mut ImageCache) {
    egui::Frame::new()
        .fill(PANEL)
        .stroke(Stroke::new(1.0, LINE))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = Vec2::new(4.0, 3.0);
            let mut head = format!(
                "{} on {} · {} · {}",
                g.player,
                champ_name,
                if g.win { "Win" } else { "Loss" },
                clock(g.length_secs)
            );
            if !g.patch.is_empty() {
                head.push_str(&format!(" · patch {}", g.patch));
            }
            ui.label(RichText::new(head).size(11.0).color(TEXT2));
            if let Some(o) = g.opponent_id {
                ui.label(RichText::new(format!("Lane opponent: {}", rec.champs.name(o))).size(10.5).color(MUTED));
            }
            ui.add_space(2.0);
            // Trinkets and Control Wards are bought all game and drown the path, so they are
            // left out (op.gg does the same) and the wards counted in the heading instead.
            const CONTROL_WARD: i32 = 2055;
            let is_trinket = |id: i32| rec.assets.items.get(&id).is_some_and(|it| it.tags.iter().any(|t| t == "Trinket"));
            let bought = |e: &&ItemEvent| e.action == ItemAction::Bought;
            let wards = g.events.iter().filter(bought).filter(|e| e.item == CONTROL_WARD).count();
            ui.horizontal(|ui| {
                ui.label(strong("Item build").size(11.0).color(TEXT2));
                if wards > 0 {
                    let s = if wards == 1 { "" } else { "s" };
                    ui.label(RichText::new(format!("{wards} control ward{s}")).size(10.5).color(MUTED));
                }
            });
            let events: Vec<ItemEvent> = g.events.iter().filter(|e| e.item != CONTROL_WARD && !is_trinket(e.item)).cloned().collect();
            let build = ProBuild {
                events,
                skills: Vec::new(),
                items: meta_items(&rec.assets, g.events.iter().map(|e| e.item)),
            };
            render_build_path(ui, &build, &ProMeta::default(), imgs);
        });
}
