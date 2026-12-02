use amaterasu::prelude::*;

struct CounterState {
    count: Signal<i32>,
    label_text: Computed<String>,
}

fn main() -> Result<(), BackendError> {
    let count = Signal::new(0);
    let count_for_computed = count.clone();
    let label_text = Computed::new(move || {
        let val = count_for_computed.get();
        format!("Current Count: {val}")
    });

    let state = CounterState { count, label_text };

    App::new(state, |state, ctx| {
        let inc = state.count.clone();
        let dec = state.count.clone();
        let reset = state.count.clone();

        let theme_name = match ctx.resolved_theme {
            SystemTheme::Light => "Light",
            SystemTheme::Dark => "Dark",
        };

        WindowView::new(
            "Amaterasu Counter",
            440.0,
            240.0,
            v_stack()
                .padding(20.0)
                .gap(12.0)
                .child(
                    label(format!(
                        "{} (Theme: {}, DPI: {})",
                        state.label_text.get(),
                        theme_name,
                        ctx.dpi.dpi()
                    ))
                    .key("count-label"),
                )
                .child(divider())
                .child(
                    h_stack()
                        .gap(8.0)
                        .child(
                            button("Increment")
                                .key("btn-inc")
                                .flex_grow(1.0)
                                .a11y_label("Increment counter by one")
                                .on_click(move || inc.update(|n| *n += 1)),
                        )
                        .child(
                            button("Decrement")
                                .key("btn-dec")
                                .flex_grow(1.0)
                                .a11y_label("Decrement counter by one")
                                .on_click(move || dec.update(|n| *n -= 1)),
                        )
                        .child(
                            button("Reset")
                                .key("btn-reset")
                                .on_click(move || reset.set(0)),
                        ),
                ),
        )
        .backdrop(Backdrop::Mica)
        .theme_mode(ThemeMode::System)
    })
    .run()
}
