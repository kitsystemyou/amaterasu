use amaterasu::prelude::*;

struct MediaPanelState {
    playing: Signal<bool>,
    speed: Signal<&'static str>,
    generations: Signal<u32>,
}

fn main() -> Result<(), BackendError> {
    let state = MediaPanelState {
        playing: Signal::new(false),
        speed: Signal::new("1.0x"),
        generations: Signal::new(0),
    };

    App::new(state, |state, ctx| {
        let is_playing = state.playing.get();
        let active_speed = state.speed.get();
        let gen_count = state.generations.get();

        let play_sig = state.playing.clone();
        let gen_sig = state.generations.clone();
        let speed_075 = state.speed.clone();
        let speed_100 = state.speed.clone();
        let speed_125 = state.speed.clone();

        let status_badge = if is_playing {
            badge("Playing").accent()
        } else {
            badge("Ready").outline()
        };

        let play_label = if is_playing { "||" } else { "▶" };

        WindowView::new(
            "Amaterasu Modern Rounded UI",
            560.0,
            340.0,
            v_stack()
                .padding(20.0)
                .gap(14.0)
                .child(
                    h_stack()
                        .gap(10.0)
                        .align_items(AlignItems::Center)
                        .child(
                            label(format!(
                                "DPI {} | Theme {:?}",
                                ctx.dpi.dpi(),
                                ctx.resolved_theme
                            ))
                            .key("header-meta"),
                        )
                        .child(spacer())
                        .child(status_badge.key("status-badge")),
                )
                .child(
                    card()
                        .key("playback-card")
                        .gap(12.0)
                        .child(
                            h_stack()
                                .gap(12.0)
                                .align_items(AlignItems::Center)
                                .child(
                                    circle_button(play_label, 42.0)
                                        .key("btn-play")
                                        .accent()
                                        .a11y_label("Toggle Playback")
                                        .on_click(move || play_sig.update(|p| *p = !*p)),
                                )
                                .child(
                                    pill_button("Generate Audio")
                                        .key("btn-generate")
                                        .accent()
                                        .flex_grow(1.0)
                                        .on_click(move || gen_sig.update(|c| *c += 1)),
                                )
                                .child(label(format!("Runs: {gen_count}")).key("runs-lbl")),
                        )
                        .child(
                            h_stack()
                                .gap(8.0)
                                .align_items(AlignItems::Center)
                                .child(label("Speed:").key("speed-lbl"))
                                .child(
                                    pill_button("0.75x")
                                        .key("speed-075")
                                        .variant(if active_speed == "0.75x" {
                                            VisualVariant::Accent
                                        } else {
                                            VisualVariant::Subtle
                                        })
                                        .on_click(move || speed_075.set("0.75x")),
                                )
                                .child(
                                    pill_button("1.0x")
                                        .key("speed-100")
                                        .variant(if active_speed == "1.0x" {
                                            VisualVariant::Accent
                                        } else {
                                            VisualVariant::Subtle
                                        })
                                        .on_click(move || speed_100.set("1.0x")),
                                )
                                .child(
                                    pill_button("1.25x")
                                        .key("speed-125")
                                        .variant(if active_speed == "1.25x" {
                                            VisualVariant::Accent
                                        } else {
                                            VisualVariant::Outline
                                        })
                                        .on_click(move || speed_125.set("1.25x")),
                                ),
                        ),
                )
                .child(
                    h_stack()
                        .gap(8.0)
                        .child(button("Standard Rounded (6 DIP)").key("btn-std"))
                        .child(button("Sharp Corner").key("btn-sharp").sharp().outline()),
                ),
        )
        .backdrop(Backdrop::Mica)
        .theme_mode(ThemeMode::System)
    })
    .run()
}
