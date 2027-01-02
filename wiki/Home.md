# SigmaOS-equivs

equivs-style metapackage .deb builder from a control file

**Status:** Implemented · stability `beta` · rust · GPL-3.0-or-later

## Component Contract

- **Provides:** `sigmaos-equivs`, `equivs`
- **Depends on:** none declared
- **Test evidence:** `cargo test: 8 unit tests + 2 AAA CLI integration tests (Multi-Arch validation, 0o755 maintainer scripts preinst/postinst/prerm/postrm); fmt and clippy -D warnings clean`
- **Next milestone:** xz compression support and integration with SigmaOS-dpkg-buildpackage

## Overview

`equivs`-style metapackage `.deb` builder — turns an equivs control file
into a real, installable Debian binary package. Pure Rust ar + ustar tar +
gzip writer; no `dpkg-deb` required to produce output.

## Usage

```sh
sigmaos-equivs build <control> [-o out.deb] [--payload <dir>]
sigmaos-equivs check <control>
sigmaos-equivs filename <control>
```

`--payload <dir>` archives a directory tree into `data.tar.gz`;
omit it for a pure metapackage (empty data archive).

## Validation

Required fields: `Package`, `Version`, `Maintainer`, `Description`.
Enforces Debian package-name, version, and architecture rules.

Output verified with `dpkg-deb -I` / `dpkg-deb -c`.

## What's next

- Declared next milestone: xz compression support and integration with SigmaOS-dpkg-buildpackage
- Harden edge cases, extend differential tests against the reference behavior, and wire the component into the ISO image / dependent suites.
- Agent entry points: `AGENTS.md` (rules), `STATUS.md` (current state + fleet connections), `COMPONENT.toml` (contract), `wiki/` (full docs).

## See Also

- `SigmaOS-dpkg` — package database and .deb parsing
- `SigmaOS-dpkg-scan` — Packages/Sources index generation
- `SigmaOS-debootstrap` — base-system installation

## Links

- [Repository](https://github.com/AaryanSinghChauhan09/SigmaOS-equivs)
- [README](../README.md) · [AGENTS](../AGENTS.md) · [COMPONENT.toml](../COMPONENT.toml)
- [SigmaOS Fleet Registry](https://github.com/AaryanSinghChauhan09/SigmaOS)
- [SigmaOS Documentation](https://github.com/AaryanSinghChauhan09/SigmaOS/wiki)
