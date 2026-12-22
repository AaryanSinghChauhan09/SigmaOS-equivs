# SigmaOS-equivs Component Wiki

equivs-style metapackage .deb builder from a control file

## Overview

SigmaOS-equivs is a SigmaOS component. **Language:** rust · **Tier:** 2 · **Stability:** beta

**Provides:** `sigmaos-equivs`, `equivs`

**Depends on:** (none)

**License:** GPL-3.0-or-later · **Maturity:** Implemented

**Test evidence:** cargo test: 8 unit tests + 2 AAA CLI integration tests (Multi-Arch validation, 0o755 maintainer scripts preinst/postinst/prerm/postrm); fmt and clippy -D warnings clean

## Engineering principles

SigmaOS components follow fleet-wide rules: single responsibility,
fail-fast errors, secure defaults, SOLID/GRASP, DRY/KISS/YAGNI,
AAA + FIRST testing, SigmaOS identity only, GPL-3.0-or-later, and
`#![forbid(unsafe_code)]` outside kernel/driver modules.

## Development & verification

Run the build/test/lint gates before committing:

```sh
cargo build
cargo test
cargo clippy -- -D warnings
cargo fmt --check
```

See `AGENTS.md` and `COMPONENT.toml` for the full contract and agent rules.

## Roadmap

**Next milestone:** xz compression support and integration with SigmaOS-dpkg-buildpackage

## See Also

- [Home](Home.md)
- [SigmaOS connector](https://github.com/AaryanSinghChauhan09/SigmaOS) — fleet registry and hub

---

*This page summarizes registry metadata; implementation details are established from the component repository's source, CI, and release evidence.*
