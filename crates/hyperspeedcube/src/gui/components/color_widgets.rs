use std::collections::HashMap;

use hcegui::dnd::{BeforeOrAfter, Dnd, DndMove, DndResponse};
use hsc_prefs::{ColorScheme, GlobalColorPalette, PaletteGradient};
use hsc_view::PuzzleView;
use hyperpuzzle::notation::Str;
use hyperpuzzle::{ColorSystem, PaletteColor};
use strum::IntoEnumIterator;

use super::{TextEditPopup, TextEditPopupResponse};
use crate::L;
use crate::gui::EguiValue;
use crate::gui::markdown::md;
use crate::gui::temp_value::EguiFlag;
use crate::gui::util::autosize_font;

/// Pixel resolution of gradients.
const GRADIENT_RESOLUTION: usize = 1;

/// Factor by which gradients in tooltips are wider than single colors.
const GRADIENT_WIDTH_MULTIPLIER: f32 = 5.0;
/// Factor by which gradients in headers are taller than single colors.
const GRADIENT_HEIGHT_MULTIPLIER: f32 = 1.5;
/// Factor by which gradients in headers are taller than single colors when they
/// do not need to be interacted with.
const GRADIENT_COMPACT_HEIGHT_MULTIPLIER: f32 = 0.5;

/// Rounding of the colored box in the big color preview tooltip.
const TOOLTIP_COLOR_RECT_ROUNDING: f32 = 12.0;

const COLOR_PALETTE_POPUP_WIDTH: f32 = 600.0;

pub(in crate::gui) fn get_color_schemes_markdown(allow_dragging: bool) -> String {
    // TODO: customizable mousebinds!
    #[cfg(not(target_os = "macos"))]
    let color_reassign_mousebind = "ctrl + shift + right-click";
    #[cfg(target_os = "macos")]
    let color_reassign_mousebind = "cmd + shift + right-click";

    L.help
        .color_assignments
        .with(color_reassign_mousebind, allow_dragging)
}

#[derive(Debug)]
pub struct ColorsUi<'a> {
    ctx: egui::Context,
    id: egui::Id,
    palette_color_to_puzzle_color: HashMap<PaletteColor, Str>,
    gradient_totals: HashMap<PaletteGradient, usize>,
    palette: &'a GlobalColorPalette,

    pub clickable: bool,
    pub show_puzzle_colors: bool,
    dnd: Option<Dnd<Str, (PaletteColor, Option<BeforeOrAfter>)>>,

    hovered_color: Option<PaletteColor>,
    clicked_color: Option<PaletteColor>,
}
impl<'a> ColorsUi<'a> {
    pub fn new(ctx: &egui::Context, id: egui::Id, palette: &'a GlobalColorPalette) -> Self {
        Self {
            ctx: ctx.clone(),
            id,
            palette_color_to_puzzle_color: HashMap::new(),
            gradient_totals: HashMap::new(),
            palette,

            show_puzzle_colors: false,
            clickable: false,
            dnd: None,

            hovered_color: None,
            clicked_color: None,
        }
    }

    pub fn clickable(mut self, clickable: bool) -> Self {
        self.clickable = clickable;
        self
    }
    pub fn drag_puzzle_colors(mut self, ui: &mut egui::Ui, drag_puzzle_colors: bool) -> Self {
        if drag_puzzle_colors {
            self.dnd = Some(Dnd::new(ui, unique_id!(self.id)));
            self.show_puzzle_colors(true)
        } else {
            self.dnd = None;
            self
        }
    }
    pub fn show_puzzle_colors(mut self, show_puzzle_colors: bool) -> Self {
        self.show_puzzle_colors = show_puzzle_colors;
        self
    }

    fn click_zone(&mut self, r: &egui::Response, color: &PaletteColor) {
        if self.clickable {
            let interact_pos = self.ctx.input(|input| input.pointer.interact_pos());
            let hovered = interact_pos.is_some_and(|pos| r.interact_rect.contains(pos));
            if hovered {
                self.hovered_color = Some(color.clone());
            }
            if r.clicked() {
                self.clicked_color = Some(color.clone());
            }
        }
    }
    fn drag_drop_zone(&mut self, ui: &mut egui::Ui, r: &egui::Response, color: &PaletteColor) {
        if let Some(dnd) = &mut self.dnd {
            dnd.drop_zone(ui, r, (color.clone(), None));
        }
    }
    fn reorder_drag_drop_zone(
        &mut self,
        ui: &mut egui::Ui,
        r: &egui::Response,
        color: &PaletteColor,
    ) {
        if let Some(dnd) = &mut self.dnd {
            dnd.reorder_drop_zone_before_after(ui, r, color.clone());
        }
    }

    fn is_dragging(&self) -> bool {
        self.dnd.as_ref().is_some_and(|dnd| dnd.is_dragging())
    }

    fn update_reverse_color_map(&mut self, color_scheme: &ColorScheme) {
        // Construct a reverse map from color assignment to puzzle color. This
        // assumes that the color scheme is already valid.
        for (color_name, palette_color) in &color_scheme.0 {
            self.palette_color_to_puzzle_color
                .insert(palette_color.clone(), color_name.clone());

            // Record gradient totals
            if let PaletteColor::Gradient {
                gradient_name,
                index: 0,
                total,
            } = palette_color
                && let Ok(g) = gradient_name.parse()
            {
                self.gradient_totals.insert(g, *total);
            }
        }
    }

    /// Shows a compact view of the global color palette, with optional labels
    /// that can be dragged to reassign colors.
    ///
    /// Returns a boolean indicating whether any modification was made to the
    /// color scheme, along with an optional temporary color scheme to allow for
    /// just the next frame.
    pub fn show_compact_palette(
        &mut self,
        ui: &mut egui::Ui,
        current_colors: Option<(&mut ColorScheme, &ColorSystem)>,
        puzzle_color_to_modify: Option<Str>,
    ) -> (bool, Option<ColorScheme>) {
        self.palette_color_to_puzzle_color = HashMap::new();
        self.gradient_totals = HashMap::new();
        if let Some((color_scheme, _color_system)) = &current_colors {
            self.update_reverse_color_map(color_scheme);
        }

        let large_space = ui.spacing().item_spacing.x;
        let small_space = ui.spacing().item_spacing.y;
        ui.spacing_mut().item_spacing.y = large_space;
        ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();

        if !self.palette.custom_colors.is_empty() {
            ui.group(|ui| {
                ui.strong(L.colors.custom);
                ui.add_space(ui.spacing().item_spacing.x - ui.spacing().item_spacing.x);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.y = ui.spacing().item_spacing.x;
                    for color in self.palette.custom_colors.user_presets() {
                        hcegui::wrapping::show_on_one_line(ui, |ui| {
                            self.show_single_color(ui, color.name().clone());
                        });
                    }
                });
            });
        }

        ui.group(|ui| {
            ui.set_width(ui.available_width());
            ui.strong(L.colors.singles);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.y = ui.spacing().item_spacing.x;
                for color_name in self.palette.builtin_colors.keys() {
                    hcegui::wrapping::show_on_one_line(ui, |ui| {
                        self.show_single_color(ui, color_name.clone());
                    });
                }
            });
        });

        egui::ScrollArea::horizontal().show(ui, |ui| {
            ui.horizontal(|ui| {
                fn get_group_name(set_size: usize) -> String {
                    match set_size {
                        1 => L.colors.set_sizes._1.to_string(),
                        2 => L.colors.set_sizes._2.to_string(),
                        3 => L.colors.set_sizes._3.to_string(),
                        4 => L.colors.set_sizes._4.to_string(),
                        5 => L.colors.set_sizes._5.to_string(),
                        6 => L.colors.set_sizes._6.to_string(),
                        7 => L.colors.set_sizes._7.to_string(),
                        8 => L.colors.set_sizes._8.to_string(),
                        9 => L.colors.set_sizes._9.to_string(),
                        10 => L.colors.set_sizes._10.to_string(),
                        n => L.colors.set_sizes.n.with(&n.to_string()),
                    }
                }

                for (group_name, sets) in self.palette.groups_of_sets(get_group_name) {
                    ui.group(|ui| {
                        ui.vertical(|ui| {
                            ui.add(
                                egui::Label::new(egui::RichText::from(group_name).strong())
                                    .wrap_mode(egui::TextWrapMode::Extend),
                            );
                            ui.spacing_mut().item_spacing.x = small_space;
                            for (set_name, _set) in sets {
                                self.show_color_set(ui, set_name);
                            }
                        });
                    });
                }
            })
            .response
        });

        ui.group(|ui| {
            ui.set_width(ui.available_width());
            ui.strong(L.colors.gradients);
            for gradient in PaletteGradient::iter() {
                self.show_color_gradient(ui, gradient);
            }
        });

        let mut temp_modification = None;
        let mut modification = None;

        if let Some((color_scheme, color_system)) = current_colors {
            if let Some(dnd) = self.dnd.take() {
                match dnd.finish(ui) {
                    DndResponse::DoneDragging(r) => modification = Some(r),
                    DndResponse::MidDrag(DndMove {
                        payload,
                        target: Some(target),
                    }) => {
                        temp_modification = Some(DndMove::new(payload, target));
                    }
                    _ => (),
                }
            }
            if let Some(color_to_modify) = puzzle_color_to_modify {
                if let Some(hovered_color) = self.hovered_color.take() {
                    temp_modification = Some(DndMove {
                        payload: color_to_modify.clone(),
                        target: (hovered_color, None),
                    });
                }
                if let Some(clicked_color) = self.clicked_color.take() {
                    modification = Some(DndMove {
                        payload: color_to_modify,
                        target: (clicked_color, None),
                    });
                }
            }

            let changed = modification.is_some();
            if let Some(drag) = modification {
                self.apply_drag(color_scheme, color_system, drag);
            }

            let temp_scheme = temp_modification.map(|drag| {
                let mut temp = color_scheme.clone();
                self.apply_drag(&mut temp, color_system, drag);
                temp
            });

            (changed, temp_scheme)
        } else {
            (false, None)
        }
    }

    fn apply_drag(
        &self,
        map: &mut ColorScheme,
        color_system: &ColorSystem,
        drag: DndMove<Str, (PaletteColor, Option<BeforeOrAfter>)>,
    ) {
        let payload = drag.payload;
        let (target, before_or_after) = drag.target;
        match before_or_after {
            Some(before_or_after) => {
                self.reorder_color_to(map, payload, target, before_or_after);
            }
            None => self.swap_color_to(map, payload, target),
        }
        let _ = self
            .palette
            .ensure_color_scheme_is_valid_for_color_system(map, color_system);
    }
    fn reorder_color_to(
        &self,
        color_scheme: &mut ColorScheme,
        name: Str,
        mut new_assignment: PaletteColor,
        before_or_after: BeforeOrAfter,
    ) {
        let PaletteColor::Gradient {
            gradient_name,
            index,
            total: _,
        } = &mut new_assignment
        else {
            log::error!("Attempt to reorder color to something other than a gradient");
            return;
        };

        if before_or_after == BeforeOrAfter::After {
            *index += 1;
        }

        let Ok(gradient) = gradient_name.parse::<PaletteGradient>() else {
            log::error!("Unknown gradient name {gradient_name:?}");
            return;
        };

        // Shift other colors up by one.
        let total = *self.gradient_totals.get(&gradient).unwrap_or(&0);
        for i in *index..total {
            if let Some(name) = self
                .palette_color_to_puzzle_color
                .get(&PaletteColor::Gradient {
                    gradient_name: gradient_name.clone(),
                    index: i,
                    total,
                })
            {
                color_scheme.0.insert(
                    name.clone(),
                    PaletteColor::Gradient {
                        gradient_name: gradient_name.clone(),
                        index: i.saturating_add(1),
                        total: total.saturating_add(1),
                    },
                );
            }
        }

        // Insert the new color.
        color_scheme.0.insert(name, new_assignment);
    }
    fn swap_color_to(
        &self,
        color_scheme: &mut ColorScheme,
        name: Str,
        new_assignment: PaletteColor,
    ) {
        let old_name = self.palette_color_to_puzzle_color.get(&new_assignment);
        let old_assignment = color_scheme.0.insert(name, new_assignment);

        if let Some(old_assignment) = old_assignment
            && let Some(old_name) = old_name
        {
            color_scheme.0.insert(old_name.clone(), old_assignment);
        }
    }

    fn show_single_color(&mut self, ui: &mut egui::Ui, color_name: String) {
        let tooltip_pos = ui.cursor().left_top();
        let color_assignment = PaletteColor::Single { name: color_name };
        let r = self.show_generic_color(ui, &color_assignment, tooltip_pos);
        self.click_zone(&r, &color_assignment);
        self.drag_drop_zone(ui, &r, &color_assignment);
    }

    fn show_color_set(&mut self, ui: &mut egui::Ui, color_set_name: &str) {
        let tooltip_pos = ui.cursor().left_top();
        let Some(color_set) = self.palette.get_set(color_set_name) else {
            super::error_label(ui, format!("missing color set {color_set_name:?}"));
            return;
        };

        ui.horizontal(|ui| {
            set_tight_spacing(ui);

            for i in 0..color_set.len() {
                let palette_color = PaletteColor::Set {
                    set_name: color_set_name.to_string(),
                    index: i,
                };
                let r = self.show_generic_color(ui, &palette_color, tooltip_pos);
                self.click_zone(&r, &palette_color);
                self.drag_drop_zone(ui, &r, &palette_color);
            }
        });
    }

    fn show_color_gradient(&mut self, ui: &mut egui::Ui, gradient: PaletteGradient) {
        ui.group(|ui| {
            ui.set_width(ui.available_width());
            set_tight_spacing(ui);

            let total = *self.gradient_totals.get(&gradient).unwrap_or(&0);

            let tooltip_pos = ui.cursor().left_top();
            let mut size = ui.spacing().interact_size;
            size.x = ui.available_width();
            if total == 0 || self.clickable {
                size.y *= GRADIENT_HEIGHT_MULTIPLIER;
            } else {
                size.y *= GRADIENT_COMPACT_HEIGHT_MULTIPLIER;
            }

            let r = ColorButton {
                id: unique_id!(self.id, gradient),
                size,
                tooltip_pos,

                color_name: gradient.to_string(),
                color: gradient.into(),
                puzzle_color: None,
            }
            .show(ui, self);
            self.click_zone(&r, &gradient.color_at_end());

            if total == 0 {
                self.drag_drop_zone(ui, &r, &gradient.color_at(0, 1));
            } else {
                ui.horizontal_wrapped(|ui| {
                    for index in 0..total {
                        let palette_color = gradient.color_at(index, total);
                        let r = self.show_generic_color(ui, &palette_color, tooltip_pos);
                        self.click_zone(&r, &palette_color);
                        self.reorder_drag_drop_zone(ui, &r, &palette_color);
                    }
                });
            }
        });
    }

    fn show_generic_color(
        &mut self,
        ui: &mut egui::Ui,
        palette_color: &PaletteColor,
        tooltip_pos: egui::Pos2,
    ) -> egui::Response {
        let size = ui.spacing().interact_size;
        let Some(rgb) = self.palette.get(palette_color) else {
            return super::error_label(ui, format!("missing color {palette_color}"));
        };
        let puzzle_color = if self.show_puzzle_colors {
            self.palette_color_to_puzzle_color
                .get(palette_color)
                .cloned()
        } else {
            None
        };

        ColorButton {
            id: unique_id!(self.id, palette_color),
            size,
            tooltip_pos,

            color_name: palette_color.to_string(),
            color: rgb.into(),
            puzzle_color,
        }
        .show(ui, self)
    }
}

struct ColorButton {
    pub id: egui::Id,
    pub size: egui::Vec2,
    pub tooltip_pos: egui::Pos2,

    pub color_name: String,
    pub color: ColorOrGradient,
    pub puzzle_color: Option<Str>,
}
impl ColorButton {
    fn show(self, ui: &mut egui::Ui, colors_ui: &mut ColorsUi<'_>) -> egui::Response {
        // This function is based on [`egui::color_picker`]

        // Colored rectangle
        let mut sense = egui::Sense::FOCUSABLE;
        if colors_ui.clickable {
            sense |= egui::Sense::CLICK;
        }
        if colors_ui.dnd.is_some() {
            sense |= egui::Sense::DRAG;
        }
        let r = show_color_button(ui, self.color, self.size, sense);

        // Draggable label
        if let Some(puzzle_color) = self.puzzle_color.filter(|_| colors_ui.show_puzzle_colors) {
            let payload_id = colors_ui.dnd.as_ref().and_then(|dnd| dnd.payload_id());
            let put_puzzle_color_label = |ui: &mut egui::Ui, id: egui::Id| {
                let text_color = if payload_id == Some(id) {
                    ui.painter().rect_filled(
                        r.rect.expand(2.0),
                        8.0,
                        ui.visuals().window_fill.linear_multiply(0.75),
                    );
                    ui.visuals().strong_text_color()
                } else {
                    self.color.constrasting_text_color()
                };

                let (label_contents, is_shrunken) =
                    autosize_font(ui, &puzzle_color, r.rect.width());
                ui.put(
                    r.rect,
                    egui::Label::new(label_contents.color(text_color)).selectable(false),
                );
                if is_shrunken && (r.hovered() || r.has_focus()) {
                    r.clone().on_hover_text(&*puzzle_color);
                }

                (r.clone(), ())
            };

            ui.scope_builder(egui::UiBuilder::new().max_rect(r.rect), |ui| {
                if let Some(dnd) = &mut colors_ui.dnd {
                    dnd.draggable(ui, puzzle_color.clone(), put_puzzle_color_label);
                } else {
                    // `Id::NULL` is ok because the ID is only used for
                    // drag-and-drop
                    put_puzzle_color_label(ui, egui::Id::NULL);
                }
            });
        }

        // Tooltip
        if !colors_ui.is_dragging()
            && (r.hovered() || r.has_focus() || r.is_pointer_button_down_on())
        {
            let mut color_square_size = egui::Vec2::splat(ui.spacing().interact_size.x);
            if self.color.is_gradient() {
                color_square_size.x *= GRADIENT_WIDTH_MULTIPLIER;
            }

            let left_bottom =
                self.tooltip_pos + egui::vec2(-ui.spacing().menu_margin.left as f32, -5.0);
            egui::Area::new(unique_id!(self.id))
                .interactable(false)
                .fixed_pos(left_bottom)
                .constrain(true)
                .pivot(egui::Align2::LEFT_BOTTOM)
                .show(ui, |ui| {
                    egui::Frame::popup(ui.style())
                        .shadow(egui::epaint::Shadow::NONE)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (rect, _response) =
                                    ui.allocate_exact_size(color_square_size, egui::Sense::hover());

                                paint_colored_rect(
                                    ui,
                                    rect,
                                    TOOLTIP_COLOR_RECT_ROUNDING,
                                    self.color,
                                );

                                ui.vertical(|ui| {
                                    ui.strong(self.color_name);
                                    match self.color {
                                        ColorOrGradient::Color(rgb) => {
                                            let [r, g, b, _a] = rgb.to_array();
                                            ui.monospace(
                                                hyperpuzzle::Rgb { rgb: [r, g, b] }.to_string(),
                                            );
                                        }
                                        ColorOrGradient::Gradient(_) => {
                                            ui.label(L.colors.builtin_gradient);
                                        }
                                    }
                                });
                            });
                        });
                });
        }

        r.widget_info(|| egui::WidgetInfo::new(egui::Role::ColorWell));
        r
    }
}

#[derive(Debug, Copy, Clone)]
pub enum ColorOrGradient {
    Color(egui::Color32),
    Gradient(PaletteGradient),
}
impl From<hyperpuzzle::Rgb> for ColorOrGradient {
    fn from(value: hyperpuzzle::Rgb) -> Self {
        Self::Color(value.to_egui_color32())
    }
}
impl From<PaletteGradient> for ColorOrGradient {
    fn from(value: PaletteGradient) -> Self {
        Self::Gradient(value)
    }
}
impl ColorOrGradient {
    pub fn is_gradient(self) -> bool {
        matches!(self, Self::Gradient(_))
    }
    pub fn middle_color(self) -> egui::Color32 {
        match self {
            Self::Color(c) => c,
            Self::Gradient(g) => g.eval_continuous(0.5).to_egui_color32(),
        }
    }
    pub fn constrasting_text_color(self) -> egui::Color32 {
        crate::util::contrasting_text_color(self.middle_color())
    }
}

pub fn show_color_button(
    ui: &mut egui::Ui,
    color: impl Into<ColorOrGradient>,
    size: egui::Vec2,
    sense: egui::Sense,
) -> egui::Response {
    show_color_button_internal(ui, color, size, sense, |_| false)
}
pub fn show_color_button_with_popup(
    ui: &mut egui::Ui,
    color: impl Into<ColorOrGradient>,
    size: egui::Vec2,
    sense: egui::Sense,
    popup_contents: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    show_color_button_internal(ui, color, size, sense, |r| {
        egui::Popup::from_toggle_button_response(r)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(popup_contents)
            .is_some()
    })
}
fn show_color_button_internal(
    ui: &mut egui::Ui,
    color: impl Into<ColorOrGradient>,
    size: egui::Vec2,
    sense: egui::Sense,
    handle_popup: impl FnOnce(&egui::Response) -> bool,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(size, sense);
    let is_popup_open = handle_popup(&response);
    if ui.is_rect_visible(rect) {
        let visuals = if is_popup_open {
            &ui.visuals().widgets.open
        } else {
            ui.style().interact(&response)
        };
        let rect = rect.expand(visuals.expansion);
        let corner_radius = ui.visuals().widgets.active.corner_radius;
        paint_colored_rect(ui, rect, corner_radius, color.into());
        ui.painter().rect_stroke(
            rect,
            visuals.corner_radius,
            (2.0, visuals.bg_fill), // fill is intentional, because default style has no border
            egui::StrokeKind::Outside,
        );
    }
    response
}

fn paint_colored_rect(
    ui: &egui::Ui,
    mut rect: egui::Rect,
    corner_radius: impl Into<egui::CornerRadius>,
    color: ColorOrGradient,
) {
    let corner_radius = corner_radius.into();
    let stroke_kind = egui::StrokeKind::Outside;
    let painter = ui.painter();

    match color {
        ColorOrGradient::Color(c) => {
            painter.rect_filled(rect, corner_radius, c);
        }
        ColorOrGradient::Gradient(g) => {
            painter.add(
                egui::epaint::RectShape::new(
                    rect,
                    corner_radius,
                    egui::Color32::WHITE,
                    egui::Stroke::NONE,
                    egui::StrokeKind::Outside,
                )
                .with_texture(
                    get_gradient_texture(ui, g),
                    egui::Rect::from_x_y_ranges(0.0..=1.0, 0.0..=1.0),
                ),
            );
        }
    }
}

fn get_gradient_texture(ui: &egui::Context, gradient: PaletteGradient) -> egui::TextureId {
    /// Number of pixels in the gradient texture.
    const WIDTH: usize = 128;

    // Cache texture handles
    EguiValue::<HashMap<PaletteGradient, egui::TextureHandle>>::load_or_default(ui, unique_id!())
        .entry(gradient)
        .or_insert_with(|| {
            ui.load_texture(
                gradient.to_string(),
                egui::ColorImage::new(
                    [WIDTH, 1],
                    (0..WIDTH)
                        .map(|i| gradient.eval_rational(i, WIDTH).to_egui_color32())
                        .collect(),
                ),
                egui::TextureOptions::LINEAR,
            )
        })
        .id()
}

pub fn color_edit(
    ui: &mut egui::Ui,
    id: egui::Id,
    color: &mut hyperpuzzle::Rgb,
    on_delete: Option<impl FnOnce()>,
) -> egui::Response {
    let mut changed = false;

    let mut size = ui.spacing().interact_size;
    size.x *= 1.75;
    let mut r = show_color_button(ui, *color, size, egui::Sense::click());

    let contrasting_text_color = crate::util::contrasting_text_color(color.to_egui_color32());
    ui.put(
        r.rect,
        egui::Label::new(
            egui::RichText::new(color.to_string())
                .color(contrasting_text_color)
                .monospace(),
        )
        .selectable(false),
    );

    // Right-click to copy
    let text_to_copy = r.secondary_clicked().then(|| color.to_string());
    if !crate::gui::components::copy_on_click(ui, &r, text_to_copy) {
        r = r.on_hover_ui(|ui| {
            md(ui, L.click_to.edit.with(L.inputs.click));
            md(ui, L.click_to.copy_hex.with(L.inputs.right_click));
            if crate::CLIPBOARD.is_ok() {
                md(ui, L.click_to.paste_hex.with(L.inputs.shift_click));
            }
            if on_delete.is_some() {
                crate::gui::md_middle_click_to_delete(ui);
            }
        });
    }

    // Alt+click to delete
    if let Some(on_delete) = on_delete
        && crate::gui::middle_clicked(ui, &r)
    {
        on_delete();
    }

    let shift = ui.input(|input| input.modifiers.shift);

    // Shift+click to paste
    if shift
        && r.clicked()
        && let Ok(clipboard) = &*crate::CLIPBOARD
        && let Ok(text) = clipboard.lock().get_text()
        && let Ok(new_color) = text.parse()
    {
        *color = new_color;
        changed = true;
    }

    // Left-click to edit
    let mut reopen = EguiFlag::load(ui, unique_id!(id));
    let mut hex_edit_popup = TextEditPopup::new(ui, unique_id!(id));
    if !shift && r.clicked() {
        hex_edit_popup.open(color.to_string());
    }
    if std::mem::take(&mut *reopen) {
        hex_edit_popup.keep_open(color.to_string());
    }
    let popup_response: Option<TextEditPopupResponse> = hex_edit_popup.if_open(|popup| {
        popup
            .over(ui, &r, egui::vec2(6.5, 1.0)) // align text
            .text_edit_align(egui::Align2::CENTER_CENTER)
            .text_edit_monospace()
            .auto_confirm(true)
            .confirm_button(&|s| {
                s.parse::<hyperpuzzle::Rgb>()
                    .map(|_| None)
                    .map_err(|_| None)
            })
            .show_with(|ui| {
                let mut egui_color = color.to_egui_color32();
                let alpha = egui::color_picker::Alpha::Opaque;
                ui.spacing_mut().slider_width = 220.0;
                if egui::color_picker::color_picker_color32(ui, &mut egui_color, alpha) {
                    *color = egui_color.into();
                    *reopen = true;
                    changed = true;
                }
                None
            })
    });
    if let Some(r) = popup_response.filter(|_| !*reopen)
        && let TextEditPopupResponse::Confirm(new_hex_string) = r
        && let Ok(new_color) = new_hex_string.parse()
    {
        *color = new_color;
        changed = true;
    }

    if changed {
        r.mark_changed();
    }
    r
}

fn set_tight_spacing(ui: &mut egui::Ui) {
    let item_spacing = &mut ui.spacing_mut().item_spacing;
    *item_spacing = egui::Vec2::splat(item_spacing.min_elem());
}

pub fn color_assignment_popup(
    ui: &mut egui::Ui,
    id: egui::Id,
    puzzle_view: &mut PuzzleView,
    color_palette: &GlobalColorPalette,
    editing_color: Option<hyperpuzzle::Color>,
) {
    let puzzle = puzzle_view.puzzle();

    let Some(c) = editing_color.filter(|c| (c.0 as usize) < puzzle.colors.len()) else {
        ui.colored_label(ui.visuals().error_fg_color, "error: no such color");
        return;
    };
    let color_name = &puzzle.colors.names[c];

    ui.set_max_width(COLOR_PALETTE_POPUP_WIDTH);
    egui::Sides::new().show(
        ui,
        |ui| {
            ui.heading(L.colors.puzzle_color_popup_title.with(color_name));
        },
        |ui| {
            let (button_rect, _) = ui.allocate_exact_size(
                egui::Vec2::splat(ui.spacing().icon_width),
                egui::Sense::empty(),
            );
            if crate::gui::util::close_button(ui, button_rect).clicked() {
                ui.close();
            }
            crate::gui::components::HelpHoverWidget::show(ui, &get_color_schemes_markdown(true));
        },
    );
    ui.colored_label(ui.visuals().warn_fg_color, L.colors.warning_save_changes);
    ui.separator();
    let (changed, temp_colors) = egui::ScrollArea::vertical()
        .auto_shrink(false)
        .show(ui, |ui| {
            crate::gui::components::ColorsUi::new(ui, id, color_palette)
                .clickable(true)
                .drag_puzzle_colors(ui, true)
                .show_compact_palette(
                    ui,
                    Some((&mut puzzle_view.colors.value, &puzzle.colors)),
                    Some(color_name.to_owned()),
                )
        })
        .inner;
    if changed {
        // the user has no way to save the settings in this UI,
        // so there's not much we can do
    }
    puzzle_view.temp_colors = temp_colors;
}
