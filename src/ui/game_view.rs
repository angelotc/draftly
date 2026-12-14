use egui::{Align, Color32, CornerRadius, Layout, RichText, Sense, Stroke, Ui, Vec2};

use crate::data::probuilds::ProBuilds;
use crate::ui::probuilds_view::{ingame_pro_active, pro_switch, render_probuilds};
use std::sync::Arc;
use crate::engine::views::{GameScreen, IngameBuildView, PartView, PlayerView, TeamView};

use crate::images::ImageCache;
use crate::ui::build_view::render_damage_bar;
use crate::ui::theme::{ACCENT, ALLY, BG, BG2, CORAL, DIM, ENEMY, LINE2, MUTED, NEG, PANEL, POS, RAISED, TEXT, fmt_signed, strong, strong_font, tier_color};

fn fmt_clock(secs: i32) -> String {
    let m = secs.max(0) / 60;
    let s = secs.max(0) % 60;
    format!("{m}:{s:02}")
}

fn fmt_k(n: i32) -> String {
    if n >= 1000 {
        format!("{:.1}k", n as f64 / 1000.0)
    } else {
        n.to_string()
    }
}

pub fn render_game_overlay(
    ui: &mut Ui,
    g: &GameScreen,
    pb: &Arc<ProBuilds>,
    imgs: &mut ImageCache,
    footer_text: &str,
    physical_scale: f32,
) {
    with_scaled_game_layout(ui, physical_scale, |ui| render_game_layout(ui, g, pb, imgs, footer_text));
}

fn with_scaled_game_layout(ui: &mut Ui, physical_scale: f32, render: impl FnOnce(&mut Ui)) {
    let size = ui.available_size();
    if size.x <= 0.0 || size.y <= 0.0 {
        return;
    }
    let scale = game_layout_scale(physical_scale, ui.ctx().pixels_per_point(), size);
    let id = ui.id().with(("game_layout", ui.ctx().viewport_id()));
    let layer = egui::LayerId::new(ui.layer_id().order, id);
    let (_, rect) = ui.allocate_space(size);
    let transform = egui::emath::TSTransform::new(rect.min.to_vec2(), scale);
    ui.ctx().set_sublayer(ui.layer_id(), layer);
    ui.ctx().set_transform_layer(layer, transform);

    // Use unscaled layout coordinates and transform both painting and hit testing together.
    let local_size = size / scale;
    let local_clip = transform.inverse() * rect.intersect(ui.clip_rect());
    egui::Area::new(id)
        .order(layer.order)
        .fixed_pos(egui::Pos2::ZERO)
        .default_size(local_size)
        .constrain(false)
        .fade_in(false)
        .sense(Sense::hover())
        .show(ui.ctx(), |ui| {
            ui.set_min_size(local_size);
            ui.set_max_size(local_size);
            ui.set_clip_rect(local_clip);
            render(ui);
        });
}

fn game_layout_scale(physical_scale: f32, pixels_per_point: f32, size: Vec2) -> f32 {
    (physical_scale / pixels_per_point)
        .min(size.x / 560.0)
        .min(size.y / 280.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ingame_layout_scales_with_resolution_dpi_and_available_space() {
        let overlay = Vec2::new(1200.0, 1160.0);
        assert_eq!(game_layout_scale(2.0, 1.0, overlay), 2.0);
        assert_eq!(game_layout_scale(2.0, 1.5, overlay / 1.5), 2.0 / 1.5);
        assert_eq!(game_layout_scale(2.0, 1.0, Vec2::new(840.0, 600.0)), 1.5);
        assert_eq!(game_layout_scale(2.0, 1.0, Vec2::new(1000.0, 280.0)), 1.0);
    }

    #[test]
    fn ingame_layout_transforms_hover_and_clip_rects_with_the_widgets() {
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(1200.0, 650.0));
        let mut hovered = false;
        for _ in 0..3 {
            let output = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events: vec![egui::Event::PointerMoved(egui::pos2(40.0, 70.0))],
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        ui.add_space(25.0);
                        with_scaled_game_layout(ui, 2.0, |ui| {
                            let (rect, response) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
                            ui.painter().rect_filled(rect, 0.0, POS);
                            hovered = response.hovered() && ui.rect_contains_pointer(rect);
                        });
                    });
                },
            );
            if hovered {
                assert!(output.shapes.iter().any(|shape| matches!(
                    &shape.shape,
                    egui::Shape::Rect(rect) if rect.fill == POS && rect.rect.size() == Vec2::splat(48.0)
                        && shape.clip_rect.contains_rect(rect.rect)
                )));
                break;
            }
        }
        assert!(hovered);
    }
}

fn render_game_layout(ui: &mut Ui, g: &GameScreen, pb: &Arc<ProBuilds>, imgs: &mut ImageCache, footer_text: &str) {
    egui::Frame::new()
        .fill(BG)
        .stroke(Stroke::new(1.0, LINE2))
        .inner_margin(egui::Margin::same(6))
        .show(ui, |ui| {
            let width = ui.available_width();
            let body_h = (ui.available_height() - 21.0).max(1.0);
            ui.spacing_mut().item_spacing.x = 12.0;
            ui.columns(2, |cols| {
                let players_w = cols[0].available_width();
                cols[0].allocate_ui_with_layout(
                    Vec2::new(players_w, body_h),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.set_min_size(Vec2::new(players_w, body_h));
                        if let Some(teams) = &g.teams {
                            render_roster(ui, teams, body_h, imgs);
                        } else {
                            ui.centered_and_justified(|ui| {
                                ui.label(RichText::new(&g.players_note).size(11.0).color(MUTED));
                            });
                        }
                    },
                );

                let build_w = cols[1].available_width();
                cols[1].allocate_ui_with_layout(
                    Vec2::new(build_w, body_h),
                    Layout::top_down(Align::Min),
                    |ui| {
                        // Build / Pro games switch (the pro games need the champion and role).
                        let mut pro_on = false;
                        if g.pro.is_some() {
                            let mut active = ingame_pro_active(ui, None);
                            pro_switch(ui, &mut active, "Build");
                            pro_on = ingame_pro_active(ui, Some(active));
                        }
                        if let (true, Some(t)) = (pro_on, &g.pro) {
                            // A child sized to what is left under the switch: set_max_height on this
                            // ui would move its cursor back to the top and draw over the switch.
                            let left = (body_h - (ui.cursor().min.y - ui.min_rect().min.y)).max(1.0);
                            ui.allocate_ui_with_layout(
                                Vec2::new(ui.available_width(), left),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    ui.set_max_height(left);
                                    render_probuilds(ui, pb, t, imgs);
                                },
                            );
                            return;
                        }
                        egui::ScrollArea::vertical()
                            .id_salt("ig_build")
                            .auto_shrink([false, false])
                            .max_height(ui.available_height())
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(4.0, 2.0);
                                if let Some(b) = &g.build {
                                    render_ig_build(ui, b, imgs);
                                } else {
                                    ui.centered_and_justified(|ui| {
                                        ui.label(RichText::new(&g.build_note).size(11.0).color(MUTED));
                                    });
                                }
                            });
                    },
                );
            });

            let (footer, _) = ui.allocate_exact_size(Vec2::new(width, 16.0), Sense::hover());
            ui.painter().hline(footer.x_range(), footer.top(), Stroke::new(1.0, LINE2));
            ui.painter().text(
                footer.center() + Vec2::new(0.0, 1.0),
                egui::Align2::CENTER_CENTER,
                footer_text,
                egui::FontId::proportional(9.5),
                MUTED,
            );
        });
}

fn render_roster(ui: &mut Ui, teams: &[TeamView], height: f32, imgs: &mut ImageCache) {
    const HEADER_H: f32 = 16.0;
    const ROW_GAP: f32 = 3.0;
    const TEAM_GAP: f32 = 5.0;
    const MIN_ROW_H: f32 = 43.0;
    let players = teams.iter().map(|team| team.players.len()).sum::<usize>() as f32;
    let empty_teams = teams.iter().filter(|team| team.players.is_empty()).count() as f32;
    let headers = teams.len() as f32;
    let fixed_h = (headers + empty_teams) * (HEADER_H + ROW_GAP)
        + players * ROW_GAP
        + (headers - 1.0).max(0.0) * TEAM_GAP;
    let row_h = ((height - fixed_h) / players.max(1.0)).floor().clamp(MIN_ROW_H, 48.0);

    let mut render = |ui: &mut Ui| {
        ui.spacing_mut().item_spacing.y = ROW_GAP;
        for (i, team) in teams.iter().enumerate() {
            if i > 0 {
                ui.add_space(TEAM_GAP);
            }
            let ally = team.side == "ally";
            let accent = if ally { ALLY } else { ENEMY };
            let (header, header_resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), HEADER_H), Sense::hover());
            ui.painter().rect_filled(
                egui::Rect::from_center_size(
                    egui::pos2(header.left() + 1.0, header.center().y),
                    Vec2::new(2.0, 12.0),
                ),
                0,
                accent,
            );
            ui.painter().text(
                egui::pos2(header.left() + 8.0, header.center().y),
                egui::Align2::LEFT_CENTER,
                team.label.to_uppercase(),
                strong_font(11.0),
                accent,
            );
            if !team.comp.identities.is_empty() || !team.comp.tags.is_empty() {
                let badge = if !team.comp.identities.is_empty() {
                    team.comp
                        .identities
                        .iter()
                        .take(2)
                        .map(|i| i.label)
                        .collect::<Vec<_>>()
                        .join(" · ")
                } else {
                    team.comp
                        .tags
                        .iter()
                        .take(2)
                        .map(|t| t.label.as_str())
                        .collect::<Vec<_>>()
                        .join(" · ")
                };
                ui.painter().text(
                    egui::pos2(header.right() - 2.0, header.center().y),
                    egui::Align2::RIGHT_CENTER,
                    badge,
                    strong_font(9.5),
                    MUTED,
                );
                let mut tip_lines = Vec::new();
                if !team.comp.identities.is_empty() {
                    tip_lines.push(format!(
                        "Identity: {}",
                        team.comp
                            .identities
                            .iter()
                            .map(|i| i.label)
                            .collect::<Vec<_>>()
                            .join(", ")
                    ));
                }
                for t in &team.comp.tags {
                    tip_lines.push(format!("• {}: {}", t.label, t.detail));
                }
                header_resp.on_hover_text(tip_lines.join("\n"));
            }
            if team.players.is_empty() {
                ui.label(RichText::new("No players").size(10.0).color(DIM));
            }
            for player in &team.players {
                render_player_row(ui, player, ally, row_h, imgs);
            }
        }
    };

    if fixed_h + players * MIN_ROW_H <= height {
        render(ui);
    } else {
        egui::ScrollArea::vertical()
            .id_salt("ig_players")
            .max_height(height)
            .show(ui, render);
    }
}

fn render_player_row(ui: &mut Ui, p: &PlayerView, ally: bool, height: f32, imgs: &mut ImageCache) {
    let (card, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
    let bg = if p.me {
        Color32::from_rgba_unmultiplied(ACCENT.r(), ACCENT.g(), ACCENT.b(), 28)
    } else if ally {
        PANEL
    } else {
        Color32::from_rgb(0x2B, 0x20, 0x2F)
    };
    let accent = if p.me { ACCENT } else if ally { ALLY } else { ENEMY };
    ui.painter().rect_filled(card, CornerRadius::same(4), bg);
    ui.painter().rect_filled(
        egui::Rect::from_min_size(card.left_top() + Vec2::new(0.0, 3.0), Vec2::new(2.0, height - 6.0)),
        0,
        accent,
    );

    let portrait = egui::Rect::from_center_size(
        egui::pos2(card.left() + 23.0, card.center().y),
        Vec2::splat(32.0),
    );
    let mut icon_ui = ui.new_child(egui::UiBuilder::new().max_rect(portrait));
    let (champ, icon) = p.champ.as_ref().map_or(("?", ""), |c| (c.name.as_str(), c.icon.as_str()));
    imgs.paint_icon(&mut icon_ui, champ, icon, Vec2::splat(32.0), 4.0, Color32::WHITE);

    let left = portrait.right() + 7.0;
    let right = card.right() - 6.0;
    let top = card.center().y - 20.0;
    let name_y = top + 7.0;
    let stats_y = top + 21.0;
    let tags_y = top + 34.0;
    let painter = ui.painter().with_clip_rect(card);
    let line = |text: String, size, color, width: f32, bold| {
        let font = if bold { strong_font(size) } else { egui::FontId::proportional(size) };
        let mut job = egui::text::LayoutJob::simple_singleline(text, font, color);
        job.wrap.max_rows = 1;
        job.wrap.max_width = width.max(1.0);
        job.wrap.break_anywhere = true;
        painter.layout_job(job)
    };
    let season = if let Some(wr) = p.wr {
        let text = if p.season_games > 0 { format!("{wr}% ({})", p.season_games) } else { format!("{wr}%") };
        Some((text, win_rate_color(wr)))
    } else if p.wins > 0 {
        Some((format!("{}W", p.wins), MUTED))
    } else {
        None
    };
    let mut name_right = right;
    if let Some((text, color)) = &season {
        let galley = line(text.clone(), 10.0, *color, (right - left) * 0.32, false);
        let size = galley.size();
        painter.galley(egui::pos2(right - size.x, name_y - size.y * 0.5), galley, *color);
        name_right -= size.x + 5.0;
    }
    let rank = line(p.rank.clone(), 10.0, tier_color(&p.tier), (name_right - left) * 0.5, true);
    let rank_size = rank.size();
    let gap = if p.rank.is_empty() { 0.0 } else { 5.0 };
    let name = line(p.name.clone(), 12.0, TEXT, name_right - left - rank_size.x - gap, true);
    let name_size = name.size();
    painter.galley(egui::pos2(left, name_y - name_size.y * 0.5), name, TEXT);
    painter.galley(
        egui::pos2(left + name_size.x + gap, name_y - rank_size.y * 0.5 + 0.5),
        rank,
        tier_color(&p.tier),
    );

    let recent = if p.champ_games > 0 {
        let wr = p.champ_wr.map(|w| format!(" · {w}%")).unwrap_or_default();
        let kda = p.kda.map(|k| format!(" · {k:.1} KDA")).unwrap_or_default();
        format!("{} games{wr}{kda}", p.champ_games)
    } else if p.games > 0 {
        format!("Not in last {} games", p.games)
    } else {
        "No recent games".into()
    };
    let dot_count = p.recent.chars().count();
    let dot_step = 6.0_f32.min((right - left).max(1.0) * 0.35 / dot_count.max(1) as f32);
    let stats_w = (right - left) - dot_count as f32 * dot_step - 4.0;
    let champion_record = match (p.champ_season_games, p.champ_season_wr) {
        (Some(games), Some(wr)) => format!("Solo Q · {wr}% WR ({games} games)"),
        (Some(0), _) => "Solo Q · 0 games on champ".into(),
        _ => match p.champ_wr {
            Some(wr) => format!("Recent · {wr}% WR ({} games)", p.champ_games),
            None => "Champion WR unavailable".into(),
        },
    };
    let stats = line(champion_record, 10.0, MUTED, stats_w, false);
    painter.galley(egui::pos2(left, stats_y - stats.size().y * 0.5), stats, MUTED);
    for (i, ch) in p.recent.chars().rev().enumerate() {
        painter.circle_filled(
            egui::pos2(right - (i as f32 + 0.5) * dot_step, stats_y),
            (dot_step * 0.36).min(2.2),
            if ch == 'W' { POS } else { NEG },
        );
    }

    let mut tag_x = left;
    for tag in &p.tags {
        if right - tag_x < 18.0 {
            break;
        }
        let bad = tag.starts_with("First time") || tag.contains("losses in a row");
        let (fill, color) = if bad {
            (Color32::from_rgba_unmultiplied(0xFF, 0x5F, 0x5F, 45), NEG)
        } else {
            (Color32::from_rgba_unmultiplied(0x5F, 0xFF, 0x87, 40), POS)
        };
        let galley = line(tag.clone(), 9.0, color, right - tag_x - 8.0, true);
        let size = galley.size();
        let badge = egui::Rect::from_min_size(egui::pos2(tag_x, tags_y - 6.0), Vec2::new(size.x + 8.0, 12.0));
        painter.rect_filled(badge, 4, fill);
        painter.galley(egui::pos2(tag_x + 4.0, tags_y - size.y * 0.5), galley, color);
        tag_x = badge.right() + 4.0;
    }

    let mut tip = p.name.clone();
    if !p.tag.is_empty() {
        tip.push_str(&format!("#{}", p.tag));
    }
    if !p.lane.is_empty() {
        tip.push_str(&format!(" ({})", p.lane));
    }
    if !p.rank_full.is_empty() {
        let queue = if p.queue == "flex" { " (Flex)" } else { "" };
        tip.push_str(&format!("\n{}{queue}", p.rank_full));
    }
    if let Some((text, _)) = season {
        tip.push_str(&format!("\nRanked season: {text}"));
    }
    if let Some(games) = p.champ_season_games {
        tip.push_str(&format!("\nChampion Solo Queue season: {games} games"));
        if games > 0 && let Some(wr) = p.champ_season_wr {
            tip.push_str(&format!(" · {wr}% WR"));
        }
    }
    tip.push_str(&format!("\nRecent champion games: {recent}"));
    if !p.recent.is_empty() {
        tip.push_str(&format!("\nRecent results: {}", p.recent));
    }
    if !p.tags.is_empty() {
        tip.push_str(&format!("\n{}", p.tags.join(" · ")));
    }
    if let (Some(k), Some(d), Some(a)) = (p.kills, p.deaths, p.assists) {
        tip.push_str(&format!("\nAvg K/D/A: {k:.1} / {d:.1} / {a:.1}"));
    }
    if let Some(m) = p.mastery {
        tip.push_str(&format!("\nMastery: {m} pts"));
    }
    if p.error {
        tip.push_str("\nSome data could not be loaded");
    }
    response.on_hover_text(tip);
}

fn win_rate_color(wr: i32) -> Color32 {
    if wr >= 55 { POS } else if wr <= 45 { NEG } else { MUTED }
}

fn paint_item_icon(ui: &mut Ui, p: &PartView, sz: f32, imgs: &mut ImageCache) {
    let tint = if p.owned {
        Color32::from_rgba_unmultiplied(160, 160, 160, 100)
    } else {
        Color32::WHITE
    };
    let resp = imgs.paint_icon(ui, &p.name, &p.icon, Vec2::splat(sz), 3.0, tint);
    if p.owned {
        let c = resp.rect.center();
        let stroke = Stroke::new(2.0, POS);
        ui.painter().line_segment(
            [egui::pos2(c.x - sz * 0.22, c.y + sz * 0.02), egui::pos2(c.x - sz * 0.04, c.y + sz * 0.20)],
            stroke,
        );
        ui.painter().line_segment(
            [egui::pos2(c.x - sz * 0.04, c.y + sz * 0.20), egui::pos2(c.x + sz * 0.24, c.y - sz * 0.18)],
            stroke,
        );
    }
    let tip = if p.gold > 0 {
        format!("{} · {}g", p.name, p.gold)
    } else {
        p.name.clone()
    };
    resp.on_hover_text(tip);
}

/// Small "Fed 1.6x" / "Behind 0.6x" tag; nothing for near-even enemies.
fn threat_tag(ui: &mut Ui, name: &str, m: f64) {
    use crate::domain::threat::{BEHIND, FED};
    let (text, color, tip) = if m >= FED {
        (
            format!("{name} Fed {m:.1}x"),
            CORAL,
            "Weighted more in your build because they are ahead.",
        )
    } else if m <= BEHIND {
        (
            format!("{name} Behind {m:.1}x"),
            MUTED,
            "Weighted less in your build because they are behind.",
        )
    } else {
        return;
    };
    ui.label(RichText::new(text).size(9.0).color(color)).on_hover_text(tip);
}

fn render_ig_build(ui: &mut Ui, s: &IngameBuildView, imgs: &mut ImageCache) {
    ui.horizontal(|ui| {
        if let Some(c) = &s.champ {
            imgs.paint_icon(ui, &c.name, &c.icon, Vec2::splat(32.0), 5.0, Color32::WHITE);
        }
        ui.vertical(|ui| {
            let cname = s.champ.as_ref().map_or("", |c| c.name.as_str());
            ui.label(strong(format!("{cname} · Lvl {}", s.level)).size(15.0).color(TEXT));
            ui.horizontal(|ui| {
                ui.label(RichText::new(fmt_clock(s.time_secs)).size(10.0).color(MUTED));
                ui.label(strong(format!("{} gold", fmt_k(s.gold))).size(11.5).color(ACCENT))
                    .on_hover_text(format!("{} gold available", s.gold));
            });
        });
        if let Some(k) = &s.keystone {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                imgs.paint_icon(ui, &k.name, &k.icon, Vec2::splat(26.0), 13.0, Color32::WHITE)
                    .on_hover_text(&k.name);
            });
        }
    });

    if let Some(dmg) = &s.damage {
        ui.add_space(4.0);
        render_damage_bar(ui, dmg);
    }

    // Threat tags get their own line (reserved even when empty) so the build table never shifts
    // or gets pushed off the panel.
    ui.allocate_ui_with_layout(
        Vec2::new(ui.available_width(), 12.0),
        Layout::left_to_right(Align::Center).with_main_wrap(true),
        |ui| {
            ui.set_min_height(12.0);
            for (e, _, m) in &s.opponents {
                threat_tag(ui, &e.name, *m);
            }
        },
    );

    if let Some(empty) = &s.empty {
        ui.add_space(6.0);
        ui.label(RichText::new(empty).size(10.5).color(DIM));
        return;
    }

    if !s.core.is_empty() {
        ui.add_space(3.0);
        ui.horizontal(|ui| {
            ui.label(strong("CORE").size(10.0).color(MUTED));
            for (i, p) in s.core.iter().enumerate() {
                if i > 0 {
                    ui.label(RichText::new("›").size(10.0).color(DIM));
                }
                paint_item_icon(ui, p, 24.0, imgs);
            }
        });
    }
    if let Some(next) = &s.next {
        let need = (next.gold - s.gold).max(0);
        ui.add_space(3.0);
        egui::Frame::new()
            .fill(Color32::from_rgba_unmultiplied(CORAL.r(), CORAL.g(), CORAL.b(), 17))
            .stroke(Stroke::new(1.0, CORAL.gamma_multiply(0.5)))
            .corner_radius(CornerRadius::same(5))
            .inner_margin(egui::Margin::symmetric(6, 4))
            .show(ui, |ui| {
                ui.label(strong("NEXT PURCHASE").size(9.0).color(CORAL));
                ui.allocate_ui_with_layout(
                    Vec2::new(ui.available_width(), 17.0),
                    Layout::right_to_left(Align::Center),
                    |ui| {
                        let (cost, color) = if need > 0 {
                            (format!("{} gold more", fmt_k(need)), CORAL)
                        } else {
                            ("Affordable".into(), POS)
                        };
                        ui.label(strong(cost).size(10.5).color(color));
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            ui.add(egui::Label::new(strong(&next.name).size(12.0).color(TEXT)).truncate())
                                .on_hover_text(format!("{} · {} gold", next.name, next.gold));
                        });
                    },
                );
            });
    }

    let opp_cols: Vec<_> = s.opponents.iter().take(4).collect();
    for sec in &s.sections {
        ui.add_space(4.0);
        let is_next = sec.state == "next";
        let bg = if is_next {
            Color32::from_rgba_unmultiplied(CORAL.r(), CORAL.g(), CORAL.b(), 18)
        } else {
            Color32::TRANSPARENT
        };
        let stroke = if is_next {
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(CORAL.r(), CORAL.g(), CORAL.b(), 140))
        } else {
            Stroke::NONE
        };
        egui::Frame::new()
            .fill(bg)
            .stroke(stroke)
            .corner_radius(CornerRadius::same(4))
            .inner_margin(egui::Margin::symmetric(4, 2))
            .show(ui, |ui| {
                let col_w = (ui.available_width() * 0.105).clamp(18.0, 28.0);
                let total_w = col_w + 3.0;
                let title = if is_next {
                    format!("{} · NEXT", sec.title.to_uppercase())
                } else {
                    sec.title.to_uppercase()
                };
                ui.horizontal(|ui| {
                    ui.label(
                        strong(title)
                            .size(10.0)
                            .color(if is_next { CORAL } else { MUTED }),
                    );
                    if !opp_cols.is_empty() && sec.options.iter().any(|o| !o.vs.is_empty()) {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.allocate_space(Vec2::new(total_w, 16.0));
                            for (e, lane, _) in opp_cols.iter().rev() {
                                let (r, resp) = ui.allocate_exact_size(Vec2::new(col_w, 16.0), Sense::hover());
                                let ico_r = egui::Rect::from_center_size(r.center(), Vec2::splat(16.0));
                                let mut sub = ui.new_child(
                                    egui::UiBuilder::new().max_rect(ico_r).layout(Layout::top_down(Align::Min)),
                                );
                                imgs.paint_icon(&mut sub, &e.name, &e.icon, Vec2::splat(16.0), 4.0, Color32::WHITE);
                                resp.on_hover_text(format!("{} ({lane})", e.name));
                            }
                        });
                    }
                });
                for o in &sec.options {
                    ui.horizontal(|ui| {
                        for p in &o.parts {
                            paint_item_icon(ui, p, 22.0, imgs);
                        }
                        ui.label(strong(format!("{:.1}%", o.wr)).size(10.5).color(TEXT));
                        if o.yours {
                            ui.label(RichText::new("YOURS").size(8.5).strong().color(POS));
                        }
                        if o.has_vs {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let col = if o.matchup >= 0.3 {
                                    POS
                                } else if o.matchup <= -0.3 {
                                    NEG
                                } else {
                                    DIM
                                };
                                let txt = if o.matchup.abs() < 0.3 {
                                    "±0".into()
                                } else {
                                    fmt_signed(o.matchup, 1)
                                };
                                ui.add_sized([total_w, 20.0], egui::Label::new(strong(txt).size(10.5).color(col)).halign(Align::Center));
                                for (e, _, _) in opp_cols.iter().rev() {
                                    if let Some(v) = o.vs.iter().find(|v| v.champ.id == e.id) {
                                        let vc = if v.weighted >= 0.05 {
                                            POS
                                        } else if v.weighted <= -0.05 {
                                            NEG
                                        } else {
                                            DIM
                                        };
                                        ui.add_sized(
                                            [col_w, 20.0],
                                            egui::Label::new(RichText::new(fmt_signed(v.weighted, 1)).size(9.5).color(vc)).halign(Align::Center),
                                        )
                                        .on_hover_text(format!(
                                            "{} ({}): {} of this option's edge",
                                            v.champ.name,
                                            v.lane,
                                            fmt_signed(v.weighted, 1)
                                        ));
                                    } else {
                                        ui.add_sized([col_w, 20.0], egui::Label::new(RichText::new("·").size(9.5).color(DIM)).halign(Align::Center));
                                    }
                                }
                            });
                        }
                    });
                }
            });
    }

    if !s.skill_order.is_empty() {
        ui.add_space(5.0);
        ui.label(strong("SKILLS").size(10.0).color(MUTED));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let count = s.skill_order.chars().take(15).count();
            let tile_w = ((ui.available_width() + 2.0) / count as f32 - 2.0).clamp(8.0, 18.0);
            for (i, ch) in s.skill_order.chars().take(15).enumerate() {
                let lvl = i as i32 + 1;
                let (bg, fg) = if ch == 'R' {
                    (ACCENT, BG)
                } else if lvl < s.level {
                    (BG2, DIM)
                } else {
                    (RAISED, TEXT)
                };
                let (rect, _) = ui.allocate_exact_size(Vec2::new(tile_w, 16.0), Sense::hover());
                ui.painter().rect_filled(rect, CornerRadius::same(2), bg);
                if lvl == s.level {
                    ui.painter().rect_stroke(rect, CornerRadius::same(2), Stroke::new(1.0, TEXT), egui::StrokeKind::Inside);
                }
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    ch,
                    strong_font(9.0),
                    fg,
                );
            }
        });
    }

    if !opp_cols.is_empty() {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Δ vs").size(9.0).color(DIM));
            for (e, lane, _) in &opp_cols {
                imgs.paint_icon(ui, &e.name, &e.icon, Vec2::splat(14.0), 3.0, Color32::WHITE)
                    .on_hover_text(format!("{} ({lane})", e.name));
            }
            ui.label(RichText::new("· from before the game").size(9.0).color(DIM));
        });
    }
}
