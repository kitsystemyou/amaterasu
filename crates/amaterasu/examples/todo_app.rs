use amaterasu::prelude::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Filter {
    All,
    Active,
    Completed,
}

#[derive(Clone)]
struct TodoItem {
    id: u64,
    title: String,
    done: bool,
}

struct TodoState {
    draft: Signal<String>,
    items: Signal<Vec<TodoItem>>,
    filter: Signal<Filter>,
    next_id: Signal<u64>,
    selected_index: Signal<Option<usize>>,
}

const HOTKEY_QUICK_ADD: u32 = 1;
const TRAY_ADD_SAMPLE: u32 = 100;
const TRAY_CLEAR_DONE: u32 = 101;

fn add_todo(state: &TodoState, title: String) {
    let trimmed = title.trim().to_string();
    if trimmed.is_empty() {
        return;
    }
    let id = state.next_id.get();
    state.next_id.set(id + 1);
    state.items.update(|list| {
        list.push(TodoItem {
            id,
            title: trimmed,
            done: false,
        });
    });
    state.draft.set(String::new());
}

fn main() -> Result<(), BackendError> {
    let state = TodoState {
        draft: Signal::new(String::new()),
        items: Signal::new(vec![
            TodoItem {
                id: 1,
                title: "Verify Per-Monitor DPI v2 scaling".into(),
                done: true,
            },
            TodoItem {
                id: 2,
                title: "Test Japanese IME input in native EDIT control".into(),
                done: false,
            },
        ]),
        filter: Signal::new(Filter::All),
        next_id: Signal::new(3),
        selected_index: Signal::new(None),
    };

    App::new(state, |state, _ctx| {
        let draft_val = state.draft.get();
        let active_filter = state.filter.get();
        let all_items = state.items.get();

        let visible_items: Vec<TodoItem> = all_items
            .iter()
            .filter(|item| match active_filter {
                Filter::All => true,
                Filter::Active => !item.done,
                Filter::Completed => item.done,
            })
            .cloned()
            .collect();

        let list_labels: Vec<String> = visible_items
            .iter()
            .map(|item| {
                let mark = if item.done { "[x]" } else { "[ ]" };
                format!("{mark} {}", item.title)
            })
            .collect();

        let draft_on_change = state.draft.clone();
        let draft_for_add = state.draft.clone();
        let items_for_add = state.items.clone();
        let next_id_for_add = state.next_id.clone();

        let filter_all = state.filter.clone();
        let filter_active = state.filter.clone();
        let filter_done = state.filter.clone();
        let selected_sig = state.selected_index.clone();

        let mut root = v_stack()
            .padding(16.0)
            .gap(10.0)
            .child(
                h_stack()
                    .gap(8.0)
                    .child(
                        text_input(draft_val)
                            .key("todo-input")
                            .placeholder("Enter a task (IME supported)...")
                            .a11y_label("New task title")
                            .flex_grow(1.0)
                            .on_change(move |text| draft_on_change.set(text.to_string())),
                    )
                    .child(
                        button("Add")
                            .key("todo-add")
                            .a11y_label("Add task")
                            .on_click(move || {
                                let text = draft_for_add.get();
                                let trimmed = text.trim().to_string();
                                if !trimmed.is_empty() {
                                    let id = next_id_for_add.get();
                                    next_id_for_add.set(id + 1);
                                    items_for_add.update(|list| {
                                        list.push(TodoItem {
                                            id,
                                            title: trimmed,
                                            done: false,
                                        });
                                    });
                                    draft_for_add.set(String::new());
                                }
                            }),
                    ),
            )
            .child(
                h_stack()
                    .gap(8.0)
                    .child(
                        button("All")
                            .key("filter-all")
                            .on_click(move || filter_all.set(Filter::All)),
                    )
                    .child(
                        button("Active")
                            .key("filter-active")
                            .on_click(move || filter_active.set(Filter::Active)),
                    )
                    .child(
                        button("Completed")
                            .key("filter-done")
                            .on_click(move || filter_done.set(Filter::Completed)),
                    )
                    .child(spacer())
                    .child(label(format!("{} items", visible_items.len())).key("item-count")),
            );

        for item in &visible_items {
            let items_sig = state.items.clone();
            let item_id = item.id;
            root = root.child(
                checkbox(item.title.clone(), item.done)
                    .key(format!("todo-item-{}", item.id))
                    .on_toggle(move |checked| {
                        items_sig.update(|list| {
                            if let Some(target) = list.iter_mut().find(|i| i.id == item_id) {
                                target.done = checked;
                            }
                        });
                    }),
            );
        }

        root = root.child(
            list_view(list_labels)
                .key("summary-list")
                .selected(state.selected_index.get())
                .flex_grow(1.0)
                .on_select(move |idx| selected_sig.set(Some(idx))),
        );

        WindowView::new("Amaterasu Todo", 560.0, 440.0, root)
            .backdrop(Backdrop::MicaAlt)
            .theme_mode(ThemeMode::System)
            .tray(TrayIconSpec::new("Amaterasu Todo").with_menu(vec![
                TrayMenuItem::new(TRAY_ADD_SAMPLE, "Quick Add Sample"),
                TrayMenuItem::new(TRAY_CLEAR_DONE, "Clear Completed"),
            ]))
            .hotkey(HotkeySpec::new(
                HOTKEY_QUICK_ADD,
                Modifiers::CTRL | Modifiers::ALT,
                'N',
            ))
    })
    .on_hotkey(|state, id| {
        if id == HOTKEY_QUICK_ADD {
            add_todo(state, "Quick task via Ctrl+Alt+N".to_string());
        }
    })
    .on_tray_menu(|state, id| match id {
        TRAY_ADD_SAMPLE => add_todo(state, "Task from system tray".to_string()),
        TRAY_CLEAR_DONE => state.items.update(|list| list.retain(|i| !i.done)),
        _ => {}
    })
    .run()
}
