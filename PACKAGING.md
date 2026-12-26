# Notes For Package Maintainers

## Linking Against System Packages

The default Cargo features for **Trochee** bundle SQLite and enable audio
calls and desktop integration. Building the bundled Opus codec requires CMake.
Package maintainers may want to link against the system's SQLite instead. To do so, you'll
want to build without the default features, and explicitly add back the others:

```
% cargo build --release --locked --no-default-features --features=desktop,audio-calls
```

## Enabling LTO

Enabling LTO can result in smaller binaries. There is a separate profile to
enable it when building:

```
% cargo build --profile release-lto
```

Note that this [can fail][ring-lto] in some build environments if both Clang
and GCC are present.

## Documentation

In addition to the compiled binary, there are other files in the repo that
you'll want to install as part of a package:

<!-- Please keep in sync w/ the `deb`/`generate-rpm` sections of `Cargo.toml` -->
| Repository Path         | Installed Path (may vary per OS)                |
| ----------------------- | ----------------------------------------------- |
| /trochee.desktop           | /usr/share/applications/trochee.desktop            |
| /config.example.toml    | /usr/share/trochee/config.example.toml             |
| /config.full.toml       | /usr/share/trochee/config.full.toml                |
| /themes/                | /usr/share/trochee/themes/                         |
| /docs/trochee-256x256.png  | /usr/share/icons/hicolor/256x256/apps/trochee.png  |
| /docs/trochee-512x512.png  | /usr/share/icons/hicolor/512x512/apps/trochee.png  |
| /docs/trochee.svg          | /usr/share/icons/hicolor/scalable/apps/trochee.svg |
| /docs/trochee.1            | /usr/share/man/man1/trochee.1                      |
| /docs/trochee.5            | /usr/share/man/man5/trochee.5                      |
| /docs/trochee.metainfo.xml | /usr/share/metainfo/io.github.DimitriiTrater.trochee.metainfo.xml |
| /LICENSE | /usr/share/licenses/trochee/LICENSE |

[ring-lto]: https://github.com/briansmith/ring/issues/1444

<!-- Modified by DimitriiTrater for Trochee, a fork of iamb. -->
