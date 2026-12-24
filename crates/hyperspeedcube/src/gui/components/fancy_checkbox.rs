use egui::NumExt;

/// Padding inside the colored rectangle.
const COLOR_RECT_PADDING: egui::Vec2 = egui::vec2(4.0, 2.0);

/// Checkbox with _four_ states (check, X, dash, empty), an optional colored
/// rectangle background, and a label.
pub struct FancyCheckbox<'a> {
    allowed_states: FancyCheckboxAllowedStates,
    state: FancyCheckboxState<'a>,
    color: Option<egui::Color32>,
    color_label_width: f32,
    text: egui::WidgetText,
    indent: bool,
}
impl<'a> FancyCheckbox<'a> {
    /// Constructs a new multi-state fancy checkbox.
    pub fn new(
        allowed_states: FancyCheckboxAllowedStates,
        state: impl Into<FancyCheckboxState<'a>>,
        text: impl Into<egui::WidgetText>,
    ) -> Self {
        Self {
            allowed_states,
            state: state.into(),
            color: None,
            color_label_width: 0.0,
            text: text.into(),
            indent: false,
        }
    }
    /// Renders the checkbox inside a colored rectangle. The rectangle is sized
    /// to fit a label of `label_width` pixels.
    pub fn color(mut self, color: egui::Color32, label_width: f32) -> Self {
        self.color = Some(color);
        self.color_label_width = label_width;
        self
    }
    /// Indents the checkbox.
    pub fn indent(mut self) -> Self {
        self.indent = true;
        self
    }
}
/// This implementation is modified from [`egui::Checkbox::ui()`].
impl egui::Widget for FancyCheckbox<'_> {
    fn ui(mut self, ui: &mut egui::Ui) -> egui::Response {
        let spacing = ui.spacing();
        let indent = if self.indent { spacing.indent } else { 0.0 };
        let icon_width = spacing.icon_width;
        let label_spacing = spacing.icon_spacing;
        let interact_size = spacing.interact_size;

        // stolen from egui internals to be consistent with `ui.checkbox()`
        let checkbox_corner_radius = ui
            .visuals()
            .widgets
            .active
            .corner_radius
            .at_most((0.3 * icon_width).round() as u8);

        let is_colored_rect = self.color.is_some();
        let text_is_empty = self.text.is_empty();
        let galley = if is_colored_rect {
            self.text.into_galley(
                ui,
                Some(egui::TextWrapMode::Extend),
                f32::INFINITY,
                egui::TextStyle::Button,
            )
        } else {
            let non_text_width = indent + icon_width + label_spacing;
            let wrap_width = ui.available_width() - non_text_width;
            self.text.into_galley(
                ui,
                Some(egui::TextWrapMode::Wrap),
                wrap_width,
                egui::TextStyle::Button,
            )
        };

        let width = indent + icon_width + label_spacing + galley.size().x;
        let height = f32::max(icon_width, galley.size().y);
        let desired_size = if is_colored_rect {
            let min_width = interact_size.x * 1.5;
            egui::vec2(
                indent
                    + (icon_width
                        + label_spacing
                        + self.color_label_width
                        + 2.0 * COLOR_RECT_PADDING.x)
                        .at_least(min_width),
                interact_size.y.max(icon_width + 2.0 * COLOR_RECT_PADDING.y),
            )
        } else if text_is_empty {
            egui::Vec2::new(width, icon_width)
        } else {
            egui::Vec2::new(width, height).at_least(interact_size)
        };

        let (mut rect, mut response) = ui.allocate_exact_size(desired_size, egui::Sense::click());

        if response.clicked() {
            self.state.cycle_state_forward(self.allowed_states);
            response.mark_changed();
        } else if response.secondary_clicked() {
            self.state.cycle_state_backward(self.allowed_states);
            response.mark_changed();
        }
        let ty = egui::Role::CheckBox;
        response.widget_info(|| match &self.state {
            FancyCheckboxState::Mixed | FancyCheckboxState::Coherent(None) => {
                egui::WidgetInfo::labeled(ty, ui.is_enabled(), galley.text())
            }
            FancyCheckboxState::Coherent(Some(state)) => {
                egui::WidgetInfo::selected(ty, ui.is_enabled(), *state, galley.text())
            }
        });

        if ui.is_rect_visible(rect) {
            rect.min.x += indent;
            let visuals = ui.style().interact(&response);

            let inner_rect;
            let text_color;
            let checkbox_bg_opacity;
            if let Some(color) = self.color {
                // Colored rectangle, similar to color palette UI
                let outer_rect = rect.expand(visuals.expansion);
                let corner_radius = ui.visuals().widgets.active.corner_radius;
                ui.painter().rect_filled(outer_rect, corner_radius, color);
                ui.painter().rect_stroke(
                    outer_rect,
                    visuals.corner_radius,
                    (2.0, visuals.bg_fill),
                    egui::StrokeKind::Outside,
                );

                text_color = crate::util::contrasting_text_color(color);
                inner_rect = rect.shrink2(COLOR_RECT_PADDING);
                checkbox_bg_opacity = 0.75;
            } else {
                text_color = visuals.text_color();
                inner_rect = rect;
                checkbox_bg_opacity = 1.0;
            }

            // Checkbox
            let (glyph_rect, big_icon_rect) = ui.spacing().icon_rectangles(inner_rect);
            ui.painter().add(egui::epaint::RectShape::new(
                big_icon_rect.expand(visuals.expansion),
                checkbox_corner_radius,
                visuals.bg_fill.gamma_multiply(checkbox_bg_opacity),
                visuals.bg_stroke,
                egui::StrokeKind::Outside,
            ));
            paint_checkbox_glyph(ui.painter(), &self.state, glyph_rect, visuals.fg_stroke);

            // Label
            let text_pos = egui::pos2(
                inner_rect.left() + icon_width + label_spacing,
                inner_rect.center().y - 0.5 * galley.size().y,
            );
            ui.painter().galley(text_pos, galley, text_color);
        }

        response
    }
}

/// Allowed states for a [`FancyCheckbox`].
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
#[expect(clippy::enum_variant_names)] // "neutral" is semantically important
pub enum FancyCheckboxAllowedStates {
    /// Three states: blank, check, X
    NeutralShowHide,
    /// Two states: blank, X
    NeutralHide,
    /// Two states: blank, check (standard checkbox)
    NeutralCheck,
}
pub enum FancyCheckboxState<'a> {
    /// Indeterminate state representing a mixed group, shown using a dash.
    Mixed,
    /// Coherent state, shown using a check for `Some(true)`, an X for
    /// `Some(false)`, or a blank for `None`.
    Coherent(&'a mut Option<bool>),
}
impl<'a> From<Option<&'a mut Option<bool>>> for FancyCheckboxState<'a> {
    fn from(value: Option<&'a mut Option<bool>>) -> Self {
        value.map_or(FancyCheckboxState::Mixed, FancyCheckboxState::Coherent)
    }
}
impl FancyCheckboxState<'_> {
    pub fn cycle_state_forward(&mut self, allowed_states: FancyCheckboxAllowedStates) {
        if let FancyCheckboxState::Coherent(state) = self {
            **state = match allowed_states {
                FancyCheckboxAllowedStates::NeutralShowHide => match state {
                    None => Some(true),
                    Some(true) => Some(false),
                    Some(false) => None,
                },
                FancyCheckboxAllowedStates::NeutralHide => state.is_none().then_some(false),
                FancyCheckboxAllowedStates::NeutralCheck => state.is_none().then_some(true),
            };
        }
    }
    pub fn cycle_state_backward(&mut self, allowed_states: FancyCheckboxAllowedStates) {
        if let FancyCheckboxState::Coherent(state) = self {
            **state = match allowed_states {
                FancyCheckboxAllowedStates::NeutralShowHide => match state {
                    None => Some(false),
                    Some(false) => Some(true),
                    Some(true) => None,
                },
                FancyCheckboxAllowedStates::NeutralHide => state.is_none().then_some(false),
                FancyCheckboxAllowedStates::NeutralCheck => state.is_none().then_some(true),
            };
        }
    }
}

/// Paints the check, X, or mixed glyph inside the checkbox.
fn paint_checkbox_glyph(
    painter: &egui::Painter,
    state: &FancyCheckboxState<'_>,
    glyph_rect: egui::Rect,
    stroke: egui::Stroke,
) {
    match state {
        // Horizontal line
        FancyCheckboxState::Mixed => {
            painter.add(egui::Shape::hline(
                glyph_rect.x_range(),
                glyph_rect.center().y,
                stroke,
            ));
        }

        // Blank
        FancyCheckboxState::Coherent(None) => (),

        // Check
        FancyCheckboxState::Coherent(Some(true)) => {
            painter.add(egui::Shape::line(
                vec![
                    egui::pos2(glyph_rect.left(), glyph_rect.center().y),
                    egui::pos2(glyph_rect.center().x, glyph_rect.bottom()),
                    egui::pos2(glyph_rect.right(), glyph_rect.top()),
                ],
                stroke,
            ));
        }

        // X
        FancyCheckboxState::Coherent(Some(false)) => {
            painter.add(egui::Shape::line_segment(
                [glyph_rect.left_top(), glyph_rect.right_bottom()],
                stroke,
            ));
            painter.add(egui::Shape::line_segment(
                [glyph_rect.left_bottom(), glyph_rect.right_top()],
                stroke,
            ));
        }
    }
}
