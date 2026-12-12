use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use optics_app::Frame;
use optics_app::ui::patterns::{ComboBox, ComboBoxItem, Nav, ToastLevel, ToastQueue, nav_replace};
use optics_app::ui::{Icon, TextBuf};
use optics_app::window;
use serde_json::json;

use crate::events::{Event, EventWorker};
use crate::model::{ConfigEntry, Snapshot, rpc};
use crate::platform_config::{DisplaySettings, FONT_FAMILIES, PlatformConfig};

/// Menu labels for [`FONT_FAMILIES`], in the same order.
const FONT_FAMILY_LABELS: [&str; 4] = ["System default", "Sans", "Serif", "Monospace"];
const PAGE_TITLES: [&str; 4] = ["Appearance", "Input", "Shortcuts", "Advanced"];

const REFRESH_RETRY: Duration = Duration::from_secs(2);
const PLATFORM_SAVE_DELAY: Duration = Duration::from_millis(250);

enum Action {
    UseLanguage(String),
    UseEngine { kind: String, name: String },
    SetConfig { key: String, value: String },
    UnsetConfig(String),
    Invoke { engine: String, command: String },
    Refresh,
}

pub struct AppState {
    page: u32,
    pending_page: Option<u32>,
    snapshot: Snapshot,
    connected: bool,
    status: String,
    toasts: ToastQueue,
    last_refresh: Instant,
    events: Option<EventWorker>,
    buffers: HashMap<String, TextBuf>,
    dirty: HashSet<String>,
    expanded_sections: HashSet<String>,

    platform: Option<PlatformConfig>,
    platform_error: Option<String>,
    platform_save_at: Option<Instant>,
    theme: usize,
    candidate_layout: usize,
    font_size: f32,
    /// Index into [`FONT_FAMILIES`].
    font_family: i32,
    panel_mode_indicator: bool,
    anchor_probe: bool,
    anchor_probe_timeout_ms: f32,
}

impl AppState {
    pub fn new() -> Self {
        let (platform, platform_error) = match PlatformConfig::load() {
            Ok(config) => (Some(config), None),
            Err(error) => (None, Some(error.to_string())),
        };

        let theme = platform
            .as_ref()
            .map(|config| match config.theme() {
                "light" => 1,
                "dark" => 2,
                _ => 0,
            })
            .unwrap_or(0);
        let candidate_layout = platform
            .as_ref()
            .map(|config| usize::from(config.candidate_layout() == "vertical"))
            .unwrap_or(0);
        let font_size = platform
            .as_ref()
            .map(|config| config.font_size() as f32)
            .unwrap_or(11.0);
        let font_family = FONT_FAMILIES
            .iter()
            .position(|candidate| {
                platform
                    .as_ref()
                    .is_some_and(|config| config.font_family() == *candidate)
            })
            .unwrap_or(0) as i32;
        let panel_mode_indicator = platform
            .as_ref()
            .is_some_and(PlatformConfig::panel_mode_indicator);
        let anchor_probe = platform.as_ref().is_none_or(PlatformConfig::anchor_probe);
        let anchor_probe_timeout_ms = platform
            .as_ref()
            .map(|config| config.anchor_probe_timeout_ms() as f32)
            .unwrap_or(150.0);

        let mut state = Self {
            page: 0,
            pending_page: None,
            snapshot: Snapshot::default(),
            connected: false,
            status: String::new(),
            toasts: ToastQueue::new(),
            last_refresh: Instant::now() - REFRESH_RETRY,
            events: Some(EventWorker::start()),
            buffers: HashMap::new(),
            dirty: HashSet::new(),
            expanded_sections: HashSet::new(),
            platform,
            platform_error,
            platform_save_at: None,
            theme,
            candidate_layout,
            font_size,
            font_family,
            panel_mode_indicator,
            anchor_probe,
            anchor_probe_timeout_ms,
        };
        state.refresh();
        state
    }

    pub fn frame(&mut self, frame: &mut Frame) {
        self.poll_events();
        self.flush_platform_if_due();

        let theme = frame.theme();
        let mut action = None;
        frame
            .column()
            .flex(1.0)
            .gap(12.0)
            .padding(16.0)
            .show(|frame| {
                frame.row().gap(12.0).items_center().show(|frame| {
                    frame.heading("Typio Settings", 1);
                    frame.flex(1.0);
                    frame.spacer(1.0);
                    if self.connected {
                        frame.badge(
                            &format!("Connected · {}", self.snapshot.daemon_version),
                            theme.success().raw(),
                            true,
                        );
                    } else {
                        frame.badge("Daemon unavailable", theme.warning().raw(), true);
                    }
                    if frame.button("Refresh") {
                        action = Some(Action::Refresh);
                    }
                });
                frame.separator();
                frame.row().flex(1.0).gap(12.0).show(|frame| {
                    self.sidebar(frame);
                    frame
                        .scroll_area("settings-content")
                        .flex(1.0)
                        .show(|frame| {
                            frame.column().gap(12.0).padding(4.0).show(|frame| {
                                let nav = Nav::new("settings-nav", PAGE_TITLES.len() as u32)
                                    .gap(12.0)
                                    .titles(&PAGE_TITLES);
                                let mut route = self.page;
                                let pending = self.pending_page.take();
                                let active = pending.unwrap_or(route);
                                nav.show(frame, &mut route, |frame| {
                                    // The sidebar selects pages like tabs and the
                                    // window offers no back/forward control, so a
                                    // selection replaces the current entry instead
                                    // of growing an unreachable history.
                                    if let Some(target) = pending {
                                        nav_replace(frame, target);
                                    }
                                    match active {
                                        0 => self.appearance_page(frame),
                                        1 => self.input_page(frame, &mut action),
                                        2 => self.shortcuts_page(frame, &mut action),
                                        _ => self.advanced_page(frame, &mut action),
                                    }
                                });
                                self.page = route;
                            });
                        });
                });
                frame.separator();
                frame.text(&self.status).size(12.0).ellipsis().show();
            });

        self.toasts.show(frame);

        if let Some(action) = action {
            self.apply(action);
        }
    }

    fn sidebar(&mut self, frame: &mut Frame) {
        frame
            .column()
            .width(190.0)
            .gap(4.0)
            .padding(4.0)
            .show(|frame| {
                for (index, label) in PAGE_TITLES.iter().enumerate() {
                    let target = index as u32;
                    if frame.selectable(label, self.page == target) && self.page != target {
                        self.pending_page = Some(target);
                    }
                }
            });
    }

    fn appearance_page(&mut self, frame: &mut Frame) {
        frame.heading("Appearance", 2);
        frame.label("Panel rendering and candidate-window behavior.");
        if let Some(error) = &self.platform_error {
            frame
                .text(&format!("platform.toml is not editable: {error}"))
                .size(12.0)
                .show();
        }

        let mut changed = false;
        frame.row().gap(12.0).items_center().show(|frame| {
            frame.text("Theme").width(140.0).show();
            changed |= frame.segmented(
                "appearance_theme",
                &mut self.theme,
                &["System", "Light", "Dark"],
            );
        });
        frame.row().gap(12.0).items_center().show(|frame| {
            frame.text("Candidate layout").width(140.0).show();
            changed |= frame.segmented(
                "appearance_candidate_layout",
                &mut self.candidate_layout,
                &["Horizontal", "Vertical"],
            );
        });
        changed |= frame.slider("Font size", &mut self.font_size, 6.0, 72.0);
        frame
            .text(&format!("{:.0} pt", self.font_size))
            .size(12.0)
            .show();
        let font_items: Vec<ComboBoxItem> = FONT_FAMILY_LABELS
            .iter()
            .map(|label| ComboBoxItem::new(*label))
            .collect();
        frame.row().gap(12.0).items_center().show(|frame| {
            frame.text("Font family").width(140.0).show();
            changed |= ComboBox::new("appearance_font_family")
                .show(frame, &font_items, &mut self.font_family)
                .changed;
        });
        changed |= frame.checkbox(
            "Show input mode in the panel",
            &mut self.panel_mode_indicator,
        );

        frame.separator();
        frame.heading("Placement", 2);
        changed |= frame.checkbox("Probe the compositor anchor", &mut self.anchor_probe);
        changed |= frame.slider(
            "Anchor probe timeout",
            &mut self.anchor_probe_timeout_ms,
            25.0,
            1000.0,
        );
        frame
            .text(&format!("{:.0} ms", self.anchor_probe_timeout_ms))
            .size(12.0)
            .show();

        if changed {
            self.platform_save_at = Some(Instant::now() + PLATFORM_SAVE_DELAY);
            window::schedule_wake_ms(PLATFORM_SAVE_DELAY.as_millis() as u32);
            self.status = "Saving panel settings…".to_owned();
        }
    }

    fn input_page(&mut self, frame: &mut Frame, action: &mut Option<Action>) {
        let theme = frame.theme();
        frame.heading("Input", 2);
        frame.label("Choose the active language and engines, then tune engine options.");

        if !self.snapshot.languages.is_empty() {
            let items: Vec<ComboBoxItem> = self
                .snapshot
                .languages
                .iter()
                .map(|language| ComboBoxItem::new(&language.tag))
                .collect();
            let mut selected = self
                .snapshot
                .languages
                .iter()
                .position(|language| {
                    language.active || language.tag == self.snapshot.active_language
                })
                .unwrap_or_default() as i32;
            let mut changed = false;
            frame.row().gap(12.0).items_center().show(|frame| {
                frame.text("Active language").width(140.0).show();
                changed = ComboBox::new("input_active_language")
                    .show(frame, &items, &mut selected)
                    .changed;
            });
            if changed && let Some(language) = self.snapshot.languages.get(selected as usize) {
                *action = Some(Action::UseLanguage(language.tag.clone()));
            }
        } else {
            frame
                .text("No enabled languages were reported by the daemon.")
                .size(12.0)
                .show();
        }

        let input_config: Vec<ConfigEntry> = self
            .snapshot
            .config
            .iter()
            .filter(|entry| {
                entry.key.starts_with("keyboard.")
                    || entry.key.starts_with("voice.")
                    || entry.key.starts_with("languages.")
            })
            .cloned()
            .collect();
        if !input_config.is_empty()
            && Self::section_disclosure(
                &mut self.expanded_sections,
                frame,
                "input_behavior",
                "Input behavior",
            )
        {
            self.config_entries(frame, &input_config, action);
        }

        let engines = self.snapshot.engines.clone();
        for engine in engines {
            let heading = format!("{} · {}", engine.display_name, engine.kind);
            frame.push_id(&engine.name);
            if Self::section_disclosure(&mut self.expanded_sections, frame, &engine.name, &heading)
            {
                frame.text(&engine.name).size(12.0).show();
                if engine.active {
                    frame.badge("Active", theme.accent().raw(), true);
                } else if frame.button("Activate") {
                    *action = Some(Action::UseEngine {
                        kind: engine.kind.clone(),
                        name: engine.name.clone(),
                    });
                }

                self.config_entries(frame, &engine.properties, action);
                if !engine.commands.is_empty() {
                    frame.separator();
                    frame.label("Actions");
                    for command in &engine.commands {
                        frame.push_id(&command.id);
                        let label = if command.label.is_empty() {
                            &command.id
                        } else {
                            &command.label
                        };
                        if frame.button(label) {
                            *action = Some(Action::Invoke {
                                engine: engine.name.clone(),
                                command: command.id.clone(),
                            });
                        }
                        frame.pop_id();
                    }
                }
            }
            frame.pop_id();
        }
    }

    fn shortcuts_page(&mut self, frame: &mut Frame, action: &mut Option<Action>) {
        frame.heading("Shortcuts", 2);
        frame.label("Global Typio key bindings. Use accelerator strings such as Control+Space.");
        let entries: Vec<ConfigEntry> = self
            .snapshot
            .config
            .iter()
            .filter(|entry| entry.key.starts_with("shortcuts."))
            .cloned()
            .collect();
        if entries.is_empty() {
            frame
                .text("No shortcut fields were reported by the daemon.")
                .size(12.0)
                .show();
        } else {
            self.config_entries(frame, &entries, action);
        }
    }

    fn advanced_page(&mut self, frame: &mut Frame, action: &mut Option<Action>) {
        frame.heading("Advanced", 2);
        frame.label("Schema-backed settings not shown on the other pages.");
        let entries: Vec<ConfigEntry> = self
            .snapshot
            .config
            .iter()
            .filter(|entry| {
                !entry.key.starts_with("shortcuts.")
                    && !entry.key.starts_with("engines.")
                    && !entry.key.starts_with("keyboard.")
                    && !entry.key.starts_with("voice.")
                    && !entry.key.starts_with("languages.")
            })
            .cloned()
            .collect();
        if entries.is_empty() {
            frame
                .text("No additional settings were reported by the daemon.")
                .size(12.0)
                .show();
        } else {
            self.config_entries(frame, &entries, action);
        }

        if !self.snapshot.daemon_status.is_null() {
            frame.separator();
            if Self::section_disclosure(
                &mut self.expanded_sections,
                frame,
                "daemon_status",
                "Daemon status",
            ) {
                frame
                    .text(&self.snapshot.daemon_status.to_string())
                    .size(12.0)
                    .wrap(true)
                    .show();
            }
        }
    }

    fn section_disclosure(
        expanded: &mut HashSet<String>,
        frame: &mut Frame,
        id: &str,
        label: &str,
    ) -> bool {
        let open = expanded.contains(id);
        let icon = if open {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        };
        if frame
            .action(label)
            .id(id)
            .icon(icon)
            .subtle()
            .show()
            .clicked
        {
            if open {
                expanded.remove(id);
            } else {
                expanded.insert(id.to_string());
            }
        }
        expanded.contains(id)
    }

    fn config_entries(
        &mut self,
        frame: &mut Frame,
        entries: &[ConfigEntry],
        action: &mut Option<Action>,
    ) {
        for entry in entries {
            frame.push_id(&entry.key);
            frame.label(entry.display_label());
            let section = if entry.section.is_empty() {
                "general"
            } else {
                &entry.section
            };
            frame
                .text(&format!("{} · {} · {section}", entry.key, entry.source))
                .size(11.0)
                .show();

            if entry.field_type == "bool" {
                let mut value = entry.value.as_bool().unwrap_or(false);
                frame.row().gap(8.0).items_center().show(|frame| {
                    if frame.checkbox("Enabled", &mut value) {
                        *action = Some(Action::SetConfig {
                            key: entry.key.clone(),
                            value: value.to_string(),
                        });
                    }
                    if frame.button("Use default") {
                        *action = Some(Action::UnsetConfig(entry.key.clone()));
                    }
                });
            } else if !entry.choices.is_empty() {
                let mut selected = entry
                    .choices
                    .iter()
                    .position(|choice| choice == &entry.text_value())
                    .unwrap_or_default() as i32;
                let choices: Vec<ComboBoxItem> =
                    entry.choices.iter().map(ComboBoxItem::new).collect();
                frame.row().gap(8.0).items_center().show(|frame| {
                    if ComboBox::new("value_choice")
                        .show(frame, &choices, &mut selected)
                        .changed
                        && let Some(value) = entry.choices.get(selected as usize)
                    {
                        *action = Some(Action::SetConfig {
                            key: entry.key.clone(),
                            value: value.clone(),
                        });
                    }
                    if frame.button("Use default") {
                        *action = Some(Action::UnsetConfig(entry.key.clone()));
                    }
                });
            } else {
                let (edited, submitted) = {
                    let buffer = self
                        .buffers
                        .entry(entry.key.clone())
                        .or_insert_with(|| TextBuf::new(1024, &entry.text_value()));
                    let resp = frame
                        .field("Value", buffer)
                        .submit_on_enter(true)
                        .rest_at_end(true)
                        .show();
                    if resp.changed {
                        self.dirty.insert(entry.key.clone());
                    }
                    (buffer.as_str().into_owned(), resp.submitted)
                };
                if submitted {
                    *action = Some(Action::SetConfig {
                        key: entry.key.clone(),
                        value: edited.clone(),
                    });
                }
                frame.row().gap(8.0).items_center().show(|frame| {
                    if frame.button("Apply") {
                        *action = Some(Action::SetConfig {
                            key: entry.key.clone(),
                            value: edited,
                        });
                    }
                    if frame.button("Use default") {
                        *action = Some(Action::UnsetConfig(entry.key.clone()));
                    }
                });
            }
            frame.separator();
            frame.pop_id();
        }
    }

    fn apply(&mut self, action: Action) {
        if matches!(action, Action::Refresh) {
            self.refresh();
            return;
        }

        let (result, success, edited_key) = match action {
            Action::UseLanguage(tag) => (
                rpc("language.use", json!({ "tag": tag })),
                format!("Active language changed to {tag}"),
                None,
            ),
            Action::UseEngine { kind, name } => {
                let method = if kind == "voice" {
                    "voice.use"
                } else {
                    "keyboard.use"
                };
                (
                    rpc(method, json!({ "name": name })),
                    format!("Active {kind} engine changed to {name}"),
                    None,
                )
            }
            Action::SetConfig { key, value } => (
                rpc("config.set", json!({ "key": key, "value": value })),
                format!("Saved {key}"),
                Some(key),
            ),
            Action::UnsetConfig(key) => (
                rpc("config.unset", json!({ "key": key })),
                format!("Restored the default for {key}"),
                Some(key),
            ),
            Action::Invoke { engine, command } => (
                rpc(
                    "engine.invoke",
                    json!({ "name": engine, "command": command }),
                ),
                format!("Ran {command} for {engine}"),
                None,
            ),
            Action::Refresh => unreachable!(),
        };

        match result {
            Ok(_) => {
                if let Some(key) = edited_key {
                    self.dirty.remove(&key);
                }
                self.refresh();
                self.toasts.push(&success, ToastLevel::Success, 0.0);
                self.status = success;
            }
            Err(error) => {
                self.connected = false;
                let message = format!("Could not apply setting: {error}");
                self.toasts.push(&message, ToastLevel::Error, 0.0);
                self.status = message;
            }
        }
    }

    fn refresh(&mut self) {
        self.last_refresh = Instant::now();
        match Snapshot::load() {
            Ok(snapshot) => {
                for entry in snapshot.config.iter().chain(
                    snapshot
                        .engines
                        .iter()
                        .flat_map(|engine| &engine.properties),
                ) {
                    if !self.dirty.contains(&entry.key) {
                        self.buffers
                            .entry(entry.key.clone())
                            .or_insert_with(|| TextBuf::new(1024, ""))
                            .set(&entry.text_value());
                    }
                }
                self.snapshot = snapshot;
                self.connected = true;
                self.status = "Settings are up to date.".to_owned();
            }
            Err(error) => {
                self.connected = false;
                self.status = error.to_string();
            }
        }
    }

    fn poll_events(&mut self) {
        let Some(events) = &self.events else {
            return;
        };
        let mut changed = false;
        while let Ok(event) = events.try_recv() {
            match event {
                Event::Changed => changed = true,
                Event::Disconnected(error) => {
                    self.connected = false;
                    self.status = format!("Daemon connection lost: {error}");
                }
            }
        }
        if changed {
            self.refresh();
        } else if !self.connected {
            let elapsed = self.last_refresh.elapsed();
            if elapsed >= REFRESH_RETRY {
                self.refresh();
            } else {
                let remaining_ms = (REFRESH_RETRY - elapsed)
                    .as_millis()
                    .clamp(1, u32::MAX as u128);
                window::schedule_wake_ms(remaining_ms as u32);
            }
        }
    }

    fn flush_platform_if_due(&mut self) {
        let Some(deadline) = self.platform_save_at else {
            return;
        };
        let now = Instant::now();
        if now < deadline {
            let remaining_ms = deadline
                .saturating_duration_since(now)
                .as_millis()
                .clamp(1, u32::MAX as u128);
            window::schedule_wake_ms(remaining_ms as u32);
            return;
        }
        self.platform_save_at = None;
        let Some(config) = self.platform.as_mut() else {
            self.status = "Cannot save platform settings until platform.toml is fixed.".to_owned();
            return;
        };

        let theme = match self.theme {
            1 => "light",
            2 => "dark",
            _ => "auto",
        };
        let layout = if self.candidate_layout == 1 {
            "vertical"
        } else {
            "horizontal"
        };
        config.update(&DisplaySettings {
            theme,
            layout,
            font_size: self.font_size as f64,
            font_family: FONT_FAMILIES
                [(self.font_family.max(0) as usize).min(FONT_FAMILIES.len() - 1)],
            panel_mode_indicator: self.panel_mode_indicator,
            anchor_probe: self.anchor_probe,
            anchor_probe_timeout_ms: self.anchor_probe_timeout_ms.round() as i64,
        });
        match config.save() {
            Ok(()) => {
                self.status = "Saved panel settings.".to_owned();
                self.toasts
                    .push("Saved panel settings.", ToastLevel::Success, 0.0);
            }
            Err(error) => {
                let message = format!("Could not save panel settings: {error}");
                self.toasts.push(&message, ToastLevel::Error, 0.0);
                self.status = message;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Engine, EngineCommand, Language};
    use optics_app::ui::{Input, Ui};

    fn sample_state() -> AppState {
        let mut expanded_sections = HashSet::new();
        expanded_sections.insert("input_behavior".to_owned());
        expanded_sections.insert("rime".to_owned());
        expanded_sections.insert("whisper".to_owned());
        expanded_sections.insert("daemon_status".to_owned());

        let snapshot = Snapshot {
            daemon_version: "0.6.12".to_owned(),
            languages: vec![
                Language {
                    tag: "zh-CN".to_owned(),
                    active: true,
                },
                Language {
                    tag: "en-US".to_owned(),
                    active: false,
                },
            ],
            active_language: "zh-CN".to_owned(),
            engines: vec![
                Engine {
                    name: "rime".to_owned(),
                    kind: "keyboard".to_owned(),
                    display_name: "Rime".to_owned(),
                    active: true,
                    properties: vec![
                        ConfigEntry {
                            key: "engines.rime.page_size".to_owned(),
                            field_type: "int".to_owned(),
                            value: json!(5),
                            source: "default".to_owned(),
                            label: "Page size".to_owned(),
                            section: "rime".to_owned(),
                            choices: vec![],
                        },
                        ConfigEntry {
                            key: "engines.rime.mode".to_owned(),
                            field_type: "string".to_owned(),
                            value: json!("auto"),
                            source: "default".to_owned(),
                            label: "Mode".to_owned(),
                            section: "rime".to_owned(),
                            choices: vec!["auto".to_owned(), "ascii".to_owned()],
                        },
                    ],
                    commands: vec![EngineCommand {
                        id: "deploy".to_owned(),
                        label: "Deploy".to_owned(),
                    }],
                },
                Engine {
                    name: "whisper".to_owned(),
                    kind: "voice".to_owned(),
                    display_name: "Whisper".to_owned(),
                    active: false,
                    properties: vec![ConfigEntry {
                        key: "engines.whisper.vad".to_owned(),
                        field_type: "bool".to_owned(),
                        value: json!(true),
                        source: "user".to_owned(),
                        label: "Voice activity detection".to_owned(),
                        section: "whisper".to_owned(),
                        choices: vec![],
                    }],
                    commands: vec![],
                },
            ],
            config: vec![
                ConfigEntry {
                    key: "keyboard.default_layout".to_owned(),
                    field_type: "string".to_owned(),
                    value: json!("us"),
                    source: "default".to_owned(),
                    label: "Default layout".to_owned(),
                    section: "keyboard".to_owned(),
                    choices: vec!["us".to_owned(), "dvorak".to_owned()],
                },
                ConfigEntry {
                    key: "shortcuts.switch_engine".to_owned(),
                    field_type: "string".to_owned(),
                    value: json!("Control+Space"),
                    source: "default".to_owned(),
                    label: "Switch engine".to_owned(),
                    section: "shortcuts".to_owned(),
                    choices: vec![],
                },
                ConfigEntry {
                    key: "logging.level".to_owned(),
                    field_type: "string".to_owned(),
                    value: json!("info"),
                    source: "default".to_owned(),
                    label: "Log level".to_owned(),
                    section: "advanced".to_owned(),
                    choices: vec!["debug".to_owned(), "info".to_owned(), "warn".to_owned()],
                },
            ],
            daemon_status: json!({ "state": "ready" }),
        };

        AppState {
            page: 0,
            pending_page: None,
            snapshot,
            connected: true,
            status: "Settings are up to date.".to_owned(),
            toasts: ToastQueue::new(),
            last_refresh: Instant::now(),
            events: None,
            buffers: HashMap::new(),
            dirty: HashSet::new(),
            expanded_sections,
            platform: None,
            platform_error: None,
            platform_save_at: None,
            theme: 0,
            candidate_layout: 0,
            font_size: 11.0,
            font_family: 0,
            panel_mode_indicator: true,
            anchor_probe: true,
            anchor_probe_timeout_ms: 150.0,
        }
    }

    #[test]
    fn all_settings_pages_render_without_overflow_or_duplicate_ids() {
        let mut ui = Ui::headless().expect("create headless ui");
        let mut state = sample_state();
        let input = Input::new((960.0, 720.0), 1.0 / 60.0);

        for page in 0..PAGE_TITLES.len() as u32 {
            state.pending_page = Some(page);
            ui.frame(&input, |frame| state.frame(frame));
            let stats = ui.stats();
            assert!(
                stats.overflow.is_empty(),
                "page {page} overflowed: {:?}",
                stats.overflow
            );
            assert_eq!(
                stats.duplicate_count, 0,
                "page {page} had sibling ID collision (id={}, parent={})",
                stats.duplicate_id, stats.duplicate_parent_id
            );
        }
    }
}
