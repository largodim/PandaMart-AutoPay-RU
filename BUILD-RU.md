# Сборка PandaMart AutoPay RU v0.2 by DK

Понадобятся Windows x64, Rust через rustup, Visual Studio Build Tools с компонентами C++ для x64 (MSVC) и Windows SDK. Версия Rust 1.98.1 и целевая платформа заданы в `source/rust-toolchain.toml`. При первом запуске Cargo и rustup могут потребовать интернет для загрузки зависимостей.

Для сборки с фотографиями распакуйте `PandaMart-AutoPay-RU-v0.2-by-DK.zip` и `PandaMart-AutoPay-RU-v0.2-build-assets.zip` в один короткий путь, например `C:\PM`. Рядом с папкой `source` должна появиться папка `build-assets`. Проверьте, что в `build-assets\pandakea` лежат `manifest.csv` и 662 PNG. Этот архив ресурсов совпадает с оригинальным PandaMart-v7-build-assets.zip от Leering. Откройте PowerShell в каталоге с этим документом и выполните команды.

```powershell
Set-Location .\source
$env:PANDAMART_BANK_TRACE = $null
$env:PANDAKEA_PHOTOS = (Resolve-Path ..\build-assets\pandakea).Path
$env:CARGO_TARGET_DIR = $null
cargo build --locked --release -p phonemod --target x86_64-pc-windows-msvc
```

Результат находится в `source\target\x86_64-pc-windows-msvc\release\phonemod.dll`. Для установки дайте копии имя `phonemod-v7.dll`. Трассировка банка отключена. Для полной сборки используйте 662 изображения из build-assets/pandakea. Папку mods/catalog копируйте рядом с DLL отдельно.

Вместо команды `cargo build` можно запустить [BUILD-AUTOPAY.ps1](source/BUILD-AUTOPAY.ps1) из папки `source`. Скрипт дополнительно создаёт копию `source\build-output\phonemod-v7-autopay.dll`. Он не устанавливает мод.

## Тесты

Из каталога `source` выполните команду.

```powershell
cargo test --locked -p phonemod -p larp-i18n -p phonemod-gpu -p phonemod-hle --target x86_64-pc-windows-msvc -- --test-threads=1
```

Контрольные суммы игрового архива приведены в файле SHA256SUMS.txt внутри архива. При повторной сборке контрольная сумма DLL может измениться из-за путей сборки и метаданных компоновщика.

