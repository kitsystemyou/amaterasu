use amaterasu::prelude::*;

struct DemoState {
    query: Signal<String>,
    accepted: Signal<bool>,
    submissions: Signal<u32>,
}

fn main() {
    let state = DemoState {
        query: Signal::new(String::new()),
        accepted: Signal::new(false),
        submissions: Signal::new(0),
    };

    let app = App::new(state, |state, ctx| {
        let query_sig = state.query.clone();
        let accepted_sig = state.accepted.clone();
        let sub_sig = state.submissions.clone();
        let current_query = state.query.get();
        let is_accepted = state.accepted.get();

        WindowView::new(
            "Headless Verification Demo",
            500.0,
            320.0,
            v_stack()
                .padding(20.0)
                .gap(12.0)
                .child(
                    label(format!(
                        "Theme: {:?} | DPI: {} | Submissions: {}",
                        ctx.resolved_theme,
                        ctx.dpi.dpi(),
                        state.submissions.get()
                    ))
                    .key("status-label"),
                )
                .child(
                    text_input(current_query)
                        .key("ime-input")
                        .placeholder("日本語入力テスト")
                        .a11y_label("Japanese Search Query")
                        .on_change(move |text| query_sig.set(text.to_string())),
                )
                .child(
                    checkbox("Enable Fluent Mica", is_accepted)
                        .key("mica-check")
                        .a11y_label("Enable Fluent Mica Backdrop")
                        .on_toggle(move |checked| accepted_sig.set(checked)),
                )
                .child(
                    button("Submit")
                        .key("submit-btn")
                        .disabled(!is_accepted)
                        .a11y_label("Submit Form")
                        .on_click(move || sub_sig.update(|c| *c += 1)),
                ),
        )
        .backdrop(Backdrop::Mica)
        .theme_mode(ThemeMode::System)
    });

    let mut session = app.mount_headless();

    // 1. Verify UI Automation accessibility labels
    session.assert_a11y_label("ime-input", "Japanese Search Query");
    session.assert_a11y_label("mica-check", "Enable Fluent Mica Backdrop");
    session.assert_a11y_label("submit-btn", "Submit Form");

    // 2. Disabled button ignores clicks until checkbox is toggled
    session.click("submit-btn");
    assert_eq!(session.state().submissions.get(), 0);

    // 3. Simulate Japanese IME input & toggle checkbox
    session
        .type_text("ime-input", "天照フレームワーク")
        .toggle("mica-check")
        .click("submit-btn");

    assert_eq!(session.state().query.get(), "天照フレームワーク");
    assert!(session.state().accepted.get());
    assert_eq!(session.state().submissions.get(), 1);

    // 4. Verify Per-Monitor DPI v2 scaling (96 DPI -> 144 DPI = 1.5x)
    let rect_96 = session.rect("ime-input").expect("logical rect");
    let phys_96 = session
        .physical_rect("ime-input")
        .expect("96 dpi physical rect");
    session.set_dpi(144);
    let phys_144 = session
        .physical_rect("ime-input")
        .expect("144 dpi physical rect");
    assert_eq!(phys_96.width, rect_96.width.round() as i32);
    assert_eq!(phys_144.width, (rect_96.width * 1.5).round() as i32);

    // 5. Verify OS dark mode token switching
    session.set_system_theme(SystemTheme::Dark);
    assert_eq!(session.tokens().theme, SystemTheme::Dark);
    assert_eq!(
        session.tokens().background,
        FluentTokens::for_theme(SystemTheme::Dark).background
    );

    println!("All headless assertions passed!");
    println!(
        "  IME Text: {}",
        session.node("ime-input").expect("ime-input").props.text
    );
    println!(
        "  96 DPI px: {}x{} -> 144 DPI px: {}x{}",
        phys_96.width, phys_96.height, phys_144.width, phys_144.height
    );
    println!(
        "  Dark Theme Surface RGB: ({}, {}, {})",
        session.tokens().surface.r,
        session.tokens().surface.g,
        session.tokens().surface.b
    );
}
