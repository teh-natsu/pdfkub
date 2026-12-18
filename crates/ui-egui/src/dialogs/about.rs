//! Help ▸ About: PdfKub's own one-page dialog. Its icon, name, version and the fonts and libraries
//! it is built with, and a plain-text credit to upstream (PdfKub is based on PdfCraft, NOTICE). No
//! Contributors or Models tab and no project links: the owner's choice for PdfKub. Copy version info
//! puts the version, build, machine and renderer on the clipboard, as upstream's About does.

use craft::behavior::IconId;
use craft::ui::buttons::Button;
use craft::ui::contract::{Bind, Show as _};
use craft::ui::dialog::{DialogId, DialogResult, DialogStack, StackDialog, dialog_id};
use craft::ui::display::{Picture, PictureSize, Shade, Text};
use craft::ui::list::ThumbSize;
use craft::ui::patterns::form_dialogs::{AboutTab, FormDialog};
use craft::ui::sections::{DialogRole, FooterButton};
use craft::ui::style::TypeRole;
use egui::Ui;

use crate::PdfKubApp;

/// PdfKub's app icon, drawn through the framework's SVG picture.
const ICON: &[u8] = include_bytes!("../../../../assets/app-icon/pdfkub.svg");

/// The About dialog, owned by the dialog host.
pub(crate) struct AboutDialog {
    id: DialogId,
    /// Copy version info was pressed; the app copies on its next pass.
    copy: bool,
}

impl StackDialog for AboutDialog {
    type Result = ();

    fn id(&self) -> DialogId {
        self.id
    }

    fn show(&mut self, ui: &mut Ui, _: &DialogStack) -> Option<DialogResult<()>> {
        let close = FooterButton::new(tl!("Close").to_string(), DialogRole::Cancel);
        let mut nothing = ();
        let copy = &mut self.copy;
        let out = FormDialog::new(tl!("About PdfKub").to_string(), Bind::bound(&mut nothing)).shaped(|d| d.buttons([close])).show(ui, |ui, _, _| {
            let _ = Picture::svg("PdfKub".to_string(), ICON).extent(PictureSize::Thumb(ThumbSize::Medium)).show(ui);
            let _ = Text::new("PdfKub".to_string()).role(TypeRole::Heading).show(ui);
            let _ = Text::new(crate::i18n::fmt(tl!("Version {v}"), &[("v", &pdfcraft_engine::build_info::version())])).show(ui);
            let _ = Text::new(
                "Rendering: hayro (bootstrap) · UI: egui · Icons: Lucide (ISC) · Fonts: Inter, Noto Sans Thai, Sriracha, JetBrains Mono, Dancing Script (OFL)"
                    .to_string(),
            )
            .role(TypeRole::Caption)
            .shade(Shade::Muted)
            .show(ui);
            let _ = Text::new(tl!("Based on PdfCraft by the ArtCraft team.").to_string()).shade(Shade::Muted).show(ui);
            if Button::new(tl!("Copy version info").to_string()).icon(IconId::new("copy")).show(ui).clicked() {
                *copy = true;
            }
            true
        });
        out.closed.map(|_| DialogResult::Cancel)
    }
}

impl PdfKubApp {
    /// Opens the About window (Help ▸ About, `help.about`). `_tab` is upstream's tab choice; PdfKub's
    /// About has one page.
    pub(crate) fn open_about(&mut self, _tab: AboutTab) {
        crate::dialogs::host::open(self, AboutDialog { id: dialog_id("about"), copy: false });
    }

    /// Copies the version info when the About window's button asked for it.
    pub(crate) fn about_pass(&mut self, _ctx: &egui::Context) {
        let asked = self.dialogs.get_mut::<AboutDialog>().is_some_and(|d| std::mem::take(&mut d.copy));
        if asked {
            self.copy_about_text();
        }
    }

    /// Puts the version, build, machine and renderer on the clipboard and says so.
    fn copy_about_text(&mut self) {
        let text = pdfcraft_engine::build_info::about_text_here(
            self.build_version.as_deref(),
            self.build_commit.as_deref(),
            self.build_date.as_deref(),
            self.renderer.as_deref(),
        );
        self.cancel_text_copies();
        if self.put_text(&text) {
            self.notify_tr("Copied the version info");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use craft::host::queue::{JobQueue, Priority, QueueOptions};
    use craft::host::{ManualJobs, Wake};
    use craft::platform::clipboard::{Clipboard, EventClipboard};

    use super::PdfKubApp;

    #[test]
    fn about_copy_keeps_the_report_when_an_older_document_copy_finishes() {
        for finished in [false, true] {
            let recorded = Arc::new(Mutex::new(Vec::new()));
            let writes = recorded.clone();
            let mut app = PdfKubApp::for_unit_tests();
            app.clipboard = Clipboard::new(EventClipboard::new(
                || 0,
                move |flavors| {
                    writes.lock().unwrap().push(flavors[0].data.clone());
                    Ok(0)
                },
            ));
            app.create_blank();
            app.text_copies = JobQueue::new(Arc::new(ManualJobs::new()), Wake::none(), QueueOptions::default());
            let id = app.views[0].id;
            app.text_copies.submit(id, Priority::BACKGROUND, |_| crate::state::CopyStep::Done("Older document text".into()));
            if finished {
                assert!(app.text_copies.finish(std::time::Duration::from_secs(1)));
            }
            app.copy_about_text();
            assert!(app.text_copies.finish(std::time::Duration::from_secs(1)));
            app.drain_text_copies(&egui::Context::default());
            let writes = recorded.lock().unwrap();
            assert_eq!(writes.len(), 1);
            assert!(std::str::from_utf8(&writes[0]).unwrap().starts_with("PdfKub "));
        }
    }
}
