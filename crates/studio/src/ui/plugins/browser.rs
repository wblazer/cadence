use super::*;
use std::fs;

fn folder() -> PathBuf {
    crate::storage::home().join("plugins")
}

fn list_files(dirs: &[PathBuf]) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for dir in dirs {
        let Ok(items) = fs::read_dir(dir) else {
            continue;
        };
        for item in items.flatten() {
            let path = item.path();
            if cadence_clap::is_plugin(&path)
                && item.file_type().is_ok_and(|f| {
                    f.is_file()
                        || f.is_symlink()
                        || (f.is_dir() && path.extension().is_some_and(|e| e == "vst3"))
                })
            {
                files.push(path);
            }
        }
    }
    files.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
    files
}

pub(crate) fn find_files(installed: bool) -> Result<(PathBuf, Vec<PathBuf>)> {
    let dirs = if installed {
        let mut paths = vec![
            PathBuf::from("/usr/lib/clap"),
            PathBuf::from("/usr/local/lib/clap"),
            PathBuf::from("/run/current-system/sw/lib/clap"),
            PathBuf::from("/usr/lib/vst3"),
            PathBuf::from("/usr/local/lib/vst3"),
            PathBuf::from("/run/current-system/sw/lib/vst3"),
        ];
        if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
            paths.push(home.join(".clap"));
            paths.push(home.join(".nix-profile/lib/clap"));
            paths.push(home.join(".vst3"));
            paths.push(home.join(".nix-profile/lib/vst3"));
        }
        paths
    } else {
        let dir = folder();
        fs::create_dir_all(&dir)?;
        ensure!(
            dir.symlink_metadata()?.is_dir(),
            "Use a real plug-ins folder"
        );
        vec![dir]
    };
    Ok((folder(), list_files(&dirs)))
}

fn find(s: &mut Studio, installed: bool) {
    s.shelf_job(move || Ok(Done::Files(installed, find_files(installed)?.1)));
}

fn cancel(s: &mut Studio) {
    s.plugins.review = None;
    s.plugins.forget = None;
}

fn confirm(file: &Candidate, forget: Option<String>, w: f32, h: f32) -> El {
    let path = file.path.display().to_string();
    let name = file.path.file_name().unwrap_or_default().to_string_lossy();
    let caption = if forget.is_some() {
        "Remove trust for this file?".to_owned()
    } else {
        format!("Trust this {} module?", file.format().label())
    };
    let note = if forget.is_some() {
        "Stops its devices here. Songs keep their settings."
    } else {
        "Native code. Allow this build in songs and agent edits."
    };
    let mut details = col()
        .size(w - 8., h - 42.)
        .gap(5.)
        .scroll(ScrollSpec::default())
        .child(txt(caption, 16., 680., main()))
        .child(txt(name, 13., 630., accent()).max_w(w - 15.))
        .child(label(note, 12., sub()).max_w(w - 15.))
        .child(label(&path, 11.5, dim()).max_w(w - 15.).help(&path))
        .child(txt("SHA-256", 10., 640., sub()));
    for part in file.sha256.as_bytes().chunks(32) {
        details = details.child(label(String::from_utf8_lossy(part), 11., mint()));
    }
    if file.format() == cadence_clap::Format::Vst3 {
        details = details.child(
            label(super::VST_CREDIT, 10., dim())
                .max_w(w - 15.)
                .help(super::VST_CREDIT),
        );
    }
    let candidate = file.clone();
    let title = if forget.is_some() {
        "Remove trust"
    } else {
        "Trust & probe"
    };
    col().size(w, h).gap(8.).child(details).child(
        row()
            .gap(8.)
            .child(chip("plug-cancel", "Cancel", 78., raised(), main(), cancel))
            .child(chip(
                "plug-confirm",
                title,
                126.,
                accent(),
                ink(),
                move |s| {
                    let file = candidate.clone();
                    let revoke = forget.clone();
                    cancel(s);
                    s.shelf_job(move || {
                        if let Some(id) = revoke {
                            cadence_clap::forget(&id)?;
                            Ok(Done::Updated("Plug-in trust removed".into()))
                        } else {
                            let n = file.approve()?;
                            Ok(Done::Updated(format!(
                                "Approved · {n} {} {}",
                                file.format().label(),
                                if n == 1 { "device" } else { "devices" }
                            )))
                        }
                    });
                },
            )),
    )
}

pub(super) fn view(s: &Studio, w: f32, h: f32) -> El {
    if s.plugins.pending.is_some() {
        return col().size(w, h).center().child(label(
            "Checking in an isolated process…",
            13.,
            sub(),
        ));
    }
    if let Some(file) = &s.plugins.review {
        return confirm(file, None, w, h);
    }
    if let Some(entry) = &s.plugins.forget {
        return confirm(&entry.binary, Some(entry.id.clone()), w, h);
    }
    let local = s.plugins.files.is_some();
    let installed = s.plugins.files.as_ref().is_some_and(|v| v.0);
    let subtitle = if installed {
        "Installed"
    } else if local {
        "Local files"
    } else {
        "Approved here"
    };
    let button = if local {
        chip(
            "plug-library",
            "Back to shelf",
            111.,
            raised(),
            main(),
            |s| s.plugins.files = None,
        )
    } else {
        chip("plug-find", "Find plug-ins", 119., raised(), mint(), |s| {
            find(s, false)
        })
        .help(format!(
            "List files without loading them · {}",
            folder().display()
        ))
    };
    let mut head = row()
        .size(w, 32.)
        .center_y()
        .child(txt(subtitle, 15., 650., main()))
        .child(el().grow(1.));
    if local {
        head = head.child(
            chip(
                "plug-installed",
                if installed { "Local" } else { "Installed" },
                82.,
                clear(),
                mint(),
                move |s| find(s, !installed),
            )
            .help("List names in user and system plug-in folders without opening files"),
        );
    }
    let head = head.child(button);
    let mut list = col()
        .key(format!("plug-list-{local}"))
        .gap(4.)
        .size(w, h - 40.)
        .scroll(ScrollSpec::default());
    if let Some((_, files)) = &s.plugins.files {
        let path = if installed {
            "User and system plug-in folders · Linux".to_owned()
        } else {
            folder().display().to_string()
        };
        list = list.child(label(&path, 12., dim()).help(&path).max_w(w - 12.));
        if files.is_empty() {
            list = list.child(
                label(
                    "No plug-ins here. Drop a .clap file or .vst3 bundle.",
                    12.,
                    sub(),
                )
                .max_w(w - 12.),
            );
        }
        for (i, file) in files.iter().enumerate() {
            let path = file.clone();
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            list = list.child(
                action(format!("plug-file-{i}"), &name, w - 8., 37.)
                    .help(file.display().to_string())
                    .px(10.)
                    .fill(raised())
                    .child(txt(name.to_string(), 13., 610., main()).max_w(w - 120.))
                    .child(el().grow(1.))
                    .child(label("Review", 12., mint()))
                    .on_press(move |s: &mut Studio| s.review_plugin(path.clone())),
            );
        }
    } else {
        let entries = cadence_clap::approved();
        if entries.is_empty() {
            list = list.child(
                col()
                    .size(w - 8., (h - 48.).max(105.))
                    .center()
                    .gap(7.)
                    .fill(base())
                    .radius(9.)
                    .child(glyph(&SOUND, 26., mint()))
                    .child(
                        txt("Drop a .clap file or .vst3 bundle", 15., 670., main()).max_w(w - 20.),
                    )
                    .child(
                        label("Instruments and effects from sources you trust", 12., sub())
                            .max_w(w - 20.),
                    ),
            );
        }
        for (i, item) in entries.into_iter().enumerate() {
            let descriptor = &item.descriptor;
            let (tag, fg) = match descriptor.kind {
                PluginKind::Instrument => ("INST", accent()),
                PluginKind::Effect => ("FX", mint()),
            };
            let add = item.clone();
            let replacing = descriptor.kind == PluginKind::Instrument
                && s.track().is_some_and(|t| {
                    t.plugins
                        .first()
                        .is_some_and(|p| p.kind == PluginKind::Instrument)
                });
            let label_text = if replacing { "Replace" } else { "Insert" };
            let available = w - 185.;
            let pick = action(format!("plug-install-{i}"), &descriptor.name, w - 46., 47.)
                .gap(9.)
                .px(10.)
                .fill(base())
                .child(txt(tag, 10., 700., fg).w(27.))
                .child(
                    col()
                        .w(available)
                        .gap(2.)
                        .child(txt(&descriptor.name, 13., 620., main()).max_w(available))
                        .child(
                            label(
                                format!(
                                    "{}  ·  {}  ·  {}",
                                    item.binary.format().label(),
                                    descriptor.vendor,
                                    descriptor.version
                                ),
                                11.,
                                dim(),
                            )
                            .max_w(available),
                        ),
                )
                .child(el().grow(1.))
                .child(txt(label_text, 12., 640., fg))
                .on_press(move |s: &mut Studio| s.choose_plugin(&add));
            list = list.child(
                row()
                    .size(w - 6., 47.)
                    .center_y()
                    .gap(4.)
                    .child(pick)
                    .child(tool(
                        format!("plug-forget-{i}"),
                        "Review or remove trust for this file",
                        &MORE,
                        sub(),
                        move |s| s.plugins.forget = Some(item.clone()),
                    )),
            );
        }
    }
    col().size(w, h).gap(7.).child(head).child(list)
}
