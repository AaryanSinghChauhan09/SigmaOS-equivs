#![forbid(unsafe_code)]
//! sigmaos-equivs — build metapackage .deb files from equivs control files.

use sigmaos_equivs::{equivs_build, MetaPackage};
use std::path::PathBuf;
use std::process::ExitCode;

fn usage() -> ! {
    eprintln!("usage:");
    eprintln!("  sigmaos-equivs build <control> [-o out.deb] [--payload <dir>]");
    eprintln!("  sigmaos-equivs check <control>");
    eprintln!("  sigmaos-equivs filename <control>");
    std::process::exit(2);
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        usage();
    }
    let r: Result<(), String> = (|| match args[0].as_str() {
        "build" => {
            let control = PathBuf::from(args.get(1).ok_or("build needs <control>")?);
            let mut out: Option<PathBuf> = None;
            let mut payload: Option<PathBuf> = None;
            let mut i = 2;
            while i < args.len() {
                match args[i].as_str() {
                    "-o" | "--output" => {
                        i += 1;
                        out = Some(PathBuf::from(args.get(i).ok_or("-o needs a path")?));
                    }
                    "--payload" => {
                        i += 1;
                        payload = Some(PathBuf::from(args.get(i).ok_or("--payload needs a dir")?));
                    }
                    other => return Err(format!("unknown arg: {other}")),
                }
                i += 1;
            }
            let pkg = MetaPackage::from_control_file(&control, payload.as_deref())
                .map_err(|e| e.to_string())?;
            let deb = pkg.build().map_err(|e| e.to_string())?;
            let dest = out.unwrap_or_else(|| PathBuf::from(format!("./{}", pkg.filename())));
            std::fs::write(&dest, &deb).map_err(|e| e.to_string())?;
            println!("wrote {} ({} bytes)", dest.display(), deb.len());
            Ok(())
        }
        "check" => {
            let control = PathBuf::from(args.get(1).ok_or("check needs <control>")?);
            let text = std::fs::read_to_string(&control).map_err(|e| e.to_string())?;
            let deb = equivs_build(&text).map_err(|e| e.to_string())?;
            println!("control OK — would produce {}-byte .deb", deb.len());
            Ok(())
        }
        "filename" => {
            let control = PathBuf::from(args.get(1).ok_or("filename needs <control>")?);
            let text = std::fs::read_to_string(&control).map_err(|e| e.to_string())?;
            let pkg = MetaPackage {
                control: sigmaos_equivs::parse_control(&text).map_err(|e| e.to_string())?,
                data_files: vec![],
            };
            pkg.validate().map_err(|e| e.to_string())?;
            println!("{}", pkg.filename());
            Ok(())
        }
        other => Err(format!("unknown command: {other}")),
    })();
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
