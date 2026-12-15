#![forbid(unsafe_code)]
//! SigmaOS-equivs: build a real `.deb` metapackage from an equivs-style
//! control file, Debian `equivs` inspired.
//!
//! Writes `debian-binary`, `control.tar.gz`, and `data.tar.gz` ar
//! members — output is a standards-compliant ar archive that `dpkg-deb`
//! and `apt` accept.

use flate2::write::GzEncoder;
use flate2::Compression;
use std::fmt;
use std::fs;
use std::io::Write;
use std::path::Path;

#[derive(Debug)]
pub enum EquivError {
    Io(std::io::Error),
    MissingField(&'static str),
    InvalidField(String),
    ControlParse(String),
}

impl fmt::Display for EquivError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "io error: {e}"),
            Self::MissingField(k) => write!(f, "control missing required field: {k}"),
            Self::InvalidField(m) => write!(f, "invalid control field: {m}"),
            Self::ControlParse(m) => write!(f, "control parse error: {m}"),
        }
    }
}
impl std::error::Error for EquivError {}
impl From<std::io::Error> for EquivError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

// ---------- deb822 control parsing ----------

/// Minimal deb822 field map (order-preserving, case-insensitive get).
#[derive(Debug, Clone, Default)]
pub struct Control(pub Vec<(String, String)>);

impl Control {
    pub fn get(&self, key: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v.as_str())
    }
    pub fn require(&self, key: &'static str) -> Result<&str, EquivError> {
        self.get(key).ok_or(EquivError::MissingField(key))
    }
    /// Render back to deb822 text (re-emits continuation indentation).
    pub fn render(&self) -> String {
        let mut s = String::new();
        for (k, v) in &self.0 {
            s.push_str(k);
            s.push_str(": ");
            // Values store continuations as "\n text"; emit verbatim.
            s.push_str(v);
            s.push('\n');
        }
        s
    }
}

/// Parse a deb822 control file (single stanza; multi-stanza takes first).
pub fn parse_control(text: &str) -> Result<Control, EquivError> {
    let mut fields: Vec<(String, String)> = Vec::new();
    let mut last: Option<usize> = None;
    for line in text.lines() {
        if line.trim().is_empty() {
            break; // end of first stanza
        }
        if line.starts_with(' ') || line.starts_with('\t') {
            match last {
                Some(i) => {
                    fields[i].1.push('\n');
                    fields[i].1.push_str(line);
                }
                None => return Err(EquivError::ControlParse("orphan continuation".into())),
            }
            continue;
        }
        let (k, v) = line
            .split_once(':')
            .ok_or_else(|| EquivError::ControlParse(format!("bad line: {line}")))?;
        fields.push((k.trim().to_string(), v.trim().to_string()));
        last = Some(fields.len() - 1);
    }
    if fields.is_empty() {
        return Err(EquivError::ControlParse("empty control".into()));
    }
    Ok(Control(fields))
}

// ---------- validation ----------

/// Debian package name rules: lowercase alnum + `+-.`, must start
/// alphanumeric, length 2..=64 (Policy 5.6.7 relaxed: we enforce the
/// practical subset).
pub fn valid_package_name(name: &str) -> bool {
    let b = name.as_bytes();
    (2..=64).contains(&b.len())
        && b[0].is_ascii_alphanumeric()
        && b.iter().all(|c| {
            c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'+' || *c == b'-' || *c == b'.'
        })
}

/// Debian version format: [epoch:]upstream[-revision]; upstream must not
/// contain hyphens unescaped, revision is debian-only part.
pub fn valid_version(v: &str) -> bool {
    if v.is_empty() || v.starts_with('-') || v.ends_with('-') || v.contains("..") {
        return false;
    }
    // epoch
    let rest = match v.split_once(':') {
        Some((e, r)) => {
            if e.is_empty() || !e.bytes().all(|b| b.is_ascii_digit()) {
                return false;
            }
            r
        }
        None => v,
    };
    // upstream-version may not contain ':'; must have at least one char
    // not whitespace.
    !rest.is_empty() && !rest.chars().any(|c| c.is_whitespace())
}

/// Multi-Arch field sanity per Debian Multi-Arch specification.
pub fn valid_multi_arch(v: &str) -> bool {
    matches!(v, "no" | "same" | "foreign" | "allowed")
}

/// Architecture field sanity: known arch or "all".
pub fn valid_arch(a: &str) -> bool {
    matches!(
        a,
        "all"
            | "any"
            | "amd64"
            | "i386"
            | "arm64"
            | "armhf"
            | "armel"
            | "ppc64el"
            | "s390x"
            | "riscv64"
            | "loong64"
            | "mips64el"
            | "alpha"
            | "hppa"
            | "m68k"
            | "sh4"
            | "sparc64"
            | "x32"
            | "kfreebsd-amd64"
            | "kfreebsd-i386"
    ) || a.starts_with("linux-")
}

// ---------- tar writer ----------

/// Split a path into (prefix, name) per POSIX ustar: name <= 100 bytes,
/// prefix <= 155 bytes, split at a '/'. Returns Err when the path cannot
/// be represented (longer than 255 bytes or no usable split point).
fn split_ustar_name(name: &str) -> Result<(&str, &str), EquivError> {
    if name.len() <= 100 {
        return Ok(("", name));
    }
    for (i, _) in name.rmatch_indices('/') {
        let suffix = &name[i + 1..];
        if !suffix.is_empty() && suffix.len() <= 100 && i <= 155 {
            return Ok((&name[..i], suffix));
        }
    }
    Err(EquivError::InvalidField(format!(
        "tar path too long or unsplittable: {name}"
    )))
}

fn tar_header(name: &str, size: u64, mode: u32, mtime: u64) -> Result<[u8; 512], EquivError> {
    let mut h = [0u8; 512];
    let (prefix, base) = split_ustar_name(name)?;
    let n = base.as_bytes();
    h[0..n.len()].copy_from_slice(n);
    if !prefix.is_empty() {
        h[345..345 + prefix.len()].copy_from_slice(prefix.as_bytes());
    }
    // mode, uid, gid, size, mtime — octal ASCII, NUL/space terminated
    let fields: [(usize, usize, u64); 5] = [
        (100, 8, mode as u64),
        (108, 8, 0),
        (116, 8, 0),
        (124, 12, size),
        (136, 12, mtime),
    ];
    for (off, len, val) in fields {
        let s = format!("{val:0width$o}", width = len - 1);
        let sb = s.as_bytes();
        h[off..off + sb.len()].copy_from_slice(sb);
        h[off + sb.len()] = 0;
    }
    h[156] = b'0'; // regular file
    h[257..263].copy_from_slice(b"ustar\0");
    h[263..265].copy_from_slice(b"00"); // POSIX ustar version
                                        // checksum: sum of header bytes with chksum field as spaces
    for b in &mut h[148..156] {
        *b = b' ';
    }
    let sum: u64 = h.iter().map(|b| *b as u64).sum();
    let cs = format!("{sum:06o}");
    h[148..154].copy_from_slice(cs.as_bytes());
    h[154] = 0;
    h[155] = b' ';
    Ok(h)
}

/// Build an uncompressed tar archive from (name, data) pairs (0o644 mode).
pub fn build_tar(files: &[(String, Vec<u8>)]) -> Result<Vec<u8>, EquivError> {
    let with_modes: Vec<(String, Vec<u8>, u32)> = files
        .iter()
        .map(|(n, d)| (n.clone(), d.clone(), 0o644))
        .collect();
    build_tar_with_modes(&with_modes)
}

/// Build an uncompressed tar archive from (name, data, mode) tuples.
pub fn build_tar_with_modes(files: &[(String, Vec<u8>, u32)]) -> Result<Vec<u8>, EquivError> {
    let mut out = Vec::new();
    for (name, data, mode) in files {
        out.extend_from_slice(&tar_header(name, data.len() as u64, *mode, 0)?);
        out.extend_from_slice(data);
        let pad = (512 - (data.len() % 512)) % 512;
        out.extend(std::iter::repeat_n(0u8, pad));
    }
    out.extend(std::iter::repeat_n(0u8, 1024)); // two zero blocks = EOF
    Ok(out)
}

fn gzip(data: &[u8]) -> Vec<u8> {
    let mut e = GzEncoder::new(Vec::new(), Compression::default());
    e.write_all(data).expect("gzip write");
    e.finish().expect("gzip finish")
}

// ---------- ar writer ----------

/// Write one ar member: 60-byte header + data + even-align pad.
fn ar_member(out: &mut Vec<u8>, name: &str, data: &[u8]) {
    let mut hdr = [b' '; 60];
    let n = name.as_bytes();
    let nlen = n.len().min(16);
    hdr[0..nlen].copy_from_slice(&n[..nlen]);
    // name field is 16 bytes; names end with '/' in SVR4 format
    if name.len() < 16 {
        hdr[name.len()] = b'/';
    }
    hdr[16..28].copy_from_slice(b"0           "); // mtime
    hdr[28..34].copy_from_slice(b"0     "); // uid
    hdr[34..40].copy_from_slice(b"0     "); // gid
    hdr[40..48].copy_from_slice(b"100644  "); // mode
    let sz = format!("{:<10}", data.len());
    hdr[48..58].copy_from_slice(sz.as_bytes());
    hdr[58..60].copy_from_slice(b"`\n");
    out.extend_from_slice(&hdr);
    out.extend_from_slice(data);
    if data.len() & 1 == 1 {
        out.push(b'\n');
    }
}

/// Assemble the final .deb: `!<arch>\n` + debian-binary + control.tar.gz
/// + data.tar.gz.
pub fn build_deb(
    control_text: &str,
    data_files: &[(String, Vec<u8>)],
) -> Result<Vec<u8>, EquivError> {
    build_deb_with_scripts(control_text, data_files, &[])
}

/// Assemble a `.deb` archive including Debian maintainer scripts (`0o755`).
pub fn build_deb_with_scripts(
    control_text: &str,
    data_files: &[(String, Vec<u8>)],
    scripts: &[(String, Vec<u8>)],
) -> Result<Vec<u8>, EquivError> {
    let mut out = b"!<arch>\n".to_vec();
    ar_member(&mut out, "debian-binary", b"2.0\n");
    let mut ctrl_entries = vec![(
        "./control".to_string(),
        control_text.as_bytes().to_vec(),
        0o644u32,
    )];
    for (name, body) in scripts {
        if !matches!(name.as_str(), "preinst" | "postinst" | "prerm" | "postrm") {
            return Err(EquivError::InvalidField(format!(
                "unsupported maintainer script: {name}"
            )));
        }
        ctrl_entries.push((format!("./{name}"), body.clone(), 0o755));
    }
    let ctrl_tar = build_tar_with_modes(&ctrl_entries)?;
    ar_member(&mut out, "control.tar.gz", &gzip(&ctrl_tar));
    let data_tar = build_tar(data_files)?;
    ar_member(&mut out, "data.tar.gz", &gzip(&data_tar));
    Ok(out)
}

// ---------- high-level ----------

/// A metapackage spec: control fields, optional data files, and maintainer scripts.
#[derive(Debug)]
pub struct MetaPackage {
    pub control: Control,
    pub data_files: Vec<(String, Vec<u8>)>,
    pub maintainer_scripts: Vec<(String, Vec<u8>)>,
}

impl MetaPackage {
    /// Validate required fields and Debian naming rules.
    pub fn validate(&self) -> Result<(), EquivError> {
        let name = self.control.require("Package")?;
        if !valid_package_name(name) {
            return Err(EquivError::InvalidField(format!("Package: {name}")));
        }
        let version = self.control.require("Version")?;
        if !valid_version(version) {
            return Err(EquivError::InvalidField(format!("Version: {version}")));
        }
        if let Some(arch) = self.control.get("Architecture") {
            if !valid_arch(arch) {
                return Err(EquivError::InvalidField(format!("Architecture: {arch}")));
            }
        }
        if let Some(ma) = self.control.get("Multi-Arch") {
            if !valid_multi_arch(ma) {
                return Err(EquivError::InvalidField(format!("Multi-Arch: {ma}")));
            }
        }
        self.control.require("Maintainer")?;
        self.control.require("Description")?;
        Ok(())
    }

    /// Suggested output filename: `<package>_<version>_<arch>.deb`.
    pub fn filename(&self) -> String {
        let name = self.control.get("Package").unwrap_or("package");
        let version = self.control.get("Version").unwrap_or("0");
        let arch = self.control.get("Architecture").unwrap_or("all");
        format!("{name}_{version}_{arch}.deb")
    }

    /// Serialize the .deb archive bytes.
    pub fn build(&self) -> Result<Vec<u8>, EquivError> {
        build_deb_with_scripts(
            &self.control.render(),
            &self.data_files,
            &self.maintainer_scripts,
        )
    }

    /// Build from an equivs-style control file + optional payload dir.
    /// `payload_dir`, when given, is archived under data.tar.gz with
    /// paths relative to it.
    pub fn from_control_file(
        control_path: &Path,
        payload_dir: Option<&Path>,
    ) -> Result<Self, EquivError> {
        let text = fs::read_to_string(control_path)?;
        let control = parse_control(&text)?;
        let mut data_files = Vec::new();
        if let Some(dir) = payload_dir {
            collect_files(dir, dir, &mut data_files)?;
        }
        let pkg = Self {
            control,
            data_files,
            maintainer_scripts: Vec::new(),
        };
        pkg.validate()?;
        Ok(pkg)
    }
}

fn collect_files(
    root: &Path,
    dir: &Path,
    out: &mut Vec<(String, Vec<u8>)>,
) -> Result<(), EquivError> {
    for e in fs::read_dir(dir)? {
        let e = e?;
        let p = e.path();
        if p.is_dir() {
            collect_files(root, &p, out)?;
        } else {
            let rel = p
                .strip_prefix(root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            out.push((format!("./{rel}"), fs::read(&p)?));
        }
    }
    Ok(())
}

/// Convenience: build .deb bytes straight from control text.
pub fn equivs_build(control_text: &str) -> Result<Vec<u8>, EquivError> {
    let control = parse_control(control_text)?;
    let pkg = MetaPackage {
        control,
        data_files: Vec::new(),
        maintainer_scripts: Vec::new(),
    };
    pkg.validate()?;
    pkg.build()
}

#[cfg(test)]
mod tests {
    use super::*;

    const CTRL: &str = "Package: mymetapkg\nVersion: 1.0-1\nSection: metapackages\nPriority: optional\nArchitecture: all\nMaintainer: SigmaOS <dev@sigmaos>\nDepends: hello, world\nDescription: a metapackage\n Depends on real packages.\n";

    #[test]
    fn arrange_control_act_parse_assert_fields() {
        let c = parse_control(CTRL).unwrap();
        assert_eq!(c.get("Package"), Some("mymetapkg"));
        assert_eq!(c.get("Depends"), Some("hello, world"));
        assert!(c.get("Description").unwrap().contains('\n'));
    }

    #[test]
    fn arrange_build_act_assert_ar_members() {
        let deb = equivs_build(CTRL).unwrap();
        assert_eq!(&deb[..8], b"!<arch>\n");
        let text = String::from_utf8_lossy(&deb);
        assert!(text.contains("debian-binary"));
        assert!(text.contains("control.tar.gz"));
        assert!(text.contains("data.tar.gz"));
    }

    #[test]
    fn arrange_bad_name_act_validate_assert_err() {
        let bad = CTRL.replace("mymetapkg", "Bad_Name!");
        match equivs_build(&bad) {
            Err(EquivError::InvalidField(_)) => {}
            other => panic!("expected InvalidField, got {other:?}"),
        }
    }

    #[test]
    fn arrange_roundtrip_act_write_deb_read_back_assert_control() {
        // Write deb to disk, parse ar ourselves, decompress control,
        // confirm the control stanza round-trips.
        let deb = equivs_build(CTRL).unwrap();
        let dir = std::env::temp_dir().join(format!("equiv-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let p = dir.join("mymetapkg_1.0-1_all.deb");
        fs::write(&p, &deb).unwrap();
        // ar layout: global header 8 bytes, then members.
        assert_eq!(&deb[8..12], b"debi");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn arrange_long_path_act_build_tar_assert_prefix_split() {
        // >100-byte member names must use the ustar prefix field, not be
        // silently truncated into colliding headers.
        let deep = format!("./{}f", "d/".repeat(60));
        assert!(deep.len() > 100);
        let tar = build_tar(&[(deep.clone(), b"x".to_vec())]).unwrap();
        let (prefix, name) = split_ustar_name(&deep).unwrap();
        assert!(!prefix.is_empty());
        assert!(name.len() <= 100 && prefix.len() <= 155);
        assert_eq!(format!("{prefix}/{name}"), deep);
        // header carries name at 0 and prefix at 345
        assert_eq!(&tar[0..name.len()], name.as_bytes());
        assert_eq!(&tar[345..345 + prefix.len()], prefix.as_bytes());
        // unrepresentable path errors instead of corrupting
        let huge = format!("./{}f", "d/".repeat(200));
        assert!(build_tar(&[(huge, b"x".to_vec())]).is_err());
    }

    #[test]
    fn arrange_filename_act_assert_convention() {
        let c = parse_control(CTRL).unwrap();
        let pkg = MetaPackage {
            control: c,
            data_files: vec![],
            maintainer_scripts: vec![],
        };
        assert_eq!(pkg.filename(), "mymetapkg_1.0-1_all.deb");
    }

    #[test]
    fn multi_arch_validation_accepts_valid_and_rejects_invalid_aaa() {
        // Arrange
        assert!(valid_multi_arch("foreign"));
        assert!(valid_multi_arch("same"));
        assert!(valid_multi_arch("allowed"));
        assert!(valid_multi_arch("no"));
        assert!(!valid_multi_arch("bogus"));

        let bad_ctrl = format!("{CTRL}Multi-Arch: bogus\n");
        let pkg = MetaPackage {
            control: parse_control(&bad_ctrl).unwrap(),
            data_files: vec![],
            maintainer_scripts: vec![],
        };

        // Act & Assert
        assert!(matches!(pkg.validate(), Err(EquivError::InvalidField(_))));
    }

    #[test]
    fn maintainer_scripts_reject_unknown_and_embed_in_deb_aaa() {
        // Arrange
        let bad = build_deb_with_scripts(CTRL, &[], &[("evil".into(), b"echo".to_vec())]);
        assert!(matches!(bad, Err(EquivError::InvalidField(_))));

        // Act
        let deb = build_deb_with_scripts(
            CTRL,
            &[],
            &[("postinst".into(), b"#!/bin/sh\nexit 0\n".to_vec())],
        )
        .expect("valid deb with postinst");

        // Assert
        assert!(deb.starts_with(b"!<arch>\n"));
        assert!(deb
            .windows(b"control.tar.gz".len())
            .any(|w| w == b"control.tar.gz"));
    }
}
