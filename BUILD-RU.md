# Сборка PandaMart AutoPay RU v0.3.2 by DK

Понадобятся Windows x64, Rust через rustup, Visual Studio Build Tools с компонентами C++ для x64 (MSVC) и Windows SDK. Версия Rust 1.98.1 и целевая платформа заданы в `source/rust-toolchain.toml`. При первом запуске Cargo и rustup могут потребовать интернет для загрузки зависимостей.

Для Windows x64 достаточно исходников. Фотографии загружаются из папки `mods/catalog/pandakea` во время игры. Откройте PowerShell в каталоге с этим документом.

```powershell
Set-Location .\source
$env:PANDAMART_BANK_TRACE = $null

$env:CARGO_TARGET_DIR = $null
cargo build --locked --release -p phonemod --target x86_64-pc-windows-msvc
```

Готовый файл `source/target/x86_64-pc-windows-msvc/release/phonemod.dll` скопируйте в `mods` под именем `phonemod-v7.dll`. Папку `mods/catalog` целиком возьмите из игрового архива. Для проверки галереи перед тестами задайте `$env:PANDAMART_TEST_CATALOG = (Resolve-Path ../mods/catalog).Path` из папки `source`.

Вместо команды `cargo build` можно запустить [BUILD-AUTOPAY.ps1](source/BUILD-AUTOPAY.ps1) из папки `source`. Скрипт дополнительно создаёт копию `source\build-output\phonemod-v7-autopay.dll`. Он не устанавливает мод.

## Тесты

Из каталога `source` выполните команду.

```powershell
cargo test --locked -p phonemod -p larp-i18n -p phonemod-gpu -p phonemod-hle -p modsig --target x86_64-pc-windows-msvc -- --test-threads=1
```

Контрольные суммы игрового архива приведены в файле SHA256SUMS.txt внутри архива. При повторной сборке контрольная сумма DLL может измениться из-за путей сборки и метаданных компоновщика.
