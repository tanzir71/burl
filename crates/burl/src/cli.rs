//! Console entry points run before the application window or network discovery.
use super::*;
use anyhow::{Context as _, Result, bail, ensure};
use burl_harness::learning::{Library, sync::Mode};
use std::io::{self, Write};
fn yes(prompt: &str) -> Result<bool> {
    print!("{prompt} [y/N] ");
    io::stdout().flush()?;
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    Ok(matches!(
        line.trim().to_ascii_lowercase().as_str(),
        "y" | "yes"
    ))
}
fn run(args: &[String]) -> Result<()> {
    let usage = "Usage · burl sync [owner/repo] | burl export [skill] [--to folder]";
    let name = args[0].as_str();
    if !matches!(name, "sync" | "export") {
        println!("{usage}");
        return Ok(());
    }
    let db = window::storage()
        .context("No history folder")?
        .with_file_name("burl.db");
    let (store, _, _) = Store::start(&db)?;
    let lib = Library::system(store.clone())?;
    if name == "export" {
        let mut rest = &args[1..];
        let skill = if rest.first().is_some_and(|s| s != "--to") {
            let id = rest[0].as_str();
            rest = &rest[1..];
            Some(id)
        } else {
            None
        };
        let folder = match rest {
            [] => skill.unwrap_or("burl-export"),
            [flag, path] if flag == "--to" => path,
            _ => bail!("{usage}"),
        };
        let result = lib.export(skill, &std::env::current_dir()?.join(folder))?;
        println!("Exported to {}", result.display());
    } else {
        ensure!(args.len() <= 2, "{usage}");
        let repo = args.get(1).map_or("", String::as_str);
        let mut private = false;
        let mut review = match lib.sync(repo, Mode::Preview, false, false) {
            Err(e) if e.to_string().contains("GitHub CLI is missing") => {
                private = yes(&format!("{e}"))?;
                if !private {
                    return Ok(());
                }
                lib.sync(repo, Mode::Preview, true, false)?
            }
            Err(e) if !repo.is_empty() && e.to_string().contains("Cannot verify") => {
                if !yes(&format!(
                    "Create {repo} as a private repository if missing?"
                ))? {
                    return Err(e);
                }
                lib.sync(repo, Mode::Preview, false, true)?
            }
            other => other?,
        };
        println!(
            "{} · reviewed global habits and personal skills",
            review.repo
        );
        for change in &mut review.changes {
            let show = |v: &Option<String>| {
                v.as_deref()
                    .unwrap_or("(absent)")
                    .chars()
                    .flat_map(|c| {
                        if c == '\n' || !c.is_control() {
                            vec![c]
                        } else {
                            c.escape_default().collect()
                        }
                    })
                    .collect::<String>()
            };
            println!(
                "\n{}\nLocal\n{}\nRemote\n{}",
                change.path,
                show(&change.local),
                show(&change.remote)
            );
            if change.conflict {
                if yes("Keep this computer's version?")? {
                    change.choice = Some(true)
                } else if yes("Use the remote version?")? {
                    change.choice = Some(false)
                } else {
                    return Ok(());
                }
            } else {
                println!("After sync\n{}", show(&change.merged));
            }
        }
        if yes("Sync now and check hourly when Burl is running?")? {
            let result = lib.sync(repo, Mode::Approve(review), private, false)?;
            ensure!(result.done, "The files changed. Review them again.");
            println!("Synced. Open a new thread for the updated preferences.");
        }
    }
    store.flush().recv_blocking()??;
    Ok(())
}
pub(super) fn handle() {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    #[cfg(feature = "field-check")]
    let field = matches!(args.as_slice(), [arg] if matches!(arg.as_str(), "--field-check" | "--field-report"));
    #[cfg(not(feature = "field-check"))]
    let field = false;
    if !field
        && !args
            .first()
            .is_some_and(|s| matches!(s.as_str(), "sync" | "export" | "--help" | "-h"))
    {
        return;
    }
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn AttachConsole(pid: u32) -> i32;
        }
        // SAFETY: ATTACH_PARENT_PROCESS takes no pointer arguments. Output
        // redirection still works if a console is already attached.
        unsafe {
            AttachConsole(u32::MAX);
        }
    }
    #[cfg(feature = "field-check")]
    if field {
        use burl_harness::field_check;
        let result = window::storage()
            .context("No local storage directory")
            .and_then(|path| {
                let path = path.with_file_name("field-check.db");
                if args[0] == "--field-check" {
                    field_check::start(&path)?;
                    println!("Local test counts enabled in {}", path.display());
                } else {
                    let report = field_check::report(&path)?;
                    print!("{report}");
                    std::process::exit(0);
                }
                Ok(())
            });
        if let Err(err) = result {
            eprintln!("Burl · {err}");
            std::process::exit(1)
        }
        return;
    }
    if let Err(err) = run(&args) {
        eprintln!("Burl · {err}");
        std::process::exit(1)
    }
    std::process::exit(0)
}
