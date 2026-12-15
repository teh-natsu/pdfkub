//! The view rail: the end slot's column of view controls (dock side, page display, rotation, fit, zoom, page
//! stepping, history and the page box) for the active document.

use craft::behavior::canvas::zoom;
use craft::behavior::kurbo::Size;
use craft::behavior::{CanvasView, ZoomLadder};
use craft::behavior::{DockSide, IconId};
use craft::pages::PageDisplay;
use craft::theme::TypeRole;
use craft::ui::buttons::{IconButton, ToggleButton};
use craft::ui::contract::{Bind, PopupKind, Props as _, Show as _, ShowContainer as _, Trigger};
use craft::ui::display::Text;
use craft::ui::menu::{Menu, MenuItem};
use craft::ui::runtime::env::{Env, UnitKind};
use craft::ui::runtime::focus;
use craft::ui::text::{NumberField, TextField};
use egui::Ui;

use crate::PdfKubApp;

/// Shows the rail's view cluster in its column; nothing without an active document or a current page to view, and
/// nothing while the controls sit in the bar above the document (#5240).
pub(crate) fn show(app: &mut PdfKubApp, ui: &mut Ui) {
    if !app.rail_controls_top {
        ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| controls(app, ui, false));
    }
}

/// Shows the same controls in a row, for the bar above the document.
pub(crate) fn show_top(app: &mut PdfKubApp, ui: &mut Ui) {
    controls(app, ui, true);
}

fn controls(app: &mut PdfKubApp, ui: &mut Ui, top: bool) {
    let Some((index, id)) = app.active_ids() else { return };
    let Some(doc) = app.session.get(id) else { return };
    let page_count = doc.info.pages.len();
    let labels: Vec<String> = doc.info.pages.iter().map(|p| p.label.clone()).collect();
    let rail_on_right = app.rail_side == DockSide::End;
    let Some(view) = app.views.get_mut(index) else { return };
    let current = view.current();
    // Without a current page there is nothing to view or zoom.
    let Some(page) = doc.info.pages.get(current) else { return };
    let page_size = Size::new(f64::from(page.width.max(1.0)), f64::from(page.height.max(1.0)));

    if top {
        // Keep the way back in the visible start of the row even at a narrow window width.
        let icon = if rail_on_right { "panel_right" } else { "panel_left" };
        IconButton::command(IconId::new(icon), "view.rail.in_rail").show(ui);
    }

    let (field_size, caption_size) = {
        let env = Env::of(ui);
        // The page box takes the rail's whole width, as the zoom field does, so a four-digit page number fits.
        let width = if top { env.tokens.size.rail.button } else { ui.available_width() };
        (egui::vec2(width, env.tokens.size.control.md), env.tokens.typography.caption.size)
    };
    // Taken once, in the pass that shows the field, also while the field is not focused.
    let reselect = std::mem::take(&mut view.page_input_reselect);
    let input_id = view.page_input_id();
    let (field_rect, _) = ui.allocate_exact_size(field_size, egui::Sense::hover());
    let focus_page = ui.ctx().data_mut(|data| data.remove_temp::<bool>(input_id.with("rail-placement-focus"))).unwrap_or_default();
    let page_field =
        TextField::new("Current page", Bind::bound(&mut view.page_input)).id(input_id).centred().select_on_focus().select_all(reselect).submits();
    let page_field = if focus_page { page_field.request_focus(focus::FocusRequest::Take) } else { page_field };
    let edit = page_field.show_at(ui, field_rect);
    if !edit.events.is_empty() {
        view.page_input_draft = true;
    }
    if edit.submitted {
        let typed = view.page_input.clone();
        view.go_to_typed(&typed, &labels);
        view.page_input_draft = false;
    }
    if edit.escaped {
        view.page_input_draft = false;
    }
    // Navigation updates the box, never text being typed into it: the field keeps the focus after Enter, and its
    // focus is on its text part, which counts as the field.
    if !(view.page_input_draft && focus::is_focused(ui.ctx(), edit.response.id)) {
        view.page_input_draft = false;
        view.page_input = view.current_page_label(labels.get(view.current()).map(String::as_str));
    }

    let label = labels.get(current).map_or("", String::as_str);
    // Out of range (an empty document) reads "Page 0 of 0", never past the end.
    let shown = if current < page_count { current + 1 } else { page_count };
    let of = crate::i18n::fmt(crate::i18n::t("Page {p} of {n}"), &[("p", &shown.to_string()), ("n", &page_count.to_string())]);
    let position = super::page_position(current, page_count, label);
    // "1488/1500" has no space to wrap at and is wider than the rail: it breaks after the slash instead.
    let one_line =
        ui.fonts_mut(|fonts| fonts.layout_no_wrap(position.clone(), egui::FontId::proportional(caption_size), egui::Color32::PLACEHOLDER).size().x);
    if top {
        Text::new(position).role(TypeRole::Caption).tooltip(of).show(ui);
    } else {
        let position = if one_line > ui.available_width() { position.replacen('/', "/\n", 1) } else { position };
        ui.vertical_centered(|ui| Text::new(position).role(TypeRole::Caption).tooltip(of).show(ui));
    }

    IconButton::command(IconId::new("chevron_left"), "view.previous_view").show(ui);
    IconButton::command(IconId::new("chevron_right"), "view.next_view").show(ui);
    IconButton::command(IconId::new("chevron_up"), "view.previous_page").show(ui);
    IconButton::command(IconId::new("chevron_down"), "view.next_page").show(ui);

    // The percent suffix and three digits need the rail's full width, not an icon button's width.
    // In a row the field takes a fixed width, not what is left.
    let zoom_width = if top { field_size.x * 1.75 } else { ui.available_width() };
    let zoom_size = egui::vec2(zoom_width, field_size.y);
    let (zoom_rect, _) = ui.allocate_exact_size(zoom_size, egui::Sense::hover());
    if let Some(edited) = zoom_field(ui, zoom_rect, view.canvas_view(), page_size) {
        view.apply_canvas_view(&edited);
    }

    IconButton::command(IconId::new("zoom_in"), "view.zoom.in").show(ui);
    IconButton::command(IconId::new("zoom_out"), "view.zoom.out").show(ui);
    ToggleButton::command("view.full_screen").icon(IconId::new("monitor")).icon_only().show(ui);
    IconButton::command(IconId::new("maximize_2"), "view.fit_toggle").label(crate::commands::control_label("view.fit_toggle")).show(ui);
    IconButton::command(IconId::new("rotate_cw"), "view.rotate.cw").show(ui);

    // The rows' marks come from the commands' checked state (the catalog), not from here.
    let display_icon = if view.view.display == PageDisplay::Single { "file-text" } else { "columns-2" };
    let display = IconButton::new(IconId::new(display_icon)).label("Page display").popup(PopupKind::Menu).show(ui);
    Menu::new("Page display").opened_by(&display.response, Trigger::Press).show(ui, |ui, _| {
        for command in [
            "view.layout.single",
            "view.layout.two_up",
            "view.continuous",
            "view.page_gaps",
            "view.layout.cover",
            "view.fit_width_scrolling",
            "view.fit_one_page",
            "view.zoom.actual_size",
            "view.zoom.page_level",
            "view.fit_visible",
            "view.read_mode",
            "view.full_screen",
        ] {
            MenuItem::command(command).show(ui);
        }
    });

    if !top {
        // Share one footer row so the additional action does not crowd the scrollable rail buttons.
        let (icon, side_command) = if rail_on_right { ("panel_left", "view.rail.left") } else { ("panel_right", "view.rail.right") };
        let row_height = Env::of(ui).tokens.size.control.md;
        let (row, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), row_height), egui::Sense::hover());
        let left = egui::Rect::from_min_max(row.min, egui::pos2(row.center().x, row.bottom()));
        let right = egui::Rect::from_min_max(egui::pos2(row.center().x, row.top()), row.max);
        IconButton::command(IconId::new(icon), side_command).show_at(ui, left);
        IconButton::command(IconId::new("rows-3"), "view.rail.top").show_at(ui, right);
    }
}

/// The rail's zoom field: the zoom in percent of the page's actual size, written as a whole number so it fits the
/// narrow rail ("172%", not "172.4%"). Typing still takes decimals and `a/b` ratios; the zoom ladder's own steps
/// keep their exact value, only the text is rounded. Non-positive entries are refused, and a zoom past the page's
/// range is brought inside it. Returns the view to apply.
fn zoom_field(ui: &mut Ui, rect: egui::Rect, view: Option<CanvasView>, page: Size) -> Option<CanvasView> {
    let env = Env::of(ui);
    // One view unit is one document point, so 100 % is the page's actual size.
    let percent = view.as_ref().map(|view| zoom::device(view, 1.0) * 100.0);
    // No range on the field itself: it would raise a typed 0 to the range's floor instead of refusing it.
    let shown = NumberField::new("Zoom", Bind::given(percent))
        .codec(env.units().zoom_codec().at_most(0))
        .unit_kind(UnitKind::Percent)
        .enabled(view.is_some())
        .show_at(ui, rect);
    let (current, percent) = (view?, percent?);
    let typed = (*shown.edit.events.committed()?).filter(|typed| *typed > 0.0)?;
    // The page's zoom range widened to the current zoom, so the field never pulls the zoom back.
    let range = ZoomLadder::percent_range(percent / 100.0, page);
    let typed = typed.clamp(*range.start(), *range.end());
    Some(zoom::with_device(&current, typed / 100.0, page, 1.0))
}
