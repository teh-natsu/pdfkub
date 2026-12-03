//! The view rail: the end slot's column of view controls (dock side, page display, rotation, fit, zoom, page
//! stepping, history and the page box) for the active document.

use craft::behavior::canvas::zoom;
use craft::behavior::kurbo::Size;
use craft::behavior::{CanvasView, ZoomLadder};
use craft::behavior::{DockSide, IconId};
use craft::pages::PageDisplay;
use craft::theme::TypeRole;
use craft::ui::buttons::IconButton;
use craft::ui::contract::{Bind, PopupKind, Props as _, Show as _, ShowContainer as _, Trigger};
use craft::ui::display::Text;
use craft::ui::menu::{Menu, MenuItem};
use craft::ui::runtime::env::{Env, UnitKind};
use craft::ui::runtime::focus;
use craft::ui::text::{NumberField, TextField};
use egui::Ui;

use crate::PdfKubApp;

/// Shows the rail's view cluster; nothing without an active document or a current page to view. The cluster
/// stands centred in the rail, under the panel buttons above it.
pub(crate) fn show(app: &mut PdfKubApp, ui: &mut Ui) {
    ui.vertical_centered(|ui| cluster(app, ui));
}

fn cluster(app: &mut PdfKubApp, ui: &mut Ui) {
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

    let (field_size, inset) = {
        let env = Env::of(ui);
        (egui::vec2(env.tokens.size.rail.button, env.tokens.size.control.md), env.tokens.size.control.md / 15.0)
    };
    // Taken once, in the pass that shows the field, also while the field is not focused.
    let reselect = std::mem::take(&mut view.page_input_reselect);
    let input_id = view.page_input_id();
    let (field_rect, _) = ui.allocate_exact_size(field_size, egui::Sense::hover());
    let edit = TextField::new("Current page", Bind::bound(&mut view.page_input))
        .id(input_id)
        .select_on_focus()
        .select_all(reselect)
        .submits()
        .show_at(ui, field_rect);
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
    // A gap keeps the count clear of the box's border.
    ui.add_space(2.0 * inset);
    Text::new(super::page_position(current, page_count, label)).role(TypeRole::Caption).tooltip(of).show(ui);

    IconButton::command(IconId::new("chevron_left"), "view.previous_view").show(ui);
    IconButton::command(IconId::new("chevron_right"), "view.next_view").show(ui);
    IconButton::command(IconId::new("chevron_up"), "view.previous_page").show(ui);
    IconButton::command(IconId::new("chevron_down"), "view.next_page").show(ui);

    // The percent suffix and three digits need the rail's full width, not an icon button's width, less an inset
    // at each side so the field's border stays inside the window when the rail stands at its edge.
    let zoom_size = egui::vec2((ui.available_width() - 2.0 * inset).max(field_size.x), field_size.y);
    let (zoom_rect, _) = ui.allocate_exact_size(zoom_size, egui::Sense::hover());
    if let Some(edited) = zoom_field(ui, zoom_rect, view.canvas_view(), page_size) {
        view.apply_canvas_view(&edited);
    }

    IconButton::command(IconId::new("zoom_in"), "view.zoom.in").show(ui);
    IconButton::command(IconId::new("zoom_out"), "view.zoom.out").show(ui);
    IconButton::command(IconId::new("maximize_2"), "view.fit_toggle").show(ui);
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

    if rail_on_right {
        IconButton::command(IconId::new("panel_left"), "view.rail.left").show(ui);
    } else {
        IconButton::command(IconId::new("panel_right"), "view.rail.right").show(ui);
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
