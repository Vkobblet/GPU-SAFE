# SafeGPU Desk

[Скачать / Download 0.1.1 Preview](https://github.com/Vkobblet/GPU-SAFE/releases/tag/preview-0.1.1) · [English](#english) · [Русский](#русский) · [Development status](DEVELOPMENT_STATE.md)

## English

SafeGPU Desk is an open-source NVIDIA GPU monitor and time-limited CUDA benchmark. The app is designed for an RTX 4070 desktop with an i7-14700KF running Windows 11 25H2. Windows 10 and Linux x86-64 are compatibility targets. See the [development status](DEVELOPMENT_STATE.md) for verified configurations.

- The dashboard shows core temperature, VRAM temperature when advertised by NVML, GPU load, board power, fan 1 as a percentage, throughput, and recent plots.
- On a GPU you own and authorize, select the device, choose 5–30 seconds, confirm permission, and click **Start test**. Use the persistent **Stop test** button or press **Esc** from any tab. A new run requires fresh consent.
- New batches stop at 75 °C core, 85 °C VRAM if available, or 210 W, and on missing required telemetry, detected CUDA errors, timeout, or cancellation. The power threshold is an application stop rule based on reported board power. It does not configure the driver or cap instantaneous power.
- Only one small kernel dispatch may be in flight. OS scheduling, telemetry cadence and time spent inside a driver call affect latency. A driver hang can delay cleanup. CUDA and driver recovery remain under the control of the OS and installed NVIDIA driver.
- Finished runs record throughput and, when NVML provides an increasing board-energy counter, results per joule. Board energy includes GPU board idle and background load and excludes the CPU and the rest of the system. **History** exports up to 200 recent runs to a CSV path you specify and preserves existing destination files.
- **Simulator** estimates 30-day gross revenue as measured MH/s × RUB per MH/s per day × uptime × 30. Inputs must use the same algorithm. The local synthetic test has its own results/s unit. The ₽1,000/month target is a scenario before electricity and other expenses. Simulated accrual uses the selected number of days and has no payment integration.
- The GUI uses egui with an OpenGL renderer. Monitoring and benchmarking use direct local driver calls. The executable contains its PTX and requires the NVIDIA display driver with NVML/CUDA support to benchmark. The CUDA Toolkit is optional for building, and useful for offline PTX validation.

Build with Rust 1.95 or newer on Windows or Linux. On Ubuntu, install the standard C compiler, OpenGL/GLX/EGL and X11/Wayland development packages listed in the [CI workflow](.github/workflows/ci.yml).

```sh
cargo build --release --locked
cargo run --release --locked
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo audit
```

Local history lives under `%LOCALAPPDATA%/SafeGPU Desk/history` or `${XDG_DATA_HOME:-~/.local/share}/SafeGPU Desk/history`. Relative CSV paths resolve from the application's working directory. App and GUI processes run only when manually started. No account is needed.

## Русский

SafeGPU Desk  — открытое приложение для мониторинга GPU NVIDIA и ограниченного по времени CUDA-теста. Целевой компьютер — RTX 4070 и i7-14700KF под Windows 11 25H2. Дополнительные цели совместимости — Windows 10 и Linux x86-64. Проверенные конфигурации перечислены в [состоянии разработки](DEVELOPMENT_STATE.md).

- На панели видны температура GPU и памяти при наличии показаний NVML, загрузка, мощность платы, процент скорости первого вентилятора, производительность и графики.
- Выберите GPU, которым владеете, задайте длительность 5–30 секунд, подтвердите разрешение и нажмите **Запустить тест**. Кнопка **Остановить** доступна на любой вкладке, также работает **Esc**. Каждый тест требует нового подтверждения.
- Отправка новых пакетов прекращается при 75 °C на GPU, 85 °C на памяти при наличии датчика, 210 Вт по показаниям NVML, потере обязательной телеметрии, обнаруженной ошибке CUDA, тайм-ауте или отмене. Порог мощности действует в приложении и не меняет лимит видеокарты.
- Одновременно выполняется максимум один короткий вычислительный пакет. На время реакции влияют частота опроса, планировщик ОС и вызовы драйвера. Зависший драйвер может задержать освобождение контекста. Восстановление драйвера выполняет ОС.
- История хранит скорость и, при наличии растущего счётчика NVML, результаты на джоуль. Энергия относится к плате GPU и включает фоновую нагрузку. Раздел **История** экспортирует до 200 последних записей в CSV по введённому пути. Существующий файл сохраняется.
- **Симулятор** считает валовую оценку за 30 дней по формуле MH/s × ₽ за MH/s в сутки × доля времени работы × 30. Хешрейт и ставка должны относиться к одному алгоритму. У синтетического теста собственная единица — результат/с. Ориентир 1 000 ₽ в месяц рассчитывается до электричества и прочих расходов. Виртуальные начисления зависят от выбранного числа дней. Денежных операций нет.
- Интерфейс работает на egui и OpenGL. Для мониторинга и ускорения нужен установленный драйвер NVIDIA с NVML и CUDA. PTX встроен в приложение. CUDA Toolkit пригодится для отдельной проверки PTX, сборка Rust его не требует.

Используйте Rust 1.95 или новее. Команды сборки и проверок приведены выше. Системные зависимости для Linux перечислены в [CI](.github/workflows/ci.yml).

Данные на Windows хранятся в `%LOCALAPPDATA%/SafeGPU Desk/history`, на Linux — в `${XDG_DATA_HOME:-~/.local/share}/SafeGPU Desk/history`. Относительный путь экспорта считается от рабочего каталога. Запуск приложения и теста выполняется вручную. Регистрация не требуется.

## License / Лицензия

Apache-2.0. [License](LICENSE) · [Upstream research and architecture](docs/ARCHITECTURE.md)
