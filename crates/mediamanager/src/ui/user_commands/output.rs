use gpui_kit::component::WindowExt as _;
use gpui_kit::component::dialog::DialogContent;
use gpui_kit::{
    InteractiveElement as _, ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _, div, px,
};
use mm_domain::ids::JobId;

use crate::app::backend::Backend;
use crate::app::i18n::t;
use crate::ui::theme::theme;
use crate::ui::widgets::controls::PushButton;

/// Opens what the commands of a job wrote by now.
pub fn output_button(job: JobId) -> PushButton {
    let id = ("output", u64::try_from(job.0).unwrap_or_default());
    PushButton::new(id, t("job.output")).on_click(move |_, window, cx| {
        let text = Backend::app(cx).map_or_default(|app| app.job_output(job));
        let text = SharedString::from(if text.is_empty() { t("command.no_output").to_owned() } else { text });
        window.open_dialog(cx, move |dialog, _, cx| {
            let theme = theme(cx);
            let text = text.clone();
            let colors = theme.colors.clone();
            let radius = theme.radius_control;
            dialog.w(px(720.)).rounded(theme.radius_panel).title(t("job.output_title")).content(
                move |body: DialogContent, _, _| {
                    body.child(
                        div()
                            .id("output")
                            .debug_selector(|| "output".into())
                            .max_h(px(420.))
                            .overflow_y_scroll()
                            .p(px(12.))
                            .rounded(radius)
                            .bg(colors.surface_sunken)
                            .child(text.clone()),
                    )
                },
            )
        });
    })
}
