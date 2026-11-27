use crate::highlight::{Engine, Span};
use crate::theme::Theme;
use eframe::egui::{
    scroll_area::ScrollBarVisibility, text::LayoutJob, Align, Color32, CornerRadius, CursorIcon,
    FontId, Id, Pos2, Rect, RichText, ScrollArea, Sense, Stroke, TextFormat, Ui, Vec2,
};
use similar::{DiffTag, TextDiff};

#[derive(Debug, Clone, Copy, Default)]
pub struct PaneScroll {
    pub left: f32,
    pub right: f32,
    pub inline: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    Context,
    Delete,
    Insert,
}

#[derive(Debug, Clone)]
pub struct LineCell {
    pub no: usize,
    pub spans: Vec<Span>,
    pub kind: LineKind,
}

#[derive(Debug, Clone)]
pub enum DiffRow {
    Both { left: LineCell, right: LineCell },
    LeftOnly { left: LineCell },
    RightOnly { right: LineCell },
}

#[derive(Debug, Clone)]
pub struct DiffDoc {
    pub rows: Vec<DiffRow>,
    left_widest_row: Option<usize>,
    right_widest_row: Option<usize>,
    inline_widest_row: Option<usize>,
    cached_widths: Option<(f32, f32, f32)>,
}

impl DiffDoc {
    pub fn build(
        original: &str,
        modified: &str,
        path: &str,
        theme: &Theme,
        engine: &Engine,
    ) -> Self {
        let old_lines = split_lines(original);
        let new_lines = split_lines(modified);
        let old_hi = engine.highlight(path, original, &theme.tokens);
        let new_hi = engine.highlight(path, modified, &theme.tokens);

        let old_spans = pad_spans(old_hi, old_lines.len(), theme.tokens.default.color);
        let new_spans = pad_spans(new_hi, new_lines.len(), theme.tokens.default.color);

        let diff = TextDiff::from_lines(original, modified);
        let mut rows = Vec::new();

        for op in diff.ops() {
            let old_range = op.old_range();
            let new_range = op.new_range();
            match op.tag() {
                DiffTag::Equal => {
                    for (oi, ni) in old_range.zip(new_range) {
                        rows.push(DiffRow::Both {
                            left: cell(oi, &old_spans, LineKind::Context),
                            right: cell(ni, &new_spans, LineKind::Context),
                        });
                    }
                }
                DiffTag::Delete => {
                    for oi in old_range {
                        rows.push(DiffRow::LeftOnly {
                            left: cell(oi, &old_spans, LineKind::Delete),
                        });
                    }
                }
                DiffTag::Insert => {
                    for ni in new_range {
                        rows.push(DiffRow::RightOnly {
                            right: cell(ni, &new_spans, LineKind::Insert),
                        });
                    }
                }
                DiffTag::Replace => {
                    let olds: Vec<usize> = old_range.collect();
                    let news: Vec<usize> = new_range.collect();
                    let n = olds.len().max(news.len());
                    for i in 0..n {
                        match (olds.get(i).copied(), news.get(i).copied()) {
                            (Some(oi), Some(ni)) => rows.push(DiffRow::Both {
                                left: cell(oi, &old_spans, LineKind::Delete),
                                right: cell(ni, &new_spans, LineKind::Insert),
                            }),
                            (Some(oi), None) => rows.push(DiffRow::LeftOnly {
                                left: cell(oi, &old_spans, LineKind::Delete),
                            }),
                            (None, Some(ni)) => rows.push(DiffRow::RightOnly {
                                right: cell(ni, &new_spans, LineKind::Insert),
                            }),
                            (None, None) => {}
                        }
                    }
                }
            }
        }

        let (left_widest_row, right_widest_row, inline_widest_row) = find_widest_rows(&rows);

        Self {
            rows,
            left_widest_row,
            right_widest_row,
            inline_widest_row,
            cached_widths: None,
        }
    }

    pub fn hunk_starts(&self) -> Vec<usize> {
        let mut out = Vec::new();
        let mut in_hunk = false;
        for (i, row) in self.rows.iter().enumerate() {
            let (del, ins) = row_lanes(row);
            let changed = del || ins;
            if changed && !in_hunk {
                out.push(i);
            }
            in_hunk = changed;
        }
        out
    }
}

fn find_widest_rows(rows: &[DiffRow]) -> (Option<usize>, Option<usize>, Option<usize>) {
    let mut left_best: Option<(usize, usize)> = None;
    let mut right_best: Option<(usize, usize)> = None;
    let mut inline_best: Option<(usize, usize)> = None;

    for (i, row) in rows.iter().enumerate() {
        let (left_cell, right_cell, inline_cell) = match row {
            DiffRow::Both { left, right } => (Some(left), Some(right), Some(right)),
            DiffRow::LeftOnly { left } => (Some(left), None, Some(left)),
            DiffRow::RightOnly { right } => (None, Some(right), Some(right)),
        };
        if let Some(c) = left_cell {
            let cols = cell_visual_cols(c);
            if left_best.is_none_or(|(_, best)| cols > best) {
                left_best = Some((i, cols));
            }
        }
        if let Some(c) = right_cell {
            let cols = cell_visual_cols(c);
            if right_best.is_none_or(|(_, best)| cols > best) {
                right_best = Some((i, cols));
            }
        }
        if let Some(c) = inline_cell {
            let cols = cell_visual_cols(c);
            if inline_best.is_none_or(|(_, best)| cols > best) {
                inline_best = Some((i, cols));
            }
        }
    }

    (
        left_best.map(|(i, _)| i),
        right_best.map(|(i, _)| i),
        inline_best.map(|(i, _)| i),
    )
}

fn cell_visual_cols(cell: &LineCell) -> usize {
    cell.spans
        .iter()
        .map(|s| {
            s.text.chars().fold(0usize, |acc, ch| {
                if ch == '\t' {
                    acc + 4
                } else if ch.is_ascii() {
                    acc + 1
                } else {
                    acc + 2
                }
            })
        })
        .sum()
}

pub fn jump_to_row(ctx: &eframe::egui::Context, row: usize) {
    let y = row as f32 * ROW_H;
    ctx.data_mut(|d| d.insert_temp(Id::new("diff_scroll_jump"), y));
    ctx.request_repaint();
}

fn cell(idx: usize, spans: &[Vec<Span>], kind: LineKind) -> LineCell {
    LineCell {
        no: idx + 1,
        spans: spans.get(idx).cloned().unwrap_or_default(),
        kind,
    }
}

fn pad_spans(mut hi: Vec<Vec<Span>>, n: usize, fallback: Color32) -> Vec<Vec<Span>> {
    if hi.len() < n {
        hi.resize_with(n, || {
            vec![Span {
                text: String::new(),
                color: fallback,
                italics: false,
                strong: false,
            }]
        });
    }
    hi
}

pub fn split_lines(s: &str) -> Vec<&str> {
    if s.is_empty() {
        return Vec::new();
    }
    let mut v: Vec<&str> = s.split('\n').collect();
    if s.ends_with('\n') {
        v.pop();
    }
    v
}

const ROW_H: f32 = 20.0;
const GUTTER_PAD: f32 = 8.0;
const FONT_SIZE: f32 = 13.0;
const RULER_W: f32 = 16.0;
const HBAR_H: f32 = 13.0;
const CODE_PAD_LEFT: f32 = 6.0;
const CODE_PAD_RIGHT: f32 = 16.0;
const HBAR_EPSILON: f32 = 0.5;

pub fn show(
    ui: &mut Ui,
    doc: &mut DiffDoc,
    theme: &Theme,
    side_by_side: bool,
    split_ratio: &mut f32,
    scroll: &mut PaneScroll,
) {
    if doc.rows.is_empty() {
        ui.centered_and_justified(|ui| {
            ui.label(
                RichText::new("No differences")
                    .color(theme.text_muted)
                    .size(14.0),
            );
        });
        return;
    }

    let max_no = doc
        .rows
        .iter()
        .flat_map(|r| match r {
            DiffRow::Both { left, right } => [left.no, right.no],
            DiffRow::LeftOnly { left } => [left.no, left.no],
            DiffRow::RightOnly { right } => [right.no, right.no],
        })
        .max()
        .unwrap_or(1);
    let gutter_w =
        ((max_no.to_string().len() as f32) * FONT_SIZE * 0.65 + GUTTER_PAD * 2.0).max(36.0);

    let (mut left_content_w, mut right_content_w, mut inline_content_w) =
        measure_content_widths(ui, doc, theme);

    let total_h = doc.rows.len() as f32 * ROW_H + 8.0;
    let avail = ui.available_size();
    let pane_w = (avail.x - RULER_W).max(40.0);
    let ratio = *split_ratio;

    let (left_pane_w, right_pane_w) = if side_by_side {
        let lw = pane_w * ratio;
        (lw, (pane_w - lw).max(1.0))
    } else {
        (pane_w, 0.0)
    };
    let left_code_w = (left_pane_w - gutter_w).max(1.0);
    let right_code_w = (right_pane_w - gutter_w).max(1.0);
    let inline_code_w = (pane_w - gutter_w).max(1.0);

    let left_max_scroll = max_scroll_x(left_content_w, left_code_w);
    let right_max_scroll = max_scroll_x(right_content_w, right_code_w);
    let inline_max_scroll = max_scroll_x(inline_content_w, inline_code_w);

    scroll.left = scroll.left.clamp(0.0, left_max_scroll);
    scroll.right = scroll.right.clamp(0.0, right_max_scroll);
    scroll.inline = scroll.inline.clamp(0.0, inline_max_scroll);

    let show_left_hbar = side_by_side && left_max_scroll > 0.0;
    let show_right_hbar = side_by_side && right_max_scroll > 0.0;
    let show_inline_hbar = !side_by_side && inline_max_scroll > 0.0;
    let any_hbar = show_left_hbar || show_right_hbar || show_inline_hbar;
    let hbar_h = if any_hbar { HBAR_H } else { 0.0 };
    let code_area_h = (avail.y - hbar_h).max(20.0);

    // Handle trackpad horizontal scroll and Shift+wheel for whichever pane is hovered.
    let origin_guess = ui.cursor().min;
    let (hover_pos, scroll_delta, shift) = ui.input(|i| {
        (
            i.pointer.hover_pos(),
            i.smooth_scroll_delta,
            i.modifiers.shift,
        )
    });
    let mut disable_vscroll = false;
    if let Some(pos) = hover_pos {
        let target = if side_by_side {
            let left_zone = Rect::from_min_size(origin_guess, Vec2::new(left_pane_w, code_area_h));
            let right_zone = Rect::from_min_size(
                Pos2::new(origin_guess.x + left_pane_w, origin_guess.y),
                Vec2::new(right_pane_w, code_area_h),
            );
            if left_zone.contains(pos) {
                Some((&mut scroll.left, left_max_scroll))
            } else if right_zone.contains(pos) {
                Some((&mut scroll.right, right_max_scroll))
            } else {
                None
            }
        } else {
            let inline_zone = Rect::from_min_size(origin_guess, Vec2::new(pane_w, code_area_h));
            if inline_zone.contains(pos) {
                Some((&mut scroll.inline, inline_max_scroll))
            } else {
                None
            }
        };

        if let Some((target_scroll, max_s)) = target {
            if max_s > 0.0 {
                let mut h_delta = scroll_delta.x;
                if shift && (scroll_delta.x != 0.0 || scroll_delta.y != 0.0) {
                    if h_delta == 0.0 {
                        h_delta = scroll_delta.y;
                    }
                    disable_vscroll = true;
                }
                if h_delta != 0.0 {
                    *target_scroll = (*target_scroll - h_delta).clamp(0.0, max_s);
                    ui.ctx().request_repaint();
                }
            }
        }
    }

    let jump_id = Id::new("diff_scroll_jump");
    let jump_y = ui.ctx().data_mut(|d| d.remove_temp::<f32>(jump_id));

    ui.spacing_mut().item_spacing = Vec2::ZERO;
    ui.horizontal(|ui| {
        let mut offset_y = 0.0;
        let mut view_h = code_area_h;
        let mut content_h = total_h;
        let mut inner_rect = Rect::NOTHING;

        ui.allocate_ui(Vec2::new(pane_w, avail.y), |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            ui.vertical(|ui| {
                ui.allocate_ui(Vec2::new(pane_w, code_area_h), |ui| {
                    let mut area = ScrollArea::new([false, !disable_vscroll])
                        .auto_shrink([false, false])
                        .id_salt("diff_scroll")
                        .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden);
                    if let Some(y) = jump_y {
                        area = area.vertical_scroll_offset(y);
                    }
                    let out = area.show_viewport(ui, |ui, viewport| {
                        ui.set_width(pane_w);
                        ui.set_height(total_h.max(code_area_h));

                        let start = ((viewport.min.y / ROW_H).floor() as usize).saturating_sub(2);
                        let end =
                            (((viewport.max.y / ROW_H).ceil() as usize) + 2).min(doc.rows.len());
                        if start >= end {
                            return;
                        }

                        let origin = ui.max_rect().min;
                        let width = ui.max_rect().width();

                        for i in start..end {
                            let y = origin.y + i as f32 * ROW_H;
                            let row_rect = Rect::from_min_size(
                                Pos2::new(origin.x, y),
                                Vec2::new(width, ROW_H),
                            );
                            if side_by_side {
                                let split_x = origin.x + width * ratio;
                                let (lw, rw) = paint_row_side_by_side(
                                    ui,
                                    row_rect,
                                    &doc.rows[i],
                                    theme,
                                    split_x,
                                    gutter_w,
                                    scroll.left,
                                    scroll.right,
                                );
                                left_content_w = left_content_w.max(lw);
                                right_content_w = right_content_w.max(rw);
                            } else {
                                let iw = paint_row_inline(
                                    ui,
                                    row_rect,
                                    &doc.rows[i],
                                    theme,
                                    gutter_w,
                                    scroll.inline,
                                );
                                inline_content_w = inline_content_w.max(iw);
                            }
                        }
                    });
                    offset_y = out.state.offset.y;
                    view_h = out.inner_rect.height();
                    content_h = out.content_size.y.max(total_h);
                    inner_rect = out.inner_rect;
                });

                if any_hbar {
                    let (_, bar_rect) = ui.allocate_space(Vec2::new(pane_w, hbar_h));
                    if side_by_side {
                        let mid = bar_rect.min.x + pane_w * ratio;
                        let left_bar = Rect::from_min_max(bar_rect.min, Pos2::new(mid, bar_rect.max.y));
                        let right_bar = Rect::from_min_max(Pos2::new(mid, bar_rect.min.y), bar_rect.max);

                        paint_pane_hbar(
                            ui,
                            left_bar,
                            gutter_w,
                            show_left_hbar,
                            left_code_w,
                            left_content_w,
                            &mut scroll.left,
                            theme,
                            Id::new("diff_hbar_left"),
                        );
                        paint_pane_hbar(
                            ui,
                            right_bar,
                            gutter_w,
                            show_right_hbar,
                            right_code_w,
                            right_content_w,
                            &mut scroll.right,
                            theme,
                            Id::new("diff_hbar_right"),
                        );
                        ui.painter().line_segment(
                            [Pos2::new(mid, bar_rect.min.y), Pos2::new(mid, bar_rect.max.y)],
                            Stroke::new(1.0, theme.border),
                        );
                    } else {
                        paint_pane_hbar(
                            ui,
                            bar_rect,
                            gutter_w,
                            show_inline_hbar,
                            inline_code_w,
                            inline_content_w,
                            &mut scroll.inline,
                            theme,
                            Id::new("diff_hbar_inline"),
                        );
                    }
                }
            });
        });

        // Update cached widths if any visible row measured wider than the heuristic max row.
        let new_widths = (left_content_w, right_content_w, inline_content_w);
        if doc.cached_widths != Some(new_widths) {
            doc.cached_widths = Some(new_widths);
            ui.ctx().request_repaint();
        }

        if side_by_side && inner_rect.width() > 80.0 {
            let mid = inner_rect.min.x + inner_rect.width() * *split_ratio;
            let handle = Rect::from_center_size(
                Pos2::new(mid, inner_rect.center().y),
                Vec2::new(8.0, inner_rect.height()),
            );
            let resp = ui.interact(handle, ui.id().with("diff_split"), Sense::click_and_drag());
            if resp.hovered() || resp.dragged() {
                ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
                ui.painter().line_segment(
                    [
                        Pos2::new(mid, inner_rect.min.y),
                        Pos2::new(mid, inner_rect.max.y),
                    ],
                    Stroke::new(2.0, theme.accent),
                );
            }
            if resp.double_clicked() {
                *split_ratio = 0.5;
                crate::config::set_split_ratio(0.5);
            } else if resp.dragged() {
                if let Some(pos) = resp.interact_pointer_pos() {
                    *split_ratio =
                        ((pos.x - inner_rect.min.x) / inner_rect.width()).clamp(0.2, 0.8);
                }
            } else if resp.drag_stopped() {
                crate::config::set_split_ratio(*split_ratio);
            }
        }

        ui.allocate_ui(Vec2::new(RULER_W, avail.y), |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            ui.vertical(|ui| {
                let (ruler, resp) =
                    ui.allocate_exact_size(Vec2::new(RULER_W, code_area_h), Sense::click_and_drag());
                paint_overview(ui, ruler, doc, theme, offset_y, view_h, content_h);

                if resp.clicked() || resp.dragged() {
                    if let Some(pos) = resp.interact_pointer_pos() {
                        let frac = ((pos.y - ruler.min.y) / ruler.height().max(1.0)).clamp(0.0, 1.0);
                        let max_off = (content_h - view_h).max(0.0);
                        let target = (frac * content_h - view_h * 0.5).clamp(0.0, max_off);
                        ui.ctx().data_mut(|d| d.insert_temp(jump_id, target));
                        ui.ctx().request_repaint();
                    }
                }

                if any_hbar {
                    let (corner, _) =
                        ui.allocate_exact_size(Vec2::new(RULER_W, hbar_h), Sense::hover());
                    ui.painter().rect_filled(corner, 0.0, theme.bg_panel);
                    ui.painter().line_segment(
                        [corner.left_top(), corner.left_bottom()],
                        Stroke::new(1.0, theme.border),
                    );
                    ui.painter().line_segment(
                        [corner.left_top(), corner.right_top()],
                        Stroke::new(1.0, theme.border),
                    );
                }
            });
        });
    });
}

fn max_scroll_x(content_w: f32, view_w: f32) -> f32 {
    let diff = content_w - view_w;
    if diff > HBAR_EPSILON {
        diff
    } else {
        0.0
    }
}

fn measure_content_widths(ui: &Ui, doc: &mut DiffDoc, theme: &Theme) -> (f32, f32, f32) {
    if let Some(cached) = doc.cached_widths {
        return cached;
    }
    let measure = |cell: Option<&LineCell>| -> f32 {
        let Some(c) = cell else {
            return 0.0;
        };
        let job = build_code_job(c, theme);
        let galley = ui.ctx().fonts_mut(|f| f.layout_job(job));
        galley.size().x + CODE_PAD_LEFT + CODE_PAD_RIGHT
    };

    let left_w = measure(doc.left_widest_row.and_then(|i| match &doc.rows[i] {
        DiffRow::Both { left, .. } | DiffRow::LeftOnly { left } => Some(left),
        DiffRow::RightOnly { .. } => None,
    }));
    let right_w = measure(doc.right_widest_row.and_then(|i| match &doc.rows[i] {
        DiffRow::Both { right, .. } | DiffRow::RightOnly { right } => Some(right),
        DiffRow::LeftOnly { .. } => None,
    }));
    let inline_w = measure(doc.inline_widest_row.and_then(|i| match &doc.rows[i] {
        DiffRow::Both { right, .. } | DiffRow::RightOnly { right } => Some(right),
        DiffRow::LeftOnly { left } => Some(left),
    }));

    let widths = (left_w, right_w, inline_w);
    doc.cached_widths = Some(widths);
    widths
}

fn hbar_thumb_geometry(
    track: Rect,
    view_w: f32,
    content_w: f32,
    scroll_x: f32,
) -> (f32, f32, f32, f32) {
    let pad_x = 2.0;
    let usable_w = (track.width() - pad_x * 2.0).max(1.0);
    let max_scroll = max_scroll_x(content_w, view_w);
    let thumb_w = ((view_w / content_w.max(1.0)) * usable_w).clamp(24.0_f32.min(usable_w), usable_w);
    let travel = (usable_w - thumb_w).max(0.0);
    let frac = if max_scroll > 0.0 {
        (scroll_x / max_scroll).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let thumb_x = track.min.x + pad_x + frac * travel;
    (thumb_x, thumb_w, travel, pad_x)
}

#[allow(clippy::too_many_arguments)]
fn paint_pane_hbar(
    ui: &mut Ui,
    bar_rect: Rect,
    gutter_w: f32,
    visible: bool,
    view_w: f32,
    content_w: f32,
    scroll_x: &mut f32,
    theme: &Theme,
    id: Id,
) {
    let gutter_end = (bar_rect.min.x + gutter_w).min(bar_rect.max.x);
    let gutter_rect = Rect::from_min_max(bar_rect.min, Pos2::new(gutter_end, bar_rect.max.y));
    let track = Rect::from_min_max(Pos2::new(gutter_end, bar_rect.min.y), bar_rect.max);

    ui.painter().rect_filled(gutter_rect, 0.0, theme.bg_panel);

    if !visible || track.width() <= 4.0 {
        ui.painter().rect_filled(track, 0.0, theme.editor_bg);
        return;
    }

    let max_scroll = max_scroll_x(content_w, view_w);
    *scroll_x = scroll_x.clamp(0.0, max_scroll);

    let (thumb_x, thumb_w, travel, pad_x) = hbar_thumb_geometry(track, view_w, content_w, *scroll_x);
    let pad_y = 2.5;
    let thumb_h = (track.height() - pad_y * 2.0).max(4.0);
    let hit_thumb = Rect::from_min_size(
        Pos2::new(thumb_x, track.min.y + pad_y),
        Vec2::new(thumb_w, thumb_h),
    );

    let grab_id = id.with("grab");
    let resp = ui.interact(track, id, Sense::click_and_drag());

    if resp.drag_started() {
        if let Some(pos) = resp.interact_pointer_pos() {
            if hit_thumb.expand(2.0).contains(pos) {
                let offset = pos.x - thumb_x;
                ui.ctx().data_mut(|d| d.insert_temp(grab_id, offset));
            } else {
                let offset = thumb_w * 0.5;
                ui.ctx().data_mut(|d| d.insert_temp(grab_id, offset));
                if travel > 0.0 {
                    let frac = ((pos.x - offset - (track.min.x + pad_x)) / travel).clamp(0.0, 1.0);
                    *scroll_x = frac * max_scroll;
                }
            }
        }
    } else if resp.dragged() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let offset = ui
                .ctx()
                .data(|d| d.get_temp::<f32>(grab_id))
                .unwrap_or(thumb_w * 0.5);
            if travel > 0.0 {
                let frac = ((pos.x - offset - (track.min.x + pad_x)) / travel).clamp(0.0, 1.0);
                *scroll_x = frac * max_scroll;
            }
        }
    } else if resp.drag_stopped() {
        ui.ctx().data_mut(|d| {
            d.remove_temp::<f32>(grab_id);
        });
    } else if resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            if !hit_thumb.contains(pos) && travel > 0.0 {
                let offset = thumb_w * 0.5;
                let frac = ((pos.x - offset - (track.min.x + pad_x)) / travel).clamp(0.0, 1.0);
                *scroll_x = frac * max_scroll;
            }
        }
    }

    let (thumb_x, thumb_w, _, _) = hbar_thumb_geometry(track, view_w, content_w, *scroll_x);
    let thumb = Rect::from_min_size(
        Pos2::new(thumb_x, track.min.y + pad_y),
        Vec2::new(thumb_w, thumb_h),
    );

    ui.painter().rect_filled(track, 0.0, theme.bg_panel);
    ui.painter().line_segment(
        [bar_rect.left_top(), bar_rect.right_top()],
        Stroke::new(1.0, theme.border),
    );

    let active = resp.hovered() || resp.dragged();
    let thumb_color = if resp.dragged() {
        theme.accent
    } else if active {
        crate::theme::with_alpha(theme.text_muted, 210)
    } else {
        crate::theme::with_alpha(theme.text_muted, 130)
    };
    ui.painter()
        .rect_filled(thumb, CornerRadius::same(4), thumb_color);
}

fn paint_overview(
    ui: &mut Ui,
    ruler: Rect,
    doc: &DiffDoc,
    theme: &Theme,
    offset_y: f32,
    view_h: f32,
    content_h: f32,
) {
    ui.painter().rect_filled(ruler, 0.0, theme.bg_panel);
    ui.painter().line_segment(
        [ruler.left_top(), ruler.left_bottom()],
        Stroke::new(1.0, theme.border),
    );

    let n = doc.rows.len().max(1) as f32;
    let h = ruler.height().max(1.0);
    let tick_h = (h / n).max(2.0);
    let mid = ruler.center().x;

    for (i, row) in doc.rows.iter().enumerate() {
        let (del, ins) = row_lanes(row);
        if !del && !ins {
            continue;
        }
        let y = ruler.min.y + (i as f32 / n) * h;
        let y1 = (y + tick_h).min(ruler.max.y);
        if del {
            ui.painter().rect_filled(
                Rect::from_min_max(Pos2::new(ruler.min.x + 1.0, y), Pos2::new(mid, y1)),
                0.0,
                theme.status_deleted,
            );
        }
        if ins {
            ui.painter().rect_filled(
                Rect::from_min_max(Pos2::new(mid, y), Pos2::new(ruler.max.x - 1.0, y1)),
                0.0,
                theme.status_added,
            );
        }
    }

    let max_off = (content_h - view_h).max(0.0);
    if max_off > 0.0 && view_h > 0.0 {
        let thumb_h = ((view_h / content_h) * h).clamp(18.0, h);
        let travel = h - thumb_h;
        let thumb_y = ruler.min.y + (offset_y / max_off) * travel;
        let thumb = Rect::from_min_size(
            Pos2::new(ruler.min.x + 1.0, thumb_y),
            Vec2::new((RULER_W - 2.0).max(4.0), thumb_h),
        );
        ui.painter()
            .rect_filled(thumb, 2.0, crate::theme::with_alpha(theme.text_muted, 140));
    }
}

fn row_lanes(row: &DiffRow) -> (bool, bool) {
    match row {
        DiffRow::Both { left, right } => (
            left.kind == LineKind::Delete,
            right.kind == LineKind::Insert,
        ),
        DiffRow::LeftOnly { left } => (left.kind == LineKind::Delete, false),
        DiffRow::RightOnly { right } => (false, right.kind == LineKind::Insert),
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_row_side_by_side(
    ui: &mut Ui,
    rect: Rect,
    row: &DiffRow,
    theme: &Theme,
    split_x: f32,
    gutter_w: f32,
    left_scroll_x: f32,
    right_scroll_x: f32,
) -> (f32, f32) {
    let left = Rect::from_min_max(rect.min, Pos2::new(split_x, rect.max.y));
    let right = Rect::from_min_max(Pos2::new(split_x, rect.min.y), rect.max);
    let widths = match row {
        DiffRow::Both { left: l, right: r } => (
            paint_cell(ui, left, Some(l), theme, gutter_w, left_scroll_x),
            paint_cell(ui, right, Some(r), theme, gutter_w, right_scroll_x),
        ),
        DiffRow::LeftOnly { left: l } => (
            paint_cell(ui, left, Some(l), theme, gutter_w, left_scroll_x),
            paint_cell(ui, right, None, theme, gutter_w, right_scroll_x),
        ),
        DiffRow::RightOnly { right: r } => (
            paint_cell(ui, left, None, theme, gutter_w, left_scroll_x),
            paint_cell(ui, right, Some(r), theme, gutter_w, right_scroll_x),
        ),
    };
    ui.painter().line_segment(
        [Pos2::new(split_x, rect.min.y), Pos2::new(split_x, rect.max.y)],
        Stroke::new(1.0, theme.border),
    );
    widths
}

fn paint_row_inline(
    ui: &mut Ui,
    rect: Rect,
    row: &DiffRow,
    theme: &Theme,
    gutter_w: f32,
    scroll_x: f32,
) -> f32 {
    match row {
        DiffRow::Both { right, .. } => paint_cell(ui, rect, Some(right), theme, gutter_w, scroll_x),
        DiffRow::LeftOnly { left } => paint_cell(ui, rect, Some(left), theme, gutter_w, scroll_x),
        DiffRow::RightOnly { right } => {
            paint_cell(ui, rect, Some(right), theme, gutter_w, scroll_x)
        }
    }
}

fn build_code_job(cell: &LineCell, theme: &Theme) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;
    job.wrap.break_anywhere = false;

    let prefix = match cell.kind {
        LineKind::Delete => "-",
        LineKind::Insert => "+",
        LineKind::Context => " ",
    };
    let pcol = match cell.kind {
        LineKind::Delete => theme.status_deleted,
        LineKind::Insert => theme.status_added,
        LineKind::Context => theme.text_muted,
    };
    job.append(
        prefix,
        0.0,
        TextFormat {
            font_id: FontId::monospace(FONT_SIZE),
            color: pcol,
            valign: Align::Center,
            ..Default::default()
        },
    );
    job.append(
        " ",
        0.0,
        TextFormat {
            font_id: FontId::monospace(FONT_SIZE),
            color: theme.text_muted,
            valign: Align::Center,
            ..Default::default()
        },
    );
    if cell.spans.is_empty() {
        job.append(
            " ",
            0.0,
            TextFormat {
                font_id: FontId::monospace(FONT_SIZE),
                color: theme.editor_fg,
                valign: Align::Center,
                ..Default::default()
            },
        );
    } else {
        for span in &cell.spans {
            let mut fmt = TextFormat {
                font_id: FontId::monospace(FONT_SIZE),
                color: span.color,
                valign: Align::Center,
                italics: span.italics,
                ..Default::default()
            };
            if span.strong {
                // FontId doesn't carry weight for default fonts; color is enough.
                fmt.color = span.color;
            }
            job.append(&span.text, 0.0, fmt);
        }
    }
    job
}

fn paint_cell(
    ui: &mut Ui,
    rect: Rect,
    cell: Option<&LineCell>,
    theme: &Theme,
    gutter_w: f32,
    scroll_x: f32,
) -> f32 {
    let bg = match cell.map(|c| c.kind) {
        Some(LineKind::Delete) => theme.removed_line,
        Some(LineKind::Insert) => theme.inserted_line,
        _ => theme.editor_bg,
    };
    ui.painter().rect_filled(rect, 0.0, bg);

    let gutter_end = (rect.min.x + gutter_w).min(rect.max.x);
    let gutter = Rect::from_min_max(rect.min, Pos2::new(gutter_end, rect.max.y));
    let code_rect = Rect::from_min_max(Pos2::new(gutter_end, rect.min.y), rect.max);

    ui.painter().rect_filled(gutter, 0.0, theme.bg_panel);
    if let Some(kind) = cell.map(|c| c.kind) {
        let mark = match kind {
            LineKind::Delete => Some(theme.status_deleted),
            LineKind::Insert => Some(theme.status_added),
            LineKind::Context => None,
        };
        if let Some(color) = mark {
            let stripe =
                Rect::from_min_max(Pos2::new(gutter.max.x - 3.0, gutter.min.y), gutter.max);
            ui.painter().rect_filled(stripe, 0.0, color);
        }
    }

    let text_y = rect.min.y + (ROW_H - FONT_SIZE) * 0.35;

    let mut measured_w = 0.0;
    if let Some(cell) = cell {
        // Right-align line number inside the pinned gutter.
        let mut num_job = LayoutJob::default();
        num_job.wrap.max_width = f32::INFINITY;
        num_job.append(
            &cell.no.to_string(),
            0.0,
            TextFormat {
                font_id: FontId::monospace(FONT_SIZE),
                color: theme.line_number,
                valign: Align::Center,
                ..Default::default()
            },
        );
        let num_galley = ui.ctx().fonts_mut(|f| f.layout_job(num_job));
        let num_x = (gutter.max.x - 7.0 - num_galley.size().x).max(gutter.min.x + 2.0);
        let gutter_painter = ui.painter().with_clip_rect(gutter.intersect(ui.clip_rect()));
        gutter_painter.galley(Pos2::new(num_x, text_y), num_galley, theme.line_number);

        // Paint syntax-highlighted code clipped strictly to this pane's code area.
        let code_job = build_code_job(cell, theme);
        let code_galley = ui.ctx().fonts_mut(|f| f.layout_job(code_job));
        measured_w = code_galley.size().x + CODE_PAD_LEFT + CODE_PAD_RIGHT;

        let code_clip = code_rect.intersect(ui.clip_rect());
        if code_clip.width() > 0.0 && code_clip.height() > 0.0 {
            let code_painter = ui.painter().with_clip_rect(code_clip);
            let text_pos = Pos2::new(code_rect.min.x + CODE_PAD_LEFT - scroll_x, text_y);
            code_painter.galley(text_pos, code_galley, theme.editor_fg);
        }
    }

    if scroll_x > 0.0 {
        ui.painter().line_segment(
            [
                Pos2::new(gutter.max.x, rect.min.y),
                Pos2::new(gutter.max.x, rect.max.y),
            ],
            Stroke::new(1.0, theme.border),
        );
    }

    measured_w
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_trailing_newline() {
        assert_eq!(split_lines("a\nb\n"), vec!["a", "b"]);
        assert_eq!(split_lines("a\nb"), vec!["a", "b"]);
        assert!(split_lines("").is_empty());
    }

    #[test]
    fn builds_insert_delete() {
        let theme = crate::theme::Catalog::load().resolve("default");
        let engine = Engine::new();
        let doc = DiffDoc::build("hello\n", "hello\nworld\n", "a.txt", &theme, &engine);
        assert!(doc
            .rows
            .iter()
            .any(|r| matches!(r, DiffRow::RightOnly { .. })));
        assert_eq!(doc.hunk_starts().len(), 1);
    }

    #[test]
    fn widest_row_tracks_each_pane() {
        let theme = crate::theme::Catalog::load().resolve("default");
        let engine = Engine::new();
        let original = "short\nthis is a very long original line on the left side\nend\n";
        let modified = "short\nmid\nthis is an even longer modified line on the right side of the diff\n";
        let doc = DiffDoc::build(original, modified, "a.txt", &theme, &engine);
        assert_eq!(doc.left_widest_row, Some(1));
        assert_eq!(doc.right_widest_row, Some(2));
        assert_eq!(doc.inline_widest_row, Some(2));
    }

    #[test]
    fn max_scroll_x_only_when_overrunning() {
        assert_eq!(max_scroll_x(200.0, 300.0), 0.0);
        assert_eq!(max_scroll_x(300.0, 300.0), 0.0);
        assert_eq!(max_scroll_x(300.4, 300.0), 0.0);
        assert!((max_scroll_x(500.0, 300.0) - 200.0).abs() < 1e-4);
    }

    #[test]
    fn hbar_thumb_tracks_scroll_and_clamps_min_width() {
        let track = Rect::from_min_size(Pos2::new(40.0, 500.0), Vec2::new(204.0, 13.0));
        // usable_w = 200.0, view_w = 200.0, content_w = 800.0 -> thumb_w = 50.0, travel = 150.0
        let (x0, w0, travel0, pad_x) = hbar_thumb_geometry(track, 200.0, 800.0, 0.0);
        assert!((w0 - 50.0).abs() < 1e-3);
        assert!((travel0 - 150.0).abs() < 1e-3);
        assert!((x0 - (track.min.x + pad_x)).abs() < 1e-3);

        let (x_end, _, _, _) = hbar_thumb_geometry(track, 200.0, 800.0, 600.0);
        assert!((x_end - (track.min.x + pad_x + travel0)).abs() < 1e-3);

        // Extremely long line clamps thumb width to minimum 24px
        let (_, w_min, _, _) = hbar_thumb_geometry(track, 200.0, 100_000.0, 0.0);
        assert!((w_min - 24.0).abs() < 1e-3);
    }
}
