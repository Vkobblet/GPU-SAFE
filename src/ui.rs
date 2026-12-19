use crate::{
    benchmark::{self, Reason, Report, Sample},
    history, simulation,
    worker::{self, Command, Status, Worker},
};
use eframe::egui::{self, Align, Color32, RichText, Stroke};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Monitor,
    History,
    Simulation,
}

pub struct Desk {
    worker: Worker,
    page: Page,
    russian: bool,
    dark: bool,
    consent: bool,
    active: bool,
    seconds: u64,
    reports: Vec<Report>,
    history_dir: Option<PathBuf>,
    history_notice: Option<String>,
    command_error: bool,
    export_path: String,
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
        cc.egui_ctx.set_theme(egui::Theme::Dark);
        let history_dir = history::folder();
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
        Self {
            worker: Worker::spawn(),
            page: Page::Monitor,
            russian: false,
            dark: true,
            consent: false,
            active: false,
            seconds: 10,
            reports,
            history_dir,
            history_notice,
            command_error: false,
            export_path: "SafeGPU-history.csv".to_owned(),
            mhs: String::new(),
            rub_rate: String::new(),
            uptime: 100,
            days: 0,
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

    fn monitor(&mut self, ui: &mut egui::Ui, status: &Status) {
        let l = Language(self.russian);
        let adapter = status.adapters.get(status.selected);
        if let Some(adapter) = adapter {
            ui.horizontal(|ui| {
                ui.heading(&adapter.name);
                ui.label(RichText::new(&adapter.pci).weak().monospace());
            });
        } else {
            ui.heading(l.t("NVIDIA GPU", "Видеокарта NVIDIA"));
        }

        ui.horizontal_wrapped(|ui| {
            if status.adapters.len() > 1 {
                egui::ComboBox::from_id_salt("gpu")
                    .selected_text(l.t("Select GPU", "Выбрать GPU"))
                    .show_ui(ui, |ui| {
                        for (index, gpu) in status.adapters.iter().enumerate() {
                            if ui
                                .add_enabled(
                                    !self.active,
                                    egui::Button::selectable(
                                        index == status.selected,
                                        format!("{} · {}", gpu.name, gpu.pci),
                                    ),
                                )
                                .clicked()
                            {
                                self.consent = false;
                                self.send(Command::Select(index));
                            }
                        }
                    });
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
            let state = if self.active {
                l.t("Test in progress", "Идёт тест")
            } else if worker::available(status) {
                l.t("Telemetry ready", "Датчики доступны")
            } else {
                l.t(
                    "Waiting for safe telemetry",
                    "Ожидание безопасных показаний",
                )
            };
            ui.label(state);
        });
        if let Some(error) = &status.error {
            ui.label(
                RichText::new(l.t(
                    "NVIDIA telemetry unavailable",
                    "Телеметрия NVIDIA недоступна",
                ))
                .color(ui.visuals().warn_fg_color),
            )
            .on_hover_text(error);
        } else if let Some(sample) = &status.sample
            && let Err(reason) =
                benchmark::check_sample(sample, status.memory_required, Instant::now())
        {
            ui.colored_label(ui.visuals().warn_fg_color, l.reason(reason));
        }

        let sample = status
            .sample
            .as_ref()
            .filter(|s| s.started.elapsed() < Duration::from_millis(500));
        ui.add_space(12.0);
        ui.columns(5, |cols| {
            metric(
                &mut cols[0],
                l.t("GPU temperature", "Температура GPU"),
                sample.map(|s| format!("{} °C", s.gpu_c)),
            );
            metric(
                &mut cols[1],
                l.t("VRAM temperature", "Температура памяти"),
                sample.and_then(|s| s.memory_c).map(|c| format!("{c} °C")),
            );
            metric(
                &mut cols[2],
                l.t("GPU utilization", "Загрузка GPU"),
                sample.map(|s| format!("{} %", s.utilization)),
            );
            metric(
                &mut cols[3],
                l.t("GPU power", "Питание GPU"),
                sample.map(|s| format!("{:.1} W", f64::from(s.power_mw) / 1000.0)),
            );
            metric(
                &mut cols[4],
                l.t("Fan 1", "Вентилятор 1"),
                sample.and_then(|s| s.fan_percent).map(|p| format!("{p} %")),
            );
        });
        ui.add_space(10.0);
        ui.columns(2, |cols| {
            plot(
                &mut cols[0],
                l.t("Core / VRAM · °C", "GPU / память · °C"),
                status,
                &[
                    (Color32::from_rgb(212, 124, 54), gpu_temperature),
                    (Color32::from_rgb(145, 102, 213), memory_temperature),
                ],
                100.0,
            );
            plot(
                &mut cols[1],
                l.t("Power · W", "Мощность · Вт"),
                status,
                &[(Color32::from_rgb(38, 163, 126), gpu_power)],
                250.0,
            );
            plot(
                &mut cols[0],
                l.t("GPU load · %", "Загрузка GPU · %"),
                status,
                &[(Color32::from_rgb(58, 145, 203), gpu_load)],
                100.0,
            );
            let max_rate = status
                .trace
                .iter()
                .map(|(_, rate)| *rate)
                .fold(1.0, f64::max);
            plot(
                &mut cols[1],
                l.t("Throughput · results/s", "Скорость · результатов/с"),
                status,
                &[(Color32::from_rgb(58, 145, 203), throughput)],
                max_rate,
            );
        });

        ui.add_space(10.0);
        ui.heading(l.t("Local CUDA test", "Локальный тест CUDA"));
        ui.label(l.t(
            "Stop thresholds · GPU 75 °C · VRAM 85 °C if exposed · 210 W",
            "Пороги остановки · GPU 75 °C · память 85 °C при наличии датчика · 210 Вт",
        ));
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
                    "I own this hardware and authorize the test",
                    "Я владею этим оборудованием и разрешаю тест",
                ),
            ),
        );
        ui.horizontal_wrapped(|ui| {
            let start = self.consent && !self.active && worker::available(status);
            if ui
                .add_enabled(
                    start,
                    egui::Button::new(l.t("Start test", "Запустить тест")),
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
            if ui
                .add_enabled(
                    self.active,
                    egui::Button::new(l.t("Stop now (Esc)", "Остановить (Esc)"))
                        .stroke(Stroke::new(1.0, ui.visuals().error_fg_color)),
                )
                .clicked()
            {
                self.worker.cancel.store(true, Ordering::Release);
            }
            if self.active {
                let stopping = self.worker.cancel.load(Ordering::Acquire);
                ui.label(if stopping {
                    l.t("Stopping…", "Остановка…").to_owned()
                } else {
                    format!(
                        "{:.1} / {} s · {:.2} M/s",
                        status.seconds,
                        self.seconds,
                        status.rate / 1e6
                    )
                });
            }
        });
        if self.active {
            ui.add(egui::ProgressBar::new(
                (status.seconds / self.seconds as f64) as f32,
            ));
        }
        if let Some(report) = self.reports.first() {
            ui.label(format!(
                "{} · {} · {:.2} M/s · {}",
                l.t("Last test", "Последний тест"),
                l.reason(report.reason),
                report.rate() / 1e6,
                efficiency(l, report)
            ));
            if let Some(detail) = &report.detail {
                ui.label(detail);
            }
        }
    }

    fn history(&mut self, ui: &mut egui::Ui) {
        let l = Language(self.russian);
        ui.heading(l.t("Test history", "История тестов"));
        if self.reports.is_empty() {
            ui.label(l.t("No tests recorded yet.", "Пока нет записей."));
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(l.t("CSV path", "Путь к CSV"));
            ui.text_edit_singleline(&mut self.export_path);
            if ui
                .add_enabled(
                    !self.reports.is_empty() && !self.export_path.trim().is_empty(),
                    egui::Button::new(l.t("Export CSV", "Экспорт CSV")),
                )
                .clicked()
            {
                self.history_notice = Some(
                    match history::export_csv(self.export_path.trim().as_ref(), &self.reports) {
                        Ok(()) => l.t("CSV saved.", "CSV сохранён.").to_owned(),
                        Err(error) => error.to_string(),
                    },
                );
            }
        });
        if let Some(notice) = &self.history_notice {
            ui.label(notice);
        }
        for report in &self.reports {
            ui.separator();
            ui.label(RichText::new(&report.gpu).strong());
            ui.label(format!(
                "{} · {:.2} s · {:.2} M/s · {}",
                l.reason(report.reason),
                report.seconds,
                report.rate() / 1e6,
                efficiency(l, report)
            ));
            ui.label(RichText::new(format!("UTC (Unix): {}", report.unix_seconds)).weak());
            if let Some(detail) = &report.detail {
                ui.label(detail);
            }
        }
    }

    fn simulation(&mut self, ui: &mut egui::Ui) {
        let l = Language(self.russian);
        ui.heading(l.t("Revenue simulator", "Симулятор доходности"));
        ui.label(l.t("30-day estimate before electricity. Enter a measured hashrate and a gross daily rate for the same algorithm. The local CUDA test measures synthetic throughput.",
            "Оценка на 30 дней до вычета электричества. Введите измеренный хешрейт и валовую дневную ставку для одного алгоритма. Локальный тест CUDA измеряет синтетическую производительность."));
        ui.add_space(12.0);
        egui::Grid::new("estimate")
            .spacing([18.0, 10.0])
            .show(ui, |ui| {
                ui.label(l.t("Measured hashrate · MH/s", "Измеренный хешрейт · MH/s"));
                ui.text_edit_singleline(&mut self.mhs);
                ui.end_row();
                ui.label(l.t(
                    "Gross rate · RUB per MH/s per day",
                    "Ставка · руб. за MH/s в день",
                ));
                ui.text_edit_singleline(&mut self.rub_rate);
                ui.end_row();
                ui.label(l.t("Uptime", "Доля времени работы"));
                ui.add(egui::Slider::new(&mut self.uptime, 0..=100).suffix(" %"));
                ui.end_row();
                ui.label(l.t("Simulated days", "Дни симуляции"));
                ui.add(egui::Slider::new(&mut self.days, 0..=30));
                ui.end_row();
            });
        ui.add_space(16.0);
        if let Some(estimate) = parse_number(&self.mhs)
            .zip(parse_number(&self.rub_rate))
            .and_then(|(mhs, rate)| {
                simulation::estimate(mhs, rate, f64::from(self.uptime), self.days)
            })
        {
            ui.heading(format!(
                "{:.2} {} {}",
                estimate.monthly_rub,
                l.t("RUB", "руб."),
                l.t("/ month gross", "/ месяц до расходов")
            ));
            ui.label(format!(
                "{} · {:.2} {}",
                l.t("Simulated accrual", "Виртуальное начисление"),
                estimate.simulated_rub,
                l.t("RUB", "руб.")
            ));
            ui.label(format!(
                "{} · {}",
                l.t(
                    "Hashrate for 1,000 RUB/month",
                    "Хешрейт для 1 000 руб./месяц"
                ),
                estimate
                    .target_mhs
                    .map(|rate| format!("{rate:.3} MH/s"))
                    .unwrap_or_else(|| "—".to_owned())
            ));
        } else {
            ui.label(l.t(
                "Enter valid nonnegative values to calculate.",
                "Введите допустимые неотрицательные значения.",
            ));
        }
        ui.add_space(8.0);
        ui.label(
            RichText::new(l.t(
                "Hypothetical figures. Actual income may vary. No payments are processed.",
                "Условные значения. Фактический доход может отличаться. Денежных операций нет.",
            ))
            .weak(),
        );
    }
}

impl eframe::App for Desk {
    fn clear_color(&self, theme: &egui::Visuals) -> [f32; 4] {
        theme.panel_fill.to_normalized_gamma_f32()
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.receive_reports();
        let l = Language(self.russian);
        if self.active && ui.input(|input| input.key_pressed(egui::Key::Escape)) {
            self.worker.cancel.store(true, Ordering::Release);
        }
        ui.ctx()
            .request_repaint_after(Duration::from_millis(if self.active { 100 } else { 350 }));
        let fill = ui.visuals().panel_fill;
        egui::Frame::new()
            .fill(fill)
            .inner_margin(egui::Margin::symmetric(22, 16))
            .show(ui, |ui| self.content(ui, l));
    }
}

impl Desk {
    fn content(&mut self, ui: &mut egui::Ui, l: Language) {
        ui.spacing_mut().item_spacing = egui::vec2(12.0, 10.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("SafeGPU Desk").size(25.0).strong());
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if ui.button(if self.russian { "EN" } else { "РУ" }).clicked() {
                    self.russian = !self.russian;
                }
                if ui
                    .button(if self.dark {
                        l.t("Light", "Светлая")
                    } else {
                        l.t("Dark", "Тёмная")
                    })
                    .clicked()
                {
                    self.dark = !self.dark;
                    ui.ctx().set_theme(if self.dark {
                        egui::Theme::Dark
                    } else {
                        egui::Theme::Light
                    });
                }
            });
        });
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.page, Page::Monitor, l.t("Monitor", "Мониторинг"));
            ui.selectable_value(&mut self.page, Page::History, l.t("History", "История"));
            ui.selectable_value(
                &mut self.page,
                Page::Simulation,
                l.t("Simulator", "Симулятор"),
            );
            if self.active
                && self.page != Page::Monitor
                && ui
                    .button(l.t("Stop now (Esc)", "Остановить (Esc)"))
                    .clicked()
            {
                self.worker.cancel.store(true, Ordering::Release);
            }
        });
        ui.separator();
        ui.add_space(4.0);
        if self.command_error {
            ui.colored_label(
                ui.visuals().error_fg_color,
                l.t(
                    "The GPU worker did not accept the command.",
                    "Не удалось передать команду GPU.",
                ),
            );
        }
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| match self.page {
                Page::Monitor => {
                    let status = self.worker.status.lock().unwrap().clone();
                    self.monitor(ui, &status);
                }
                Page::History => self.history(ui),
                Page::Simulation => self.simulation(ui),
            });
    }
}

fn visuals(dark: bool) -> egui::Visuals {
    let (mut style, background, surface, border, selection) = if dark {
        (
            egui::Visuals::dark(),
            Color32::from_rgb(15, 23, 35),
            Color32::from_rgb(23, 34, 50),
            Color32::from_rgb(54, 72, 90),
            Color32::from_rgb(22, 86, 124),
        )
    } else {
        (
            egui::Visuals::light(),
            Color32::from_rgb(237, 243, 250),
            Color32::from_rgb(251, 253, 255),
            Color32::from_rgb(186, 202, 219),
            Color32::from_rgb(174, 218, 243),
        )
    };
    style.panel_fill = background;
    style.window_fill = surface;
    style.widgets.noninteractive.bg_fill = surface;
    style.widgets.noninteractive.bg_stroke = Stroke::new(1.0, border);
    style.selection.bg_fill = selection;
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
            Reason::PowerHigh => self.t("Power limit reached", "Порог мощности"),
            Reason::TelemetryLost => self.t(
                "Telemetry missing or stale",
                "Данные датчиков потеряны или устарели",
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

fn efficiency(l: Language, report: &Report) -> String {
    report
        .efficiency()
        .map(|v| format!("{v:.1} {}", l.t("results/J", "рез./Дж")))
        .unwrap_or_else(|| {
            l.t("Efficiency unavailable", "Энергоэффективность недоступна")
                .to_owned()
        })
}

fn metric(ui: &mut egui::Ui, title: &str, value: Option<String>) {
    egui::Frame::group(ui.style())
        .fill(ui.visuals().widgets.noninteractive.bg_fill)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(title).weak());
            ui.label(
                RichText::new(value.unwrap_or_else(|| "—".to_owned()))
                    .size(22.0)
                    .strong(),
            );
        });
}

type Series = (Color32, fn(&Sample, f64) -> Option<f64>);

fn gpu_temperature(sample: &Sample, _: f64) -> Option<f64> {
    Some(f64::from(sample.gpu_c))
}
fn memory_temperature(sample: &Sample, _: f64) -> Option<f64> {
    sample.memory_c.map(f64::from)
}
fn gpu_power(sample: &Sample, _: f64) -> Option<f64> {
    Some(f64::from(sample.power_mw) / 1000.0)
}
fn gpu_load(sample: &Sample, _: f64) -> Option<f64> {
    Some(f64::from(sample.utilization))
}
fn throughput(_: &Sample, rate: f64) -> Option<f64> {
    Some(rate)
}

fn plot(ui: &mut egui::Ui, title: &str, status: &Status, series: &[Series], max: f64) {
    egui::Frame::group(ui.style())
        .fill(ui.visuals().widgets.noninteractive.bg_fill)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(title);
                for (color, _) in series {
                    let (mark, painter) =
                        ui.allocate_painter(egui::vec2(12.0, 10.0), egui::Sense::hover());
                    painter.line_segment(
                        [mark.rect.left_center(), mark.rect.right_center()],
                        Stroke::new(2.0, *color),
                    );
                }
            });
            let (rect, painter) =
                ui.allocate_painter(egui::vec2(ui.available_width(), 58.0), egui::Sense::hover());
            let rect = rect.rect.shrink(2.0);
            let grid = Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color);
            for fraction in [0.0, 0.5, 1.0] {
                let y = rect.bottom() - rect.height() * fraction;
                painter.line_segment(
                    [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
                    grid,
                );
            }
            let Some((latest, _)) = status.trace.back() else {
                return;
            };
            for (color, value) in series {
                let mut last = None;
                for (sample, rate) in &status.trace {
                    let age = latest
                        .started
                        .saturating_duration_since(sample.started)
                        .as_secs_f32();
                    if age > 30.0 {
                        continue;
                    }
                    let point = value(sample, *rate).map(|v| {
                        egui::pos2(
                            rect.right() - age / 30.0 * rect.width(),
                            rect.bottom() - (v / max).clamp(0.0, 1.0) as f32 * rect.height(),
                        )
                    });
                    if let (Some((previous, previous_age)), Some(point)) = (last, point)
                        && previous_age - age <= 0.8
                    {
                        painter.line_segment([previous, point], Stroke::new(2.0, *color));
                    }
                    last = point.map(|point| (point, age));
                }
            }
        });
}
