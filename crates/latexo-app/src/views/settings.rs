//! The Settings modal (`Ctrl+,`). Every control applies its change at once and saves it.

use gpui_kit::assets::IconName;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::*;
use gpui_kit::prelude::*;
use gpui_kit::*;
use rust_i18n::t;
use telaio_app::language::LanguageChoice;
use telaio_ui::components::{
    GhostButton, LabeledRow, SearchableSelect, SecondaryButton, SectionHeading, SegmentedControl,
    SegmentedItem, SelectHandle, SelectOption, SettingsCategory as NavCategory, SettingsLayout,
    ThemeCard, ThemePicker, on_pick, pick, select_state, set_options, settings_dialog, switch_halo,
};

use crate::state::format;
use crate::state::lane::Lane;
use crate::state::monitor::history_csv;
use crate::state::nav::SettingsCategory;
use crate::state::settings::{
    ChartStyle, HistoryKeep, Interval, LogLevel, Settings, TemperatureChoice, ThemeChoice,
    config_dir,
};
use crate::theme::metrics::{RADIUS_MD, SELECT_WIDTH, STYLE_CARD_HEIGHT, TEXT_SM};
use crate::theme::{LatexoColors, PaletteExt};

use super::chart::Plot;
use super::logo::logo;
use super::root::AppView;
use super::widgets::palette_mono;

/// What the modal needs while it is open.
#[derive(Default)]
pub struct SettingsPage {
    category: SettingsCategory,
    scroll: ScrollHandle,
    language: Option<(SelectHandle, Subscription)>,
}

impl AppView {
    pub(super) fn open_settings(
        &mut self,
        category: Option<SettingsCategory>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if window.has_active_dialog(cx) {
            return;
        }
        if let Some(category) = category {
            self.settings_page.category = category;
        }
        self.settings_page.scroll.set_offset(Point::default());
        let language = select_state(
            languages(),
            Some(language_key(self.settings.language)),
            false,
            window,
            cx,
        );
        let picked = on_pick(&language, window, cx, |view, key, window, cx| {
            if let Some(choice) = LanguageChoice::parse(key) {
                view.change(window, cx, |settings| settings.language = choice);
                view.relabel_languages(window, cx);
            }
        });
        self.settings_page.language = Some((language, picked));
        let weak = cx.weak_entity();
        window.open_dialog(cx, move |dialog, window, _| {
            let weak = weak.clone();
            settings_dialog(dialog, window, move |_, cx| {
                weak.upgrade().map_or_else(
                    || div().into_any_element(),
                    |view| view.update(cx, |view, cx| view.render_settings(cx)),
                )
            })
        });
    }

    /// The list of languages in the language of now.
    fn relabel_languages(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((select, _)) = &self.settings_page.language {
            set_options(select, languages(), false, window, cx);
            pick(select, language_key(self.settings.language), window, cx);
        }
    }

    fn reset_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.change(window, cx, |settings| {
            // The start with the session is the system's.
            *settings = Settings {
                range: settings.range,
                floating_pill: settings.floating_pill,
                start_at_login: settings.start_at_login,
                ..Settings::default()
            }
        });
        self.relabel_languages(window, cx);
    }

    fn render_settings(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let palette = cx.palette();
        let category = self.settings_page.category;
        let sections = match category {
            SettingsCategory::Appearance => self.appearance_sections(cx),
            SettingsCategory::Charts => self.chart_sections(cx),
            SettingsCategory::Reading => self.reading_sections(cx),
            SettingsCategory::System => self.system_sections(cx),
            SettingsCategory::About => self.about_sections(cx),
        };
        let selected = SettingsCategory::ALL
            .iter()
            .position(|other| *other == category)
            .unwrap_or(0);
        let weak = cx.weak_entity();
        let note = || div().text_size(px(TEXT_SM)).text_color(palette.fg_muted);
        SettingsLayout::new("settings")
            .title(t!("nav.settings"))
            .categories(
                SettingsCategory::ALL
                    .map(|category| NavCategory::new(category_icon(category), label(category))),
            )
            .selected(selected)
            .on_select(move |index, _, cx| {
                let _ = weak.update(cx, |view, cx| {
                    if let Some(category) = SettingsCategory::ALL.get(index) {
                        view.settings_page.category = *category;
                        view.settings_page.scroll.set_offset(Point::default());
                        cx.notify();
                    }
                });
            })
            .nav_footer(note().child(t!("settings.saved_in").into_owned()).children(
                config_dir().map(|dir| {
                    div()
                        .font_family(palette_mono())
                        .truncate()
                        .child(shorten(&dir))
                }),
            ))
            .scroll_handle(self.settings_page.scroll.clone())
            .heading(label(category))
            .sections(sections)
            .footer(
                note().child(t!("settings.applied").into_owned()),
                GhostButton::new("settings-reset", t!("settings.reset"))
                    .on_click(cx.listener(|view, _, window, cx| view.reset_settings(window, cx))),
            )
            .into_any_element()
    }

    /// The page the sibling apps share: the language, the theme, the mode and the window.
    fn appearance_sections(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let settings = &self.settings;
        let weak = cx.weak_entity();
        let themes = ThemePicker::new("settings-color-theme", settings.color_theme).on_select(
            move |theme, window, cx| {
                let _ = weak.update(cx, |view, cx| {
                    view.change(window, cx, |settings| settings.color_theme = theme)
                });
            },
        );
        let modes = [
            (ThemeChoice::System, "settings-theme-system"),
            (ThemeChoice::Light, "settings-theme-light"),
            (ThemeChoice::Dark, "settings-theme-dark"),
        ]
        .map(|(choice, id)| {
            ThemeCard::new(id, choice.into())
                .selected(choice == settings.theme)
                .on_click(cx.listener(move |view, _, window, cx| {
                    view.change(window, cx, |settings| settings.theme = choice)
                }))
        });
        let mut sections = Vec::new();
        if let Some((select, _)) = &self.settings_page.language {
            sections.push(section(
                SectionHeading::new(t!("settings.language")),
                LabeledRow::new(
                    t!("settings.language_label"),
                    SearchableSelect::new("settings-language", select).width(SELECT_WIDTH),
                )
                .description(t!("settings.language_detail")),
            ));
        }
        sections.push(section(
            SectionHeading::new(t!("settings.color_theme"))
                .description(t!("settings.color_theme_detail")),
            themes,
        ));
        sections.push(section(
            SectionHeading::new(t!("settings.theme")).description(t!("settings.theme_detail")),
            h_flex().gap(px(12.0)).children(modes),
        ));
        // The only system where the window draws its own corners.
        if cfg!(target_os = "linux") {
            let corners = self.toggle(
                "settings-rounded-corners",
                settings.rounded_corners,
                cx,
                |settings, on| settings.rounded_corners = on,
            );
            sections.push(section(
                SectionHeading::new(t!("settings.window")),
                LabeledRow::new(t!("settings.corners"), corners)
                    .description(t!("settings.corners_detail")),
            ));
        }
        sections
    }

    fn chart_sections(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let styles = h_flex()
            .gap(px(12.0))
            .children(ChartStyle::ALL.map(|style| self.style_card(style, cx)));
        let unit = segmented(
            "settings-temperature",
            [
                (TemperatureChoice::Celsius, "°C".to_string()),
                (TemperatureChoice::Fahrenheit, "°F".to_string()),
            ],
            self.settings.temperature_unit,
            cx,
            |settings, value| settings.temperature_unit = value,
        );
        vec![
            section(
                SectionHeading::new(t!("settings.chart_style"))
                    .description(t!("settings.chart_style_detail")),
                styles,
            ),
            LabeledRow::new(t!("settings.temperature"), unit).into_any_element(),
        ]
    }

    /// A style of the charts, drawn with it.
    fn style_card(&self, style: ChartStyle, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let palette = cx.palette();
        let selected = self.settings.chart_style == style;
        let (hover, pressed) = (palette.hover, palette.pressed);
        let count = SAMPLE.len() as f32;
        let plot = Plot {
            first: vec![
                SAMPLE
                    .iter()
                    .enumerate()
                    .map(|(index, value)| ((index + 1) as f32 / count, *value))
                    .collect(),
            ],
            second: Vec::new(),
            mirrored: false,
            color: palette.lane(Lane::Cpu),
            rule: palette.border,
            style,
        };
        v_flex()
            .id(SharedString::from(format!("style-{style:?}")))
            .flex_1()
            .rounded(px(RADIUS_MD))
            .border_1()
            .border_color(if selected {
                palette.accent
            } else {
                palette.border_strong
            })
            .overflow_hidden()
            .cursor_pointer()
            .when(!selected, |card| {
                card.hover(move |card| card.bg(hover))
                    .active(move |card| card.bg(pressed))
            })
            .child(
                div()
                    .h(px(STYLE_CARD_HEIGHT))
                    .pt(px(10.0))
                    .px(px(10.0))
                    .border_b_1()
                    .border_color(palette.border)
                    .child(plot),
            )
            .child(
                div()
                    .px(px(10.0))
                    .py(px(8.0))
                    .font_weight(FontWeight::MEDIUM)
                    .child(style_label(style)),
            )
            .on_click(cx.listener(move |view, _, window, cx| {
                view.change(window, cx, |settings| settings.chart_style = style)
            }))
    }

    fn reading_sections(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let settings = &self.settings;
        let interval = segmented(
            "settings-interval",
            Interval::ALL.map(|interval| (interval, format::seconds(interval.secs()))),
            settings.interval,
            cx,
            |settings, value| settings.interval = value,
        );
        let keep = segmented(
            "settings-history-keep",
            [
                (HistoryKeep::OneHour, t!("settings.hour").into_owned()),
                (HistoryKeep::Day, t!("settings.day").into_owned()),
            ],
            settings.history_keep,
            cx,
            |settings, value| settings.history_keep = value,
        );
        let export = SecondaryButton::new("settings-export", t!("settings.export_button"))
            .on_click(cx.listener(|view, _, window, cx| view.export_history(window, cx)));
        let clear = SecondaryButton::new("settings-clear", t!("settings.clear_button")).on_click(
            cx.listener(|view, _, window, cx| {
                view.monitor.clear_history();
                let text = t!("settings.cleared").into_owned();
                window.push_notification(Notification::success(text), cx);
                cx.notify();
            }),
        );
        elements(vec![
            LabeledRow::new(t!("settings.interval"), interval)
                .description(t!("settings.interval_detail")),
            LabeledRow::new(
                t!("settings.slow_when_hidden"),
                self.toggle(
                    "settings-slow",
                    settings.slow_when_hidden,
                    cx,
                    |settings, on| settings.slow_when_hidden = on,
                ),
            )
            .description(t!("settings.slow_when_hidden_detail")),
            LabeledRow::new(t!("settings.history_keep"), keep)
                .description(t!("settings.history_keep_detail")),
            LabeledRow::new(
                t!("settings.keep_processes"),
                self.toggle(
                    "settings-keep-processes",
                    settings.keep_processes,
                    cx,
                    |settings, on| settings.keep_processes = on,
                ),
            )
            .description(t!("settings.keep_processes_detail")),
            LabeledRow::new(t!("settings.export"), export)
                .description(t!("settings.export_detail")),
            LabeledRow::new(t!("settings.clear"), clear).description(t!("settings.clear_detail")),
        ])
    }

    fn system_sections(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let settings = &self.settings;
        let weak = cx.weak_entity();
        let login = switch_halo(
            "settings-login-halo",
            Switch::new("settings-login")
                .checked(settings.start_at_login)
                .on_click(move |on, window, cx| {
                    let on = *on;
                    let _ = weak.update(cx, |view, cx| view.set_start_at_login(on, window, cx));
                }),
            &cx.palette(),
        );
        let log_level = segmented(
            "settings-log-level",
            [
                LogLevel::Off,
                LogLevel::Error,
                LogLevel::Warn,
                LogLevel::Info,
                LogLevel::Debug,
            ]
            .map(|level| (level, level.label())),
            settings.log_level,
            cx,
            |settings, value| settings.log_level = value,
        );
        let mut log = LabeledRow::new(t!("settings.log_level"), log_level);
        if let Some(path) = telaio_app::logging::log_path(&latexo_cli::IDENTITY) {
            log = log.description(shorten(&path));
        }
        let mut rows = vec![
            LabeledRow::new(t!("settings.start_at_login"), login),
            LabeledRow::new(
                t!("settings.tray_icon"),
                self.toggle("settings-tray", settings.tray_icon, cx, |settings, on| {
                    settings.tray_icon = on
                }),
            )
            .description(t!("settings.tray_icon_detail")),
        ];
        rows.push(log);
        elements(rows)
    }

    fn about_sections(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let palette = cx.palette();
        let platform = format!("{} {}", std::env::consts::OS, std::env::consts::ARCH);
        let mut sections = vec![telaio_app::about::header_with_logo(
            &latexo_cli::display_identity(),
            &platform,
            &palette,
            &palette_mono(),
            logo(telaio_app::about::LOGO_SIZE).into_any_element(),
        )];
        let empty = || div();
        let mut rows = Vec::new();
        if self.updater.read(cx).enabled() {
            rows.push(LabeledRow::new(
                t!("update.check_at_startup"),
                self.toggle(
                    "settings-check-updates",
                    self.settings.check_updates,
                    cx,
                    |settings, on| settings.check_updates = on,
                ),
            ));
            rows.push(LabeledRow::new(
                t!("update.look"),
                SecondaryButton::new("settings-check-now", t!("update.check_now"))
                    .icon(Icon::new(IconName::RefreshCw))
                    .on_click(
                        cx.listener(|view, _, window, cx| view.check_for_updates(window, cx)),
                    ),
            ));
        }
        if let Some(info) = &self.monitor.info {
            let machine = [
                info.cpu_brand.clone(),
                format::bytes(info.memory_total),
                info.os_name.clone(),
                info.os_version.clone(),
            ];
            rows.push(
                LabeledRow::new(t!("about.machine"), empty()).description(machine.join(", ")),
            );
        }
        rows.push(
            LabeledRow::new(t!("about.privacy_title"), empty()).description(t!("about.privacy")),
        );
        sections.extend(elements(rows));
        sections
    }

    /// A switch that sets one field.
    fn toggle(
        &self,
        id: &'static str,
        on: bool,
        cx: &mut Context<Self>,
        set: fn(&mut Settings, bool),
    ) -> impl IntoElement + use<> {
        let weak = cx.weak_entity();
        switch_halo(
            SharedString::from(format!("{id}-halo")),
            Switch::new(id).checked(on).on_click(move |on, window, cx| {
                let on = *on;
                let _ = weak.update(cx, |view, cx| {
                    view.change(window, cx, |settings| set(settings, on))
                });
            }),
            &cx.palette(),
        )
    }

    fn set_start_at_login(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        match crate::state::autostart::set_enabled(on) {
            Ok(()) => self.change(window, cx, |settings| settings.start_at_login = on),
            Err(error) => {
                let text = t!("settings.startup_failed", error = error).into_owned();
                window.push_notification(Notification::error(text), cx);
                cx.notify();
            }
        }
    }

    pub(super) fn set_floating_pill(
        &mut self,
        on: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.change(window, cx, |settings| settings.floating_pill = on);
        self.set_pill(on, window, cx);
    }

    /// Asks where to save the last hour, sample by sample, as CSV and writes it.
    pub(super) fn export_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let csv = history_csv(&self.monitor.history);
        let directory = std::env::home_dir().unwrap_or_default();
        let chosen = cx.prompt_for_new_path(&directory, Some("latexo-history.csv"));
        cx.spawn_in(window, async move |view, cx| {
            let Ok(Ok(Some(path))) = chosen.await else {
                return;
            };
            let target = path.clone();
            let written = cx
                .background_executor()
                .spawn(async move { std::fs::write(&target, csv) })
                .await;
            let _ = view.update_in(cx, |_, window, cx| {
                let notification = match written {
                    Ok(()) => {
                        log::info!("history exported to {}", path.display());
                        let path = path.display().to_string();
                        Notification::success(t!("settings.exported", path = path).into_owned())
                    }
                    Err(error) => {
                        log::warn!("could not export the history: {error}");
                        let error = error.to_string();
                        Notification::error(
                            t!("settings.export_failed", error = error).into_owned(),
                        )
                    }
                };
                window.push_notification(notification, cx);
            });
        })
        .detach();
    }
}

/// A made up peak, to show what each style looks like.
const SAMPLE: [f32; 19] = [
    0.10, 0.12, 0.10, 0.62, 0.70, 0.84, 0.78, 0.90, 0.66, 0.60, 0.68, 0.76, 0.80, 0.74, 0.72, 0.82,
    0.78, 0.64, 0.24,
];

/// A segmented control over `choices`, which calls `set` with the chosen one.
fn segmented<T: Copy + PartialEq + 'static, const N: usize>(
    id: &'static str,
    choices: [(T, String); N],
    current: T,
    cx: &mut Context<AppView>,
    set: fn(&mut Settings, T),
) -> SegmentedControl {
    let weak = cx.weak_entity();
    choices
        .into_iter()
        .fold(SegmentedControl::new(id), |control, (choice, label)| {
            let weak = weak.clone();
            control.item(
                SegmentedItem::new(label)
                    .selected(choice == current)
                    .on_click(move |window, cx| {
                        let _ = weak.update(cx, |view, cx| {
                            view.change(window, cx, |settings| set(settings, choice))
                        });
                    }),
            )
        })
}

/// One section per row, so a line splits them.
/// A part of a page with its own heading.
fn section(heading: SectionHeading, content: impl IntoElement) -> AnyElement {
    v_flex()
        .gap(px(12.0))
        .child(heading)
        .child(content)
        .into_any_element()
}

fn elements(rows: Vec<LabeledRow>) -> Vec<AnyElement> {
    rows.into_iter()
        .map(IntoElement::into_any_element)
        .collect()
}

fn label(category: SettingsCategory) -> String {
    match category {
        SettingsCategory::Appearance => t!("settings.category.appearance"),
        SettingsCategory::Charts => t!("nav.charts"),
        SettingsCategory::Reading => t!("settings.category.reading"),
        SettingsCategory::System => t!("settings.category.system"),
        SettingsCategory::About => t!("settings.category.about"),
    }
    .into_owned()
}

fn category_icon(category: SettingsCategory) -> IconName {
    match category {
        SettingsCategory::Appearance => IconName::Sun,
        SettingsCategory::Charts => IconName::Activity,
        SettingsCategory::Reading => IconName::Clock,
        SettingsCategory::System => IconName::Monitor,
        SettingsCategory::About => IconName::Info,
    }
}

fn style_label(style: ChartStyle) -> String {
    match style {
        ChartStyle::Line => t!("charts.line"),
        ChartStyle::Bars => t!("charts.bars"),
        ChartStyle::Steps => t!("charts.steps"),
        ChartStyle::Dots => t!("charts.dots"),
    }
    .into_owned()
}

/// `~/.config` for a path under the home folder.
fn shorten(path: &std::path::Path) -> String {
    let home = std::env::home_dir();
    match home.and_then(|home| path.strip_prefix(home).ok().map(|path| path.to_path_buf())) {
        Some(inside) => std::path::Path::new("~").join(inside).display().to_string(),
        None => path.display().to_string(),
    }
}

fn language_key(choice: LanguageChoice) -> &'static str {
    choice.language().map_or("auto", |language| language.code())
}

fn languages() -> Vec<SelectOption> {
    LanguageChoice::ALL
        .into_iter()
        .map(|choice| {
            let label = match choice.language() {
                Some(language) => language.native_name().to_string(),
                None => t!("settings.language_auto").into_owned(),
            };
            SelectOption::new(language_key(choice), label)
        })
        .collect()
}
