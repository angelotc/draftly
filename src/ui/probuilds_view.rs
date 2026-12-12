//! "Pro games" panel: recent pro-player games on your champion in your role (op.gg esports data),
//! a summary over the loaded games, and a list whose rows expand into the full build.

use egui::{Align, Color32, CornerRadius, Layout, RichText, Sense, Stroke, Ui, Vec2};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::data::probuilds::{Feed, FeedKey, ProBuilds};
use crate::domain::probuilds::{
    ProGame, ProMeta, ProSummary, Stat, champion_page_url, clock, filter_vs, opgg_position, region_or_default,
    summarize, time_ago,
};
use crate::engine::views::ProTarget;
use crate::images::ImageCache;
use crate::ui::theme::{ACCENT, BG2, DIM, LINE, LINE2, MUTED, NEG, PANEL, POS, RAISED, TEXT, TEXT2, strong};

#[derive(Clone, Default)]
struct ProUiState {
    vs_only: bool,
    expanded: Option<String>,
}

const ICON: f32 = 18.0;

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

fn cap_first(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or_else(String::new, |f| f.to_uppercase().collect::<String>() + c.as_str())
}

pub fn role_label(role: &str) -> String {
    match role {
        "middle" => "Mid".into(),
        "bottom" => "Bot".into(),
        other => cap_first(other),
    }
}

/// Two-way switch between the usual build view and the pro games; true when pro games are chosen.
pub fn pro_switch(ui: &mut Ui, pro_active: &mut bool, build_label: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        if ui
            .selectable_label(!*pro_active, build_label)
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            *pro_active = false;
        }
        if ui
            .selectable_label(*pro_active, "Pro games")
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("Recent pro-player games on this champion in your role (op.gg)")
            .clicked()
        {
            *pro_active = true;
        }
    });
}

/// The in-game overlay keeps its Build / Pro games choice here (it has no state struct of its own).
pub fn ingame_pro_active(ui: &mut Ui, set: Option<bool>) -> bool {
    let id = egui::Id::new("ig_pro_games_tab");
    ui.data_mut(|d| {
        if let Some(v) = set {
            d.insert_temp(id, v);
        }
        d.get_temp::<bool>(id).unwrap_or(false)
    })
}

pub fn render_probuilds(ui: &mut Ui, pb: &Arc<ProBuilds>, t: &ProTarget, imgs: &mut ImageCache) {
    let Some(position) = opgg_position(&t.role) else {
        ui.label(RichText::new("Pro games are not available for this role.").size(11.0).color(MUTED));
        return;
    };
    let key = FeedKey {
        region: region_or_default(&t.region).to_string(),
        champion_id: t.champ.id,
        position: position.to_string(),
    };
    let feed = pb.feed(&key);

    let state_id = egui::Id::new(("pro_games_state", t.champ.id, position));
    let mut st: ProUiState = ui.data_mut(|d| d.get_temp(state_id)).unwrap_or_default();
    if t.opponent.is_none() {
        st.vs_only = false;
    }

    // Header: what is shown, and the lane-opponent filter.
    ui.horizontal_wrapped(|ui| {
        ui.label(strong(format!("{} {}", t.champ.name, role_label(&t.role))).size(12.5).color(TEXT));
        ui.label(RichText::new(format!("pro games · {}", key.region.to_uppercase())).size(10.5).color(MUTED));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| match &t.opponent {
            Some(opp) => {
                let on = st.vs_only;
                if ui
                    .selectable_label(on, format!("vs {}", opp.name))
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Only games against your lane opponent")
                    .clicked()
                {
                    st.vs_only = !on;
                }
            }
            None => {
                ui.add_enabled(false, egui::Button::new(RichText::new("vs lane opponent").size(11.0)))
                    .on_disabled_hover_text("Your lane opponent is not known yet");
            }
        });
    });
    ui.add_space(2.0);

    if feed.rows.is_empty() {
        render_empty(ui, pb, &key, &feed);
        ui.data_mut(|d| d.insert_temp(state_id, st));
        return;
    }

    let shown: Vec<&ProGame> = match (&t.opponent, st.vs_only) {
        (Some(opp), true) => filter_vs(&feed.rows, opp.id),
        _ => feed.rows.iter().collect(),
    };
    let summary = summarize(&shown, &feed.meta);
    let now = now_ms();

    egui::ScrollArea::vertical()
        .id_salt(("pro_games_scroll", t.champ.id, position))
        .auto_shrink([false, false])
        .max_height(ui.available_height())
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(4.0, 3.0);
            render_summary(ui, &summary, &feed.meta, imgs, st.vs_only, t);

            ui.add_space(4.0);
            if shown.is_empty() {
                ui.label(
                    RichText::new(match &t.opponent {
                        Some(o) if st.vs_only => format!("No loaded games against {} yet.", o.name),
                        _ => "No games.".to_string(),
                    })
                    .size(11.0)
                    .color(MUTED),
                );
            }
            for g in &shown {
                let open = st.expanded.as_deref() == Some(g.key.as_str());
                if render_row(ui, g, &feed.meta, imgs, open, now) {
                    st.expanded = if open { None } else { Some(g.key.clone()) };
                }
                if open {
                    render_detail(ui, g, &feed.meta, imgs, &t.champ.name);
                }
            }

            ui.add_space(4.0);
            render_footer(ui, pb, &key, &feed, &st, &shown, t);
        });
    ui.data_mut(|d| d.insert_temp(state_id, st));
}

fn render_empty(ui: &mut Ui, pb: &Arc<ProBuilds>, key: &FeedKey, feed: &Feed) {
    ui.add_space(8.0);
    ui.vertical_centered(|ui| {
        if feed.loading {
            ui.label(RichText::new("Loading pro games...").size(11.5).color(MUTED));
        } else if let Some(err) = &feed.error {
            ui.label(RichText::new("Pro games are unavailable right now.").size(11.5).color(MUTED))
                .on_hover_text(err);
            if ui.button(RichText::new("Retry").size(11.0)).clicked() {
                pb.retry(key);
            }
        } else {
            ui.label(RichText::new("No recent pro games found for this champion and role.").size(11.5).color(MUTED));
            ui.label(RichText::new("Try again later, or switch region with probuilds_region in config.toml.").size(10.0).color(DIM));
        }
    });
}

fn render_footer(
    ui: &mut Ui,
    pb: &Arc<ProBuilds>,
    key: &FeedKey,
    feed: &Feed,
    st: &ProUiState,
    shown: &[&ProGame],
    t: &ProTarget,
) {
    if st.vs_only
        && let Some(o) = &t.opponent
        && shown.len() < 5
    {
        ui.label(
            RichText::new(format!(
                "Only {} of {} loaded games were against {}.{}",
                shown.len(),
                feed.rows.len(),
                o.name,
                if feed.has_more { " Load more pages to find more." } else { "" }
            ))
            .size(10.5)
            .color(MUTED),
        );
    }
    ui.horizontal(|ui| {
        if feed.loading {
            ui.label(RichText::new("Loading...").size(11.0).color(MUTED));
        } else if let Some(err) = &feed.error {
            ui.label(RichText::new("Could not load more.").size(11.0).color(NEG)).on_hover_text(err);
            if ui.button(RichText::new("Retry").size(11.0)).clicked() {
                pb.retry(key);
            }
        } else if feed.has_more {
            if ui.button(RichText::new("Load more").size(11.0)).clicked() {
                pb.load_more(key);
            }
        } else {
            ui.label(RichText::new("No more games.").size(10.5).color(DIM));
        }
        ui.label(RichText::new(format!("{} loaded", feed.rows.len())).size(10.5).color(DIM));
    });
    ui.add_space(6.0);
}

fn icon(ui: &mut Ui, imgs: &mut ImageCache, name: &str, url: &str, size: f32, hover: &str) {
    imgs.paint_icon(ui, name, url, Vec2::splat(size), 3.0, Color32::WHITE)
        .on_hover_text(if hover.is_empty() { name } else { hover });
}

fn item_icon(ui: &mut Ui, imgs: &mut ImageCache, meta: &ProMeta, id: i32, size: f32) {
    let (name, url) = meta.items.get(&id).map_or_else(|| (format!("Item {id}"), ""), |i| (i.name.clone(), i.icon.as_str()));
    icon(ui, imgs, &name, url, size, "");
}

fn pct(v: f64) -> String {
    format!("{v:.0}%")
}

fn render_summary(ui: &mut Ui, s: &ProSummary, meta: &ProMeta, imgs: &mut ImageCache, vs: bool, t: &ProTarget) {
    egui::Frame::new()
        .fill(PANEL)
        .stroke(Stroke::new(1.0, LINE))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let scope = match (vs, &t.opponent) {
                (true, Some(o)) => format!(" vs {}", o.name),
                _ => String::new(),
            };
            ui.horizontal(|ui| {
                ui.label(strong("Summary").size(11.5).color(ACCENT));
                let wr = if s.sample > 0 { s.wins as f64 * 100.0 / s.sample as f64 } else { 0.0 };
                ui.label(
                    RichText::new(format!("{} games{} · {} win rate", s.sample, scope, pct(wr)))
                        .size(10.5)
                        .color(MUTED),
                );
            });
            if s.sample == 0 {
                return;
            }
            if let Some(k) = s.keystones.first() {
                ui.horizontal(|ui| {
                    summary_label(ui, "Keystone");
                    let (name, url) = meta.runes.get(&k.key).map_or(("?".to_string(), String::new()), |m| (m.name.clone(), m.icon.clone()));
                    icon(ui, imgs, &name, &url, ICON + 4.0, "");
                    ui.label(RichText::new(&name).size(11.0).color(TEXT2));
                    stat_text(ui, k, s.sample);
                });
            }
            if let Some(sp) = s.spells.first() {
                ui.horizontal(|ui| {
                    summary_label(ui, "Spells");
                    for id in [sp.key.0, sp.key.1] {
                        let (name, url) = meta.spells.get(&id).map_or(("?".to_string(), String::new()), |m| (m.name.clone(), m.icon.clone()));
                        icon(ui, imgs, &name, &url, ICON + 4.0, "");
                    }
                    stat_text(ui, sp, s.sample);
                });
            }
            if !s.core_items.is_empty() {
                ui.horizontal(|ui| {
                    summary_label(ui, "Core items");
                });
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(5.0, 2.0);
                    for st in s.boots.iter().chain(s.core_items.iter()) {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            item_icon(ui, imgs, meta, st.key, ICON + 6.0);
                            ui.label(RichText::new(pct(st.share(s.sample))).size(9.5).color(TEXT2));
                            ui.label(RichText::new(format!("{} WR", pct(st.win_rate()))).size(9.0).color(DIM));
                        })
                        .response
                        .on_hover_text(format!(
                            "{}: in {} of {} games ({} win rate)",
                            meta.item_name(st.key),
                            st.games,
                            s.sample,
                            pct(st.win_rate())
                        ));
                    }
                });
            }
        });
}

fn summary_label(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(10.5).color(MUTED));
}

fn stat_text<K>(ui: &mut Ui, st: &Stat<K>, sample: u32) {
    ui.label(
        RichText::new(format!("{} of games · {} WR", pct(st.share(sample)), pct(st.win_rate())))
            .size(10.5)
            .color(MUTED),
    );
}

/// One game, two lines. Returns true when clicked.
fn render_row(ui: &mut Ui, g: &ProGame, meta: &ProMeta, imgs: &mut ImageCache, open: bool, now: i64) -> bool {
    let fill = if open { RAISED } else { BG2 };
    let out = egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0, if open { LINE2 } else { LINE }))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(egui::Margin::symmetric(6, 4))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = Vec2::new(4.0, 2.0);
            ui.horizontal(|ui| {
                let (label, col) = if g.win { ("W", POS) } else { ("L", NEG) };
                ui.label(strong(label).size(12.0).color(col));
                let who = if g.team.is_empty() { g.nickname.clone() } else { format!("{} · {}", g.nickname, g.team) };
                ui.add(egui::Label::new(strong(who).size(11.5).color(TEXT)).truncate());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(format!("{} · {}", time_ago(g.created_ms, now), g.patch)).size(10.0).color(DIM));
                });
            });
            ui.horizontal(|ui| {
                if let Some(o) = &g.opponent {
                    let c = meta.champions.get(&o.champion_id);
                    let name = c.map_or_else(|| format!("#{}", o.champion_id), |c| c.name.clone());
                    icon(ui, imgs, &name, c.map_or("", |c| c.icon.as_str()), ICON, &format!("vs {name}"));
                }
                if g.keystone != 0 {
                    let r = meta.runes.get(&g.keystone);
                    icon(ui, imgs, r.map_or("Keystone", |r| r.name.as_str()), r.map_or("", |r| r.icon.as_str()), ICON, "");
                }
                for id in &g.spells {
                    let s = meta.spells.get(id);
                    icon(ui, imgs, s.map_or("Spell", |s| s.name.as_str()), s.map_or("", |s| s.icon.as_str()), ICON, "");
                }
                ui.add_space(2.0);
                for &id in &g.items {
                    item_icon(ui, imgs, meta, id, ICON);
                }
                ui.add_space(2.0);
                ui.label(RichText::new(g.kda_text()).size(11.0).color(TEXT2));
            });
        });
    let resp = ui
        .interact(out.response.rect, ui.id().with(("pro_row", &g.key)), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    resp.clicked()
}

fn render_detail(ui: &mut Ui, g: &ProGame, meta: &ProMeta, imgs: &mut ImageCache, champ_name: &str) {
    egui::Frame::new()
        .fill(PANEL)
        .stroke(Stroke::new(1.0, LINE))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = Vec2::new(4.0, 3.0);

            ui.label(
                RichText::new(format!(
                    "{} on {} · {} · {} · patch {}",
                    g.nickname,
                    champ_name,
                    if g.win { "Win" } else { "Loss" },
                    clock(g.length_secs),
                    g.patch
                ))
                .size(11.0)
                .color(TEXT2),
            );

            let rune = |id: i32| meta.runes.get(&id).map_or_else(|| format!("Rune {id}"), |r| r.name.clone());
            let page = |id: i32| meta.rune_pages.get(&id).map_or_else(|| format!("Tree {id}"), |r| r.name.clone());
            ui.horizontal(|ui| {
                if g.keystone != 0 {
                    let r = meta.runes.get(&g.keystone);
                    icon(ui, imgs, &rune(g.keystone), r.map_or("", |r| r.icon.as_str()), 24.0, "");
                    ui.label(strong(rune(g.keystone)).size(11.5).color(TEXT));
                }
                ui.label(
                    RichText::new(format!("{} + {}", page(g.primary_page), page(g.secondary_page)))
                        .size(10.5)
                        .color(MUTED),
                );
            });
            ui.horizontal(|ui| {
                for id in &g.spells {
                    let s = meta.spells.get(id);
                    let name = s.map_or_else(|| format!("Spell {id}"), |s| s.name.clone());
                    icon(ui, imgs, &name, s.map_or("", |s| s.icon.as_str()), 20.0, "");
                    ui.label(RichText::new(name).size(11.0).color(TEXT2));
                }
            });

            ui.label(RichText::new("Items (final build; purchase order is not available)").size(10.0).color(DIM));
            for &id in g.items.iter().chain((g.trinket != 0).then_some(&g.trinket)) {
                ui.horizontal(|ui| {
                    item_icon(ui, imgs, meta, id, 20.0);
                    ui.label(RichText::new(meta.item_name(id)).size(11.0).color(TEXT2));
                });
            }

            ui.add_space(2.0);
            let mut stats = format!(
                "KDA {} · CS {} ({:.1}/min) · KP {}%",
                g.kda_text(),
                g.cs,
                g.cs_per_min,
                g.kill_participation
            );
            if let Some(score) = g.op_score {
                stats.push_str(&format!(" · OP score {score:.1}"));
                if let Some(rank) = g.op_rank {
                    stats.push_str(&format!(" (#{rank})"));
                }
            }
            ui.label(RichText::new(stats).size(11.0).color(TEXT2));
            if let Some(o) = &g.opponent {
                ui.label(
                    RichText::new(format!(
                        "Lane opponent: {} {}/{}/{}",
                        meta.champ_name(o.champion_id),
                        o.kills,
                        o.deaths,
                        o.assists
                    ))
                    .size(10.5)
                    .color(MUTED),
                );
            }

            let key = meta.champions.get(&g.champion_id).map(|c| c.key.clone()).unwrap_or_default();
            if !key.is_empty()
                && ui
                    .button(RichText::new("Open on op.gg").size(11.0))
                    .on_hover_text("Pro builds for this champion on op.gg esports")
                    .clicked()
            {
                open_url(&champion_page_url(&key));
            }
        });
}

fn open_url(url: &str) {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = url;
    }
}
