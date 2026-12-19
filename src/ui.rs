use crate::{
    benchmark::{self, Reason, Report, Sample},
    history, simulation,
    worker::{Command, Status, Worker},
};
use eframe::egui::{self, Align, Color32, RichText, Stroke};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant, UNIX_EPOCH};

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Monitor,
    Benchmark,
    History,
    Simulation,
}

#[derive(Clone, Copy, Deserialize, PartialEq, Serialize)]
#[serde(default)]
struct Preferences {
    russian: bool,
    dark: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            russian: true,
            dark: true,
        }
    }
}

pub struct Desk {
    worker: Worker,
    page: Page,
    preferences: Preferences,
    consent: bool,
    active: bool,
    seconds: u64,
    reports: Vec<Report>,
    history_dir: Option<PathBuf>,
    history_notice: Option<String>,
    preference_error: bool,
    export_notice: Option<Result<PathBuf, String>>,
    command_error: bool,
    export_path: String,
    history_search: String,
    completed_only: bool,
    mhs: String,
    rub_rate: String,
    uptime: u32,
    days: u8,
}

impl Desk {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        cc.egui_ctx.set_visuals_of(egui::Theme::Dark, visuals(true));
        cc.egui_ctx
            .set_visuals_of(egui::Theme::Light, visuals(false));
        let history_dir = history::folder();
        let preferences = history_dir
            .as_deref()
            .and_then(preferences_path)
            .and_then(|path| std::fs::read(path).ok())
            .and_then(|data| serde_json::from_slice::<Preferences>(&data).ok())
            .unwrap_or_default();
        apply_theme(&cc.egui_ctx, preferences.dark);
        let (reports, history_notice) = match history_dir.as_deref().map(history::load) {
            Some(Ok((reports, 0))) => (reports, None),
            Some(Ok((reports, invalid))) => (
                reports,
                Some(format!(
                    "Invalid history files / Повреждённые записи: {invalid}"
                )),
            ),
            Some(Err(error)) => (Vec::new(), Some(error.to_string())),
            None => (
                Vec::new(),
                Some("Local data directory unavailable / Нет каталога данных".to_owned()),
            ),
        };
        let export_path = dirs::document_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("."))
            .join("SafeGPU-history.csv")
            .to_string_lossy()
            .into_owned();
        Self {
            worker: Worker::spawn(),
            page: Page::Monitor,
            preferences,
            consent: false,
            active: false,
            seconds: 10,
            reports,
            history_dir,
            history_notice,
            preference_error: false,
            export_notice: None,
            command_error: false,
            export_path,
            history_search: String::new(),
            completed_only: false,
            mhs: String::new(),
            rub_rate: String::new(),
            uptime: 100,
            days: 30,
        }
    }

    fn send(&mut self, command: Command) -> bool {
        self.command_error = self.worker.commands.try_send(command).is_err();
        !self.command_error
    }

    fn receive_reports(&mut self) {
        while let Ok(report) = self.worker.reports.try_recv() {
            self.active = false;
            if let Some(dir) = &self.history_dir
                && let Err(error) = history::save(dir, &report)
            {
                self.history_notice = Some(error.to_string());
            }
            self.reports.insert(0, report);
            self.reports.truncate(200);
        }
    }

    fn monitor(&mut self, ui: &mut egui::Ui, status: &Status, l: Language) {
        let adapter = status.adapters.get(status.selected);
        let fault = telemetry_fault(status);
        title(ui, l.t("GPU monitor", "Мониторинг GPU"));
        card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(adapter.map_or("NVIDIA GPU", |gpu| &gpu.name))
                        .size(20.0)
                        .strong(),
                );
                if let Some(gpu) = adapter {
                    ui.label(RichText::new(&gpu.pci).weak().monospace());
                }
            });
            if status.adapters.len() > 1 {
                let mut selected = status.selected;
                ui.add_enabled_ui(!self.active, |ui| {
                    egui::ComboBox::from_id_salt("gpu")
                        .selected_text(l.t("Change GPU", "Выбрать GPU"))
                        .show_ui(ui, |ui| {
                            for (index, gpu) in status.adapters.iter().enumerate() {
                                ui.selectable_value(
                                    &mut selected,
                                    index,
                                    format!("{} · {}", gpu.name, gpu.pci),
                                );
                            }
                        });
                });
                if selected != status.selected {
                    self.consent = false;
                    self.send(Command::Select(selected));
                }
            }
            match (&status.error, fault) {
                (Some(error), _) => {
                    ui.colored_label(ui.visuals().warn_fg_color, l.t(
                        "NVIDIA telemetry unavailable. Check the driver and refresh devices.",
                        "Телеметрия NVIDIA недоступна. Проверьте драйвер и обновите список устройств.",
                    ));
                    ui.collapsing(
                        l.t("Driver details", "Подробности драйвера"),
                        |ui| {
                            ui.label(error);
                        },
                    );
                }
                (None, Some(reason)) => {
                    ui.colored_label(ui.visuals().warn_fg_color, l.reason(reason));
                }
                _ => {
                    ui.label(l.t("Telemetry available", "Датчики доступны"));
                }
            }
            if ui
                .add_enabled(
                    !self.active,
                    egui::Button::new(l.t("Refresh devices", "Обновить список GPU")),
                )
                .clicked()
            {
                self.consent = false;
                self.send(Command::Refresh);
            }
        });
        let sample = status
            .sample
            .as_ref()
            .filter(|s| s.started.elapsed() < Duration::from_millis(500));
        let metrics = [
            (
                l.t("Core", "Температура GPU"),
                sample.map(|s| format!("{} °C", s.gpu_c)),
            ),
            (
                l.t("Video memory", "Видеопамять"),
                sample.and_then(|s| s.memory_c).map(|c| format!("{c} °C")),
            ),
            (
                l.t("GPU load", "Загрузка GPU"),
                sample.map(|s| format!("{} %", s.utilization)),
            ),
            (
                l.t("Board power", "Мощность платы"),
                sample.map(|s| format!("{:.1} {}", f64::from(s.power_mw) / 1000.0, l.t("W", "Вт"))),
            ),
            (
                l.t("Fan 1", "Вентилятор 1"),
                sample.and_then(|s| s.fan_percent).map(|p| format!("{p} %")),
            ),
        ];
        let count = if ui.available_width() >= 700.0 { 5 } else { 3 };
        for row in metrics.chunks(count) {
            ui.columns(count, |cols| {
                for (col, (label, value)) in cols.iter_mut().zip(row) {
                    metric(col, label, value.as_deref());
                }
            });
        }
        let max_rate = status
            .trace
            .iter()
            .map(|(_, rate)| *rate / 1e6)
            .fold(1.0, f64::max)
            .ceil();
        let charts = [
            (
                l.t("Temperature · °C", "Температура · °C"),
                &[
                    (l.t("Core", "GPU"), ORANGE, core_temp as Reading),
                    (l.t("VRAM", "Память"), PURPLE, memory_temp as Reading),
                ][..],
                100.0,
            ),
            (
                l.t("Board power · W", "Мощность платы · Вт"),
                &[(l.t("Power", "Мощность"), GREEN, power as Reading)][..],
                250.0,
            ),
            (
                l.t("GPU load · %", "Загрузка GPU · %"),
                &[(l.t("Load", "Загрузка"), BLUE, gpu_load as Reading)][..],
                100.0,
            ),
            (
                l.t("Throughput · M results/s", "Скорость · млн рез./с"),
                &[(l.t("Throughput", "Скорость"), BLUE, throughput as Reading)][..],
                max_rate,
            ),
        ];
        ui.columns(2, |cols| {
            for (index, (heading, series, max)) in charts.iter().enumerate() {
                plot(&mut cols[index % 2], heading, status, series, *max, l);
            }
        });
    }

    fn benchmark(&mut self, ui: &mut egui::Ui, status: &Status, l: Language) {
        title(ui, l.t("Performance test", "Тест производительности"));
        let adapter = status.adapters.get(status.selected);
        let fault = telemetry_fault(status);
        card(ui, |ui| {
            ui.heading(adapter.map_or(
                l.t("Local CUDA test", "Локальный тест CUDA"),
                |gpu| &gpu.name,
            ));
            ui.label(l.t(
                "Stop limits · core 75 °C · VRAM 85 °C where reported · board 210 W",
                "Пороги остановки · GPU 75 °C · память 85 °C при наличии датчика · плата 210 Вт",
            ));
            if let Some(reason) = fault {
                ui.colored_label(ui.visuals().warn_fg_color, l.reason(reason));
                if !self.active
                    && ui
                        .button(l.t("Open GPU monitor", "Открыть мониторинг"))
                        .clicked()
                {
                    self.page = Page::Monitor;
                }
            }
            ui.add_enabled(
                !self.active,
                egui::Slider::new(
                    &mut self.seconds,
                    benchmark::MIN_SECONDS..=benchmark::MAX_SECONDS,
                )
                .suffix(l.t(" s", " с"))
                .text(l.t("Duration", "Длительность")),
            );
            ui.add_enabled(
                !self.active && adapter.is_some(),
                egui::Checkbox::new(
                    &mut self.consent,
                    l.t(
                        "I own this hardware and authorize this test",
                        "Я владею этим оборудованием и разрешаю этот тест",
                    ),
                ),
            );
            let start = self.consent && !self.active && fault.is_none();
            if ui
                .add_enabled(
                    start,
                    primary(l.t("Start CUDA test", "Запустить CUDA-тест")),
                )
                .clicked()
                && let Some(adapter) = adapter
            {
                self.worker.cancel.store(false, Ordering::Release);
                self.active = self.send(Command::Run {
                    uuid: adapter.uuid.clone(),
                    seconds: self.seconds,
                });
                self.consent = false;
            }
        });
        if self.active {
            ui.columns(2, |cols| {
                metric(
                    &mut cols[0],
                    l.t("Elapsed", "Прошло"),
                    Some(&format!(
                        "{:.1} / {} {}",
                        status.seconds,
                        self.seconds,
                        l.t("s", "с")
                    )),
                );
                metric(
                    &mut cols[1],
                    l.t("Throughput", "Скорость"),
                    Some(&rate_label(status.rate, l)),
                );
            });
        }
        ui.heading(l.t("Latest result", "Последний результат"));
        if let Some(report) = self.reports.first() {
            report_card(ui, report, l);
            if ui
                .button(l.t("View history and CSV export", "История и экспорт CSV"))
                .clicked()
            {
                self.page = Page::History;
            }
        } else {
            card(ui, |ui| {
                ui.label(l.t(
                    "A result will appear here after the first CUDA test.",
                    "Результат появится здесь после первого CUDA-теста.",
                ));
            });
        }
    }

    fn history(&mut self, ui: &mut egui::Ui, l: Language) {
        title(ui, l.t("Run history", "История тестов"));
        card(ui, |ui| {
            ui.label(
                RichText::new(l.t("Export all recorded runs", "Экспорт всех записей")).strong(),
            );
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.export_path)
                        .desired_width((ui.available_width() - 115.0).clamp(150.0, 620.0))
                        .hint_text(l.t("CSV destination", "Куда сохранить CSV")),
                );
                let enabled = !self.reports.is_empty() && !self.export_path.trim().is_empty();
                if ui
                    .add_enabled(enabled, primary(l.t("Export CSV", "Экспорт CSV")))
                    .clicked()
                {
                    let path = PathBuf::from(self.export_path.trim());
                    self.export_notice = Some(
                        history::export_csv(&path, &self.reports)
                            .map(|()| path)
                            .map_err(|error| error.to_string()),
                    );
                }
            });
            if let Some(result) = &self.export_notice {
                match result {
                    Ok(path) => {
                        ui.label(format!(
                            "{} {}",
                            l.t("Saved to", "Файл сохранён:"),
                            path.display()
                        ));
                    }
                    Err(error) => {
                        ui.colored_label(ui.visuals().error_fg_color, error);
                    }
                }
            }
            if let Some(notice) = &self.history_notice {
                ui.colored_label(ui.visuals().warn_fg_color, notice);
            }
        });
        if self.reports.is_empty() {
            card(ui, |ui| {
                ui.label(l.t(
                    "There are no recorded runs yet.",
                    "Пока нет записей о тестах.",
                ));
                if ui
                    .button(l.t("Open performance test", "Перейти к тесту"))
                    .clicked()
                {
                    self.page = Page::Benchmark;
                }
            });
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.history_search)
                    .hint_text(l.t("Filter by GPU", "Фильтр по видеокарте")),
            );
            ui.checkbox(
                &mut self.completed_only,
                l.t("Completed only", "Только завершённые"),
            );
        });
        let query = self.history_search.trim().to_lowercase();
        let mut visible = 0;
        for report in self.reports.iter().filter(|r| {
            (!self.completed_only || r.reason == Reason::Completed)
                && (query.is_empty() || r.gpu.to_lowercase().contains(&query))
        }) {
            visible += 1;
            report_card(ui, report, l);
        }
        if visible == 0 {
            ui.label(l.t(
                "No runs match these filters.",
                "По выбранным фильтрам записей нет.",
            ));
        }
    }

    fn simulation(&mut self, ui: &mut egui::Ui, l: Language) {
        title(ui, l.t("Revenue simulator", "Симулятор доходности"));
        ui.label(l.t("Use a measured hashrate and a daily rate for the same algorithm. The CUDA test reports synthetic results per second.",
            "Укажите измеренный хешрейт и дневную ставку для одного алгоритма. CUDA-тест показывает скорость синтетических вычислений."));
        let estimate = parse_number(&self.mhs)
            .zip(parse_number(&self.rub_rate))
            .and_then(|(mhs, rate)| {
                simulation::estimate(mhs, rate, f64::from(self.uptime), self.days)
            });
        let result = |ui: &mut egui::Ui| {
            card(ui, |ui| {
                ui.heading(l.t("30-day estimate", "Расчёт на 30 дней"));
                if let Some(result) = estimate {
                    let currency = l.t("RUB", "руб.");
                    ui.label(
                        RichText::new(format!("{:.2} {currency}", result.monthly_rub))
                            .size(32.0)
                            .strong(),
                    );
                    ui.label(l.t("Gross, before electricity", "До вычета электричества"));
                    ui.separator();
                    ui.label(format!(
                        "{} · {:.2} {currency}",
                        l.t("Simulated accrual", "Виртуальное начисление"),
                        result.simulated_rub
                    ));
                    ui.label(format!(
                        "{} · {}",
                        l.t(
                            "Hashrate for 1,000 RUB/month",
                            "Хешрейт для 1 000 руб./месяц"
                        ),
                        result
                            .target_mhs
                            .map(|rate| format!("{rate:.3} MH/s"))
                            .unwrap_or_else(|| "—".to_owned())
                    ));
                } else {
                    ui.label(l.t(
                        "Enter a nonnegative hashrate and daily rate.",
                        "Введите неотрицательный хешрейт и дневную ставку.",
                    ));
                }
                ui.label(
                    RichText::new(l.t(
                        "Simulation only. Results may differ from actual income.",
                        "Это симуляция. Фактический доход может отличаться.",
                    ))
                    .weak(),
                );
            });
        };
        ui.columns(2, |cols| {
            card(&mut cols[0], |ui| {
                ui.heading(l.t("Inputs", "Исходные данные"));
                ui.label(l.t("Measured hashrate · MH/s", "Измеренный хешрейт · MH/s"));
                ui.add(egui::TextEdit::singleline(&mut self.mhs).hint_text("50"));
                ui.label(l.t("Daily rate · RUB per MH/s", "Дневная ставка · руб. за MH/s"));
                ui.add(egui::TextEdit::singleline(&mut self.rub_rate).hint_text("2"));
                ui.label(l.t("Uptime", "Доля времени работы"));
                ui.add(egui::Slider::new(&mut self.uptime, 0..=100).suffix(" %"));
                ui.label(l.t("Simulated days", "Дни симуляции"));
                ui.add(egui::Slider::new(&mut self.days, 0..=30));
            });
            result(&mut cols[1]);
        });
    }
}

impl eframe::App for Desk {
    fn clear_color(&self, theme: &egui::Visuals) -> [f32; 4] {
        theme.panel_fill.to_normalized_gamma_f32()
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.receive_reports();
        let l = Language(self.preferences.russian);
        if self.active && ui.input(|input| input.key_pressed(egui::Key::Escape)) {
            self.worker.cancel.store(true, Ordering::Release);
        }
        let status = self.worker.status.lock().unwrap().clone();
        ui.ctx()
            .request_repaint_after(Duration::from_millis(if self.active { 100 } else { 350 }));
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(24, 16))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(12.0, 10.0);
                self.header(ui, l);
                if self.active {
                    self.running_banner(ui, &status, l);
                }
                if self.command_error {
                    ui.colored_label(
                        ui.visuals().error_fg_color,
                        l.t(
                            "The GPU worker did not accept the command.",
                            "Не удалось передать команду GPU.",
                        ),
                    );
                }
                if self.preference_error {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        l.t(
                            "Appearance settings could not be saved.",
                            "Не удалось сохранить настройки интерфейса.",
                        ),
                    );
                }
                egui::ScrollArea::vertical()
                    .id_salt(self.page as u8)
                    .auto_shrink([false, false])
                    .show(ui, |ui| match self.page {
                        Page::Monitor => self.monitor(ui, &status, l),
                        Page::Benchmark => self.benchmark(ui, &status, l),
                        Page::History => self.history(ui, l),
                        Page::Simulation => self.simulation(ui, l),
                    });
            });
    }
}

impl Desk {
    fn header(&mut self, ui: &mut egui::Ui, l: Language) {
        ui.horizontal(|ui| {
            let (mark, painter) = ui.allocate_painter(egui::vec2(30.0, 30.0), egui::Sense::hover());
            let background = Color32::from_rgb(28, 91, 187);
            painter.rect_filled(mark.rect, 8.0, background);
            let center = mark.rect.center();
            painter.add(egui::Shape::line(
                vec![
                    center + egui::vec2(-9.0, 2.0),
                    center + egui::vec2(-4.0, 2.0),
                    center + egui::vec2(-1.0, -6.0),
                    center + egui::vec2(3.0, 6.0),
                    center + egui::vec2(6.0, 0.0),
                    center + egui::vec2(9.0, 0.0),
                ],
                Stroke::new(1.7, Color32::WHITE),
            ));
            ui.label(RichText::new("SafeGPU Desk").size(21.0).strong());
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                let previous = self.preferences;
                if ui
                    .button(if previous.russian {
                        "English"
                    } else {
                        "Русский"
                    })
                    .clicked()
                {
                    self.preferences.russian = !previous.russian;
                }
                if ui
                    .button(if previous.dark {
                        l.t("Light theme", "Светлая тема")
                    } else {
                        l.t("Dark theme", "Тёмная тема")
                    })
                    .clicked()
                {
                    self.preferences.dark = !previous.dark;
                    apply_theme(ui.ctx(), self.preferences.dark);
                }
                if previous != self.preferences {
                    self.preference_error = self
                        .history_dir
                        .as_deref()
                        .and_then(preferences_path)
                        .is_none_or(|path| save_preferences(&path, self.preferences).is_err());
                }
            });
        });
        ui.horizontal_wrapped(|ui| {
            for (page, label) in [
                (Page::Monitor, l.t("Monitor", "Мониторинг")),
                (Page::Benchmark, l.t("Performance test", "Тест GPU")),
                (Page::History, l.t("History", "История")),
                (Page::Simulation, l.t("Simulator", "Симулятор")),
            ] {
                ui.selectable_value(&mut self.page, page, RichText::new(label).size(15.0));
            }
        });
        ui.separator();
    }

    fn running_banner(&self, ui: &mut egui::Ui, status: &Status, l: Language) {
        let stopping = self.worker.cancel.load(Ordering::Acquire);
        card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        !stopping,
                        egui::Button::new(
                            RichText::new(l.t("Stop test · Esc", "Остановить · Esc"))
                                .color(Color32::WHITE),
                        )
                        .fill(Color32::from_rgb(174, 47, 59)),
                    )
                    .clicked()
                {
                    self.worker.cancel.store(true, Ordering::Release);
                }
                ui.label(if stopping {
                    l.t("Stopping…", "Остановка…").to_owned()
                } else {
                    format!(
                        "{} · {:.1} / {} {}",
                        l.t("CUDA test running", "Идёт CUDA-тест"),
                        status.seconds,
                        self.seconds,
                        l.t("s", "с")
                    )
                });
            });
            ui.add(egui::ProgressBar::new(
                (status.seconds / self.seconds as f64) as f32,
            ));
        });
    }
}

fn save_preferences(path: &Path, preferences: Preferences) -> std::io::Result<()> {
    let directory = path
        .parent()
        .ok_or_else(|| std::io::Error::other("Missing settings directory"))?;
    std::fs::create_dir_all(directory)?;
    let mut file = tempfile::NamedTempFile::new_in(directory)?;
    serde_json::to_writer(&mut file, &preferences)?;
    file.persist(path).map_err(|error| error.error)?;
    Ok(())
}

fn preferences_path(history_dir: &Path) -> Option<PathBuf> {
    Some(history_dir.parent()?.join("appearance.json"))
}

fn telemetry_fault(status: &Status) -> Option<Reason> {
    if status.error.is_some() {
        return Some(Reason::TelemetryLost);
    }
    let Some(sample) = &status.sample else {
        return Some(Reason::TelemetryLost);
    };
    benchmark::check_sample(sample, status.memory_required, Instant::now()).err()
}

fn apply_theme(ctx: &egui::Context, dark: bool) {
    ctx.set_theme(if dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    });
}

fn visuals(dark: bool) -> egui::Visuals {
    let (mut style, background, surface, border, selection, text, muted, warning) = if dark {
        (
            egui::Visuals::dark(),
            Color32::from_rgb(11, 18, 30),
            Color32::from_rgb(20, 31, 48),
            Color32::from_rgb(48, 65, 87),
            Color32::from_rgb(30, 75, 141),
            Color32::from_rgb(237, 244, 255),
            Color32::from_rgb(159, 180, 205),
            Color32::from_rgb(255, 190, 110),
        )
    } else {
        (
            egui::Visuals::light(),
            Color32::from_rgb(237, 243, 250),
            Color32::from_rgb(255, 255, 255),
            Color32::from_rgb(192, 206, 225),
            Color32::from_rgb(189, 216, 255),
            Color32::from_rgb(25, 45, 70),
            Color32::from_rgb(74, 96, 123),
            Color32::from_rgb(141, 72, 12),
        )
    };
    style.panel_fill = background;
    style.text_edit_bg_color = Some(if dark {
        Color32::from_rgb(12, 21, 36)
    } else {
        Color32::from_rgb(232, 241, 252)
    });
    style.window_fill = surface;
    style.widgets.noninteractive.bg_fill = surface;
    style.widgets.noninteractive.bg_stroke = Stroke::new(1.0, border);
    style.selection.bg_fill = selection;
    style.override_text_color = Some(text);
    style.weak_text_color = Some(muted);
    style.warn_fg_color = warning;
    style
}

#[derive(Clone, Copy)]
struct Language(bool);

impl Language {
    fn t<'a>(self, english: &'a str, russian: &'a str) -> &'a str {
        if self.0 { russian } else { english }
    }

    fn reason(self, reason: Reason) -> &'static str {
        match reason {
            Reason::Completed => self.t("Completed", "Завершён"),
            Reason::Cancelled => self.t("Stopped by user", "Остановлен пользователем"),
            Reason::GpuHot => self.t("Core temperature limit", "Порог температуры GPU"),
            Reason::MemoryHot => self.t("VRAM temperature limit", "Порог температуры памяти"),
            Reason::PowerHigh => self.t("Board power limit", "Порог мощности платы"),
            Reason::TelemetryLost => self.t(
                "Telemetry missing or stale",
                "Данные датчиков недоступны или устарели",
            ),
            Reason::DriverError => self.t(
                "GPU driver or workload error",
                "Ошибка драйвера или вычисления",
            ),
            Reason::BatchTimeout => self.t("GPU batch timed out", "Превышено время пакета GPU"),
        }
    }
}

fn parse_number(value: &str) -> Option<f64> {
    value.trim().replace(',', ".").parse().ok()
}

fn title(ui: &mut egui::Ui, value: &str) {
    ui.label(RichText::new(value).size(29.0).strong());
}

fn primary(label: &str) -> egui::Button<'_> {
    egui::Button::new(RichText::new(label).color(Color32::WHITE).strong())
        .fill(Color32::from_rgb(33, 89, 180))
        .min_size(egui::vec2(0.0, 30.0))
}

fn card<R>(ui: &mut egui::Ui, contents: impl FnOnce(&mut egui::Ui) -> R) {
    let style = ui.visuals().widgets.noninteractive;
    egui::Frame::new()
        .fill(style.bg_fill)
        .stroke(style.bg_stroke)
        .corner_radius(10)
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            contents(ui);
        });
}

fn metric(ui: &mut egui::Ui, title: &str, value: Option<&str>) {
    card(ui, |ui| {
        ui.label(RichText::new(title).weak());
        ui.label(RichText::new(value.unwrap_or("—")).size(23.0).strong());
    });
}

fn rate_label(rate: f64, l: Language) -> String {
    format!("{:.2} {}", rate / 1e6, l.t("M results/s", "млн рез./с"))
}

fn report_card(ui: &mut egui::Ui, report: &Report, l: Language) {
    let now = UNIX_EPOCH.elapsed().unwrap_or_default().as_secs();
    let age = now.saturating_sub(report.unix_seconds);
    let when = match age {
        0..=59 => l.t("Just now", "Только что").to_owned(),
        60..=3599 => format!("{} {}", age / 60, l.t("min ago", "мин. назад")),
        3600..=86399 => format!("{} {}", age / 3600, l.t("h ago", "ч назад")),
        _ => format!("{} {}", age / 86400, l.t("d ago", "дн. назад")),
    };
    card(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(&report.gpu).strong());
            let color = if report.reason == Reason::Completed {
                if ui.visuals().dark_mode {
                    Color32::from_rgb(112, 218, 175)
                } else {
                    Color32::from_rgb(20, 100, 72)
                }
            } else {
                ui.visuals().warn_fg_color
            };
            ui.label(RichText::new(l.reason(report.reason)).color(color));
            ui.label(RichText::new(when).weak())
                .on_hover_text(format!("Unix: {}", report.unix_seconds));
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(rate_label(report.rate(), l)).strong());
            ui.label(format!("{:.2} {}", report.seconds, l.t("s", "с")));
            if let Some(energy) = report.joules {
                ui.label(format!("{energy:.1} {}", l.t("J", "Дж")));
            }
            if let Some(efficiency) = report.efficiency() {
                ui.label(format!("{efficiency:.1} {}", l.t("results/J", "рез./Дж")));
            }
        });
        if let Some(detail) = &report.detail {
            ui.collapsing(l.t("Details", "Подробности"), |ui| {
                ui.label(detail)
            });
        }
    });
}

const ORANGE: Color32 = Color32::from_rgb(220, 126, 62);
const PURPLE: Color32 = Color32::from_rgb(154, 120, 230);
const GREEN: Color32 = Color32::from_rgb(36, 159, 112);
const BLUE: Color32 = Color32::from_rgb(61, 143, 225);
type Reading = fn(&Sample, f64) -> Option<f64>;
type Series<'a> = (&'a str, Color32, Reading);

fn core_temp(sample: &Sample, _: f64) -> Option<f64> {
    Some(f64::from(sample.gpu_c))
}
fn memory_temp(sample: &Sample, _: f64) -> Option<f64> {
    sample.memory_c.map(f64::from)
}
fn power(sample: &Sample, _: f64) -> Option<f64> {
    Some(f64::from(sample.power_mw) / 1000.0)
}
fn gpu_load(sample: &Sample, _: f64) -> Option<f64> {
    Some(f64::from(sample.utilization))
}
fn throughput(_: &Sample, rate: f64) -> Option<f64> {
    (rate > 0.0).then_some(rate / 1e6)
}

fn plot(
    ui: &mut egui::Ui,
    title: &str,
    status: &Status,
    series: &[Series<'_>],
    max: f64,
    l: Language,
) {
    card(ui, |ui| {
        ui.label(RichText::new(title).strong());
        ui.horizontal_wrapped(|ui| {
            for (label, color, _) in series {
                let (mark, painter) =
                    ui.allocate_painter(egui::vec2(12.0, 10.0), egui::Sense::hover());
                painter.line_segment(
                    [mark.rect.left_center(), mark.rect.right_center()],
                    Stroke::new(2.0, *color),
                );
                ui.label(RichText::new(*label).weak());
            }
        });
        let (response, painter) =
            ui.allocate_painter(egui::vec2(ui.available_width(), 88.0), egui::Sense::hover());
        let plot = egui::Rect::from_min_max(
            response.rect.min + egui::vec2(34.0, 6.0),
            response.rect.max - egui::vec2(4.0, 16.0),
        );
        let font = egui::FontId::proportional(10.0);
        let muted = ui.visuals().weak_text_color();
        for fraction in [0.0, 0.5, 1.0] {
            let y = plot.bottom() - plot.height() * fraction;
            painter.line_segment(
                [egui::pos2(plot.left(), y), egui::pos2(plot.right(), y)],
                Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color),
            );
            painter.text(
                egui::pos2(plot.left() - 6.0, y),
                egui::Align2::RIGHT_CENTER,
                format!("{:.1}", max * f64::from(fraction)),
                font.clone(),
                muted,
            );
        }
        for (x, label, align) in [
            (plot.left(), l.t("−30 s", "−30 с"), egui::Align2::LEFT_TOP),
            (plot.right(), l.t("Now", "Сейчас"), egui::Align2::RIGHT_TOP),
        ] {
            painter.text(
                egui::pos2(x, plot.bottom() + 4.0),
                align,
                label,
                font.clone(),
                muted,
            );
        }
        let now = Instant::now();
        let mut has_data = false;
        for (_, color, reading) in series {
            let mut last = None;
            for (sample, rate) in &status.trace {
                let age = now.saturating_duration_since(sample.started).as_secs_f32();
                if age > 30.0 {
                    continue;
                }
                let point = reading(sample, *rate).map(|value| {
                    egui::pos2(
                        plot.right() - age / 30.0 * plot.width(),
                        plot.bottom() - (value / max).clamp(0.0, 1.0) as f32 * plot.height(),
                    )
                });
                if let Some(point) = point {
                    has_data = true;
                    if let Some((previous, previous_age)) = last
                        && previous_age - age <= 0.8
                    {
                        painter.line_segment([previous, point], Stroke::new(2.0, *color));
                    } else {
                        painter.circle_filled(point, 2.0, *color);
                    }
                }
                last = point.map(|point| (point, age));
            }
        }
        if !has_data {
            painter.text(
                plot.center(),
                egui::Align2::CENTER_CENTER,
                l.t("No readings yet", "Пока нет показаний"),
                egui::FontId::proportional(13.0),
                muted,
            );
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opening_the_workbench_does_not_authorize_unsafe_telemetry() {
        let mut status = Status::default();
        assert_eq!(telemetry_fault(&status), Some(Reason::TelemetryLost));
        status.sample = Some(Sample {
            started: Instant::now(),
            gpu_c: 74,
            memory_c: Some(84),
            power_mw: 200_000,
            utilization: 50,
            fan_percent: Some(30),
            energy_mj: Some(1000),
        });
        assert_eq!(telemetry_fault(&status), None);
        status.sample.as_mut().unwrap().gpu_c = 75;
        assert_eq!(telemetry_fault(&status), Some(Reason::GpuHot));
        status.error = Some("NVML error".to_owned());
        assert_eq!(telemetry_fault(&status), Some(Reason::TelemetryLost));
    }

    #[test]
    fn persists_only_appearance_and_can_replace_saved_preferences() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("appearance.json");
        let initial = Preferences::default();
        save_preferences(&path, initial).unwrap();
        let updated = Preferences {
            russian: false,
            dark: false,
        };
        save_preferences(&path, updated).unwrap();
        let data = std::fs::read(path).unwrap();
        let decoded = serde_json::from_slice::<Preferences>(&data).unwrap();
        assert!(decoded == updated);
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&data)
                .unwrap()
                .as_object()
                .unwrap()
                .len(),
            2
        );
    }
}
