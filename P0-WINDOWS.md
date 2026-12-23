# P0 · Проверки Windows

Проверки проведены 24 декабря 2026 года на `ec8f28c9`. Разница с `fa4edfce`, на котором началась подготовка среды, ограничена `BACKLOG.md`. Проверки Linux переданы другой команде. Для проверок Windows использовались тестовые данные и окна на скрытых рабочих столах.

## Воспроизведение

| Компонент | Версия |
|---|---|
| Windows 11 Pro x64 | `10.0.26300` |
| Rust и Cargo | `1.100.0`, `x86_64-pc-windows-msvc` |
| Rustup | `1.29.4` |
| Visual Studio Build Tools | `17.14.38010.16` |
| MSVC и Windows SDK | `14.44.35207` и `10.0.26100.0` |
| Clippy и Python | `0.1.100` и `3.14.5` |

SHA-256 `Cargo.lock` — `4ce7987ee724a6f53f0797543b489627188e57d29cfefa7fb950dce77b556a60`.

Из корня VerseKit в отдельном сеансе PowerShell. `cargo fetch --locked` наполняет кэш, включая пакеты для вложенного `cargo metadata` в `no_key`. Для уже заполненного кэша этот шаг можно пропустить. `CARGO_NET_OFFLINE` передаётся вложенным процессам Cargo.

```powershell
$env:CARGO_HOME = Join-Path $PWD 'target/versekit-cargo-home'
cargo +1.100.0 fetch --locked
$env:CARGO_NET_OFFLINE = 'true'
cargo +1.100.0 build --release --locked --offline --jobs 4
cargo +1.100.0 clippy --release --workspace --locked --offline --jobs 4 -- -D warnings
cargo +1.100.0 test --workspace --locked --offline --no-fail-fast --jobs 4 --target-dir target/verification
```

`.cargo/config.toml` задаёт тестовую среду VerseKit и стек тестов в 8 МиБ. Для точечного запуска на хосте использовались те же тестовые бинарники, уникальные `TMP`, `TEMP`, `TMPDIR` и `VERSEKIT_TESTUMGEBUNG`. Тесты окон создавали скрытые рабочие столы для своих потоков. После прогона тестов core новых ключей `HKCU\Software\VerseKit-Pruefung-*` не осталось.

## VK-01 · Результаты

Релизная сборка завершилась за 15 мин 05 с. Повтор из сохранённого кэша вернул `0` за 4,00 с. Собрано восемь `.exe` в `target/release`. `versekit.exe` занимает 77 452 288 байт, его SHA-256 — `cfe8b3e3c337a8386e43b7660fed98ed9c6d9f1eec254472ab3ef7f8452f8e79`.

Clippy с `-D warnings` вернул `0`. Скрипты `privacy_scan.py`, `sprachen_pruefen.py`, `beta_workflow_pruefen.py`, `beta_masken_tests.py` и `release_workflow_pruefen.py` вернули `0`. Самопроверки `beta_workflow_pruefen.py` и `release_workflow_pruefen.py` также вернули `0`. `privacy_scan.py` проверил 1 943 файла встроенными шаблонами. Локальной `.sperrliste` не было.

Исходный workspace-прогон в AppContainer вернул `101`. В 95 сводках libtest зафиксированы 7 154 успешных теста, 33 отказа и 136 игнорированных тестов. Отдельная цель `diagnostics_process` использует собственный тестовый запуск. Из 33 отказов среды или тестовых ожиданий все прошли в точечных проверках. По совокупности прогонов проверено 7 187 тестов. Для повторов среды использованы только отказавшие тесты.

| Тесты | Первый результат | Точечный повтор |
|---|---|---|
| `versekit-core`, 13 тестов | Восемь отказов на junction или hard link, один на временный ключ HKCU, три на запуск имитатора установщика, один на создание скрытого рабочего стола | 13 прошли на хосте, код `0` |
| `versekit-gamedata --lib`, 1 тест | Отказ на junction между папками фиктивных каналов | 1 прошёл на хосте, код `0` |
| `versekit-gamedata --test no_key`, 1 тест | Вложенному `cargo metadata` требовались дополнительные пакеты из `Cargo.lock`. DNS в AppContainer был недоступен | 1 прошёл офлайн после полного `cargo fetch --locked`, код `0` |
| `versekit-overlay --lib`, 13 тестов | AppContainer не создал скрытые рабочие столы для тестов окон | 13 прошли на скрытых рабочих столах хоста, код `0` |

До правок три модульных теста `versekit-ui` повторно упали в точечных запусках на хосте. Два теста `standards` упали в исходном workspace-прогоне. Правки ограничены тестовым кодом.

| Тесты | Исправление | Проверка |
|---|---|---|
| Корзина в `equipment_box` и предложение клавиши в `streamdeck_page` | Каждый тест выставляет немецкий язык для своего потока и проверяет исходные ожидания для цены, клавиш и условия применения | После ревью прошли оба теста, код `0` |
| Вкладки в `widgets` и два правила в `standards` | Чтение исходников нормализует CRLF перед выделением тестовых модулей | Тест вкладок прошёл. Весь набор `standards` прошёл, 33 из 33, код `0` |

```powershell
cargo +1.100.0 test --offline --locked --target-dir target/verification -p versekit-ui --lib --jobs 3 -- --exact `
  equipment_box::tests::a_jump_opens_the_box_of_its_ship_and_the_cart_once `
  streamdeck_page::tests::a_plan_line_names_the_action_and_what_happens
cargo +1.100.0 test --workspace --test standards --locked --offline --target-dir target/verification
```

Полные журналы локального прогона находятся в `../work/E01/logs`. Журналы сборки и кэша — `versekit-release-build-attempt5.log` и `versekit-release-verify-attempt1.log`. Журналы workspace — `versekit-workspace-tests-attempt2.stdout.log` и `versekit-workspace-tests-attempt2.log`. Повторы среды — `versekit-win-core-host-retest.log`, `versekit-gamedata-host-retest.log`, `versekit-no-key-offline-retest.log` и `versekit-overlay-host-retest.log`. Повторы модульных тестов до правок — `versekit-p0-equipment-ui-retest.log` и `versekit-p0-ui-extra-retest.log`. Журналы после правок — `versekit-p0-ui-fixed-attempt1.stdout.log`, `versekit-p0-standards-fixed-attempt1.stdout.log` и `versekit-p0-ui-review-fix.log`.

## VK-02 · Свидетельства

### Основное окно и оверлей

На скрытых рабочих столах Windows прошли восстановление клавиатурного фокуса основного окна, свойства верхнего окна оверлея и переключение пропускания кликов. Свидетельства — `a_main_window_shown_again_without_activation_takes_the_keyboard`, `the_window_is_layered_topmost_never_activated_and_lets_clicks_through` и `the_lock_open_makes_the_window_take_the_mouse_and_closed_lets_it_pass`. В `layout_guard` прошли 26 тестов компоновки, один игнорирован. Отдельного игрового сеанса требуют наложение поверх Star Citizen и переходы между его окном и VerseKit.

### Горячие клавиши

Windows-тесты [обработчика клавиш](crates/versekit-overlay/src/win.rs) подтвердили одно срабатывание с точным набором модификаторов, учёт правого Alt и сброс потерянного отпускания. Свидетельства — `the_hotkey_fires_once_with_exactly_its_modifiers`, `the_right_alt_counts_and_no_hotkey_fires_nothing` и `a_lost_release_does_not_leave_the_modifiers_down`. Срабатывание по физическому вводу в игре и на рабочем столе требует отдельного сеанса.

### Сигнатура и F9

Штатные тесты [внутреннего OCR](crates/versekit-core/src/refinery_scan/own_ocr/tests.rs) проверили сегментацию и распознавание символов на тестовых растровых данных. [Тесты сканера](crates/versekit-overlay/src/scanner/tests.rs) подтвердили положение окна показаний и его закрытие при исчезновении результата. [Тест результата рафинирования](crates/versekit-core/src/refinery_scan/screen.rs) сохранил и восстановил тестовое чтение `Gold 553 122 cSCU` с итогом `12.76` и временем `3780` секунд. Чтение реальной сигнатуры и живого терминала по F9 требует игрового корпуса изображений или игрового сеанса.

### Потеря фокуса и отказ доступа

Тесты подтвердили прекращение перетаскивания при потере захвата мыши, очистку зависших модификаторов, отсутствие отправки команды при отсутствии пароля и сообщение об отказе записи в обоих языках. Свидетельства — `a_drag_whose_mouse_is_taken_away_ends_with_the_window_where_it_stands`, `a_lost_release_does_not_leave_the_modifiers_down`, `a_game_asked_without_its_passphrase_refuses_and_presses_no_key` и `a_refused_write_reads_as_a_sentence_in_both_languages_without_the_name_of_the_step`. Фактические сообщения поверх игры требуют отдельного сеанса.

### Нажатие и отпускание

[Тесты отправки ввода](crates/versekit-core/src/key_send.rs) подтвердили порядок нажатия и отпускания модификаторов и формирования Windows scan code. Свидетельства — `a_press_goes_down_with_the_modifiers_first_and_up_the_other_way_round` и `a_key_of_the_stream_deck_goes_out_as_a_scan_code_without_a_virtual_key_or_a_sign`. Реальная доставка в окно Star Citizen требует игрового сеанса.

### Трей, плагины и FPS

Тесты трея подтвердили загрузку нативной иконки и маршрутизацию команд меню по вкладкам. Видимая регистрация иконки в Explorer требует отдельного сеанса. В штатных тестах плагинов и локальных соединений Stream Deck прошёл 256 тестов при 15 игнорированных, Touch Portal прошёл 34. Физические устройства проверяются отдельно.

Реальный Windows OCR прочитал синтетический блок DisplayInfo и подтвердил `40.6` FPS клиента и `19.5` FPS сервера. Точечный прогон `the_text_recognition_of_windows_reads_the_frame_rates_of_such_a_block` выполнен с `--nocapture`, вернул `0`, сообщение об отсутствии распознавания не появилось. Журнал — `versekit-p0-fps-ocr.log`. Замер FPS в живой игре требует игрового сеанса.
