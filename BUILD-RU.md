# Сборка PandaMart AutoPay RU v0.1 by DK

Понадобятся Windows x64, Rust через rustup, Visual Studio Build Tools с компонентами C++ для x64 (MSVC) и Windows SDK. Версия Rust 1.98.1 и целевая платформа заданы в `source/rust-toolchain.toml`. При первом запуске Cargo и rustup могут потребовать интернет для загрузки зависимостей.

Распакуйте архив в короткий путь. Откройте PowerShell в каталоге с этим документом и выполните команды.

```powershell
Set-Location .\source
$env:PANDAMART_BANK_TRACE = $null
$env:PANDAKEA_PHOTOS = $null
$env:CARGO_TARGET_DIR = $null
cargo build --locked --release -p phonemod --target x86_64-pc-windows-msvc
```

Результат находится в `source\target\x86_64-pc-windows-msvc\release\phonemod.dll`. Для установки дайте копии имя `phonemod-v7.dll`. Диагностическая трассировка банка и дополнительные фотографии мебели в выпуске отключены.

Вместо команды `cargo build` можно запустить [BUILD-AUTOPAY.ps1](source/BUILD-AUTOPAY.ps1) из папки `source`. Скрипт дополнительно создаёт копию `source\build-output\phonemod-v7-autopay.dll`. Он не устанавливает мод.

## Тесты

Из каталога `source` выполните команду.

```powershell
cargo test --locked -p phonemod -p larp-i18n --target x86_64-pc-windows-msvc -- --test-threads=1
```

Файл `SHA256SUMS.txt` содержит контрольные суммы файлов выпуска. При повторной сборке контрольная сумма DLL может измениться из-за путей сборки и метаданных компоновщика.
