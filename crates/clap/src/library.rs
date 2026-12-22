use anyhow::{Context, Result, ensure};
use cadence_core::{Plugin, PluginKind};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, OnceLock, RwLock},
};

const MAX_BINARY: u64 = 256 << 20;
const MAX_LIBRARY: u64 = 32 << 20;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Parameter {
    pub id: u32,
    pub name: String,
    pub module: String,
    pub min: f64,
    pub max: f64,
    pub default: f64,
    pub stepped: bool,
    pub automatable: bool,
}

impl Parameter {
    fn accepts(&self, x: f64) -> bool {
        (self.min..=self.max).contains(&x) && (!self.stepped || x.fract() == 0.)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Descriptor {
    #[serde(rename = "clap_id")]
    pub class_id: String,
    pub name: String,
    pub vendor: String,
    pub version: String,
    pub kind: PluginKind,
    #[serde(default)]
    pub latency_48k: u32,
    #[serde(default)]
    pub latency_44100: u32,
    pub params: Vec<Parameter>,
}

impl Descriptor {
    pub fn latency(&self, rate: u32) -> usize {
        if rate == 44100 {
            self.latency_44100 as usize
        } else if self.latency_48k == self.latency_44100 {
            self.latency_48k as usize
        } else {
            (self.latency_48k as f64 * rate as f64 / 48000.).round() as usize
        }
    }

    pub(crate) fn validate(&self) -> Result<()> {
        let text = |s: &str| s.len() <= 512 && !s.chars().any(char::is_control);
        cadence_core::check_name(&self.name)?;
        ensure!(
            text(&self.class_id)
                && !self.class_id.is_empty()
                && text(&self.vendor)
                && text(&self.version)
                && self.latency_48k <= 192000
                && self.latency_44100 <= 192000
                && self.params.len() <= 16384,
            "Invalid plug-in descriptor"
        );
        let mut ids = HashSet::new();
        for p in &self.params {
            ensure!(
                ids.insert(p.id)
                    && p.id != u32::MAX
                    && text(&p.name)
                    && text(&p.module)
                    && p.min < p.max
                    && (p.max - p.min).is_finite()
                    && p.accepts(p.default)
                    && p.accepts(p.min)
                    && p.accepts(p.max),
                "Invalid plug-in parameter"
            );
        }
        Ok(())
    }

    pub fn check(&self, slot: &Plugin) -> Result<()> {
        ensure!(
            self.kind == slot.kind && self.name == slot.name,
            "Use the approved name and type for {}",
            self.name
        );
        if slot.params.is_empty() {
            return Ok(());
        }
        let parameters: std::collections::HashMap<_, _> =
            self.params.iter().map(|p| (p.id, p)).collect();
        for value in &slot.params {
            let p = parameters
                .get(&value.id)
                .with_context(|| format!("Unknown parameter {} on {}", value.id, self.name))?;
            ensure!(
                p.accepts(value.value)
                    && value.motion.is_none_or(|x| p.automatable && p.accepts(x)),
                "Check {} · {} range ({}–{}), step or Motion assignment",
                self.name,
                p.name,
                p.min,
                p.max
            );
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Candidate {
    pub path: PathBuf,
    pub sha256: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Clap,
    Vst3,
}

impl Format {
    pub fn label(self) -> &'static str {
        match self {
            Self::Clap => "CLAP",
            Self::Vst3 => "VST® 3",
        }
    }
}

pub fn is_plugin(path: &Path) -> bool {
    path.extension().is_some_and(|s| s == "clap" || s == "vst3")
}

fn module_path(bundle: &Path) -> PathBuf {
    let mut name = bundle.file_stem().unwrap_or_default().to_owned();
    name.push(".so");
    bundle.join("Contents/x86_64-linux").join(name)
}

fn is_module(path: &Path) -> bool {
    is_plugin(path)
        || path.ancestors().nth(3).is_some_and(|bundle| {
            bundle.extension().is_some_and(|s| s == "vst3") && module_path(bundle) == path
        })
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Approved {
    pub binary: Candidate,
    pub descriptor: Descriptor,
    pub id: String,
}

impl Approved {
    pub fn verify_binary(&self) -> Result<()> {
        ensure!(
            digest(&self.binary.path, &mut std::io::sink())? == self.binary.sha256,
            "Plug-in changed since approval"
        );
        Ok(())
    }

    pub fn slot(&self) -> Plugin {
        Plugin {
            id: self.id.clone(),
            name: self.descriptor.name.clone(),
            kind: self.descriptor.kind,
            bypass: false,
            wet: 1.,
            params: vec![],
        }
    }
}

pub(crate) fn digest(path: &Path, out: &mut dyn Write) -> Result<String> {
    let mut options = File::options();
    options.read(true);
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW);
    }
    let mut input = options
        .open(path)
        .context("Plug-in file is missing or unreadable")?;
    let metadata = input.metadata()?;
    ensure!(
        metadata.is_file() && metadata.len() <= MAX_BINARY,
        "Choose a regular plug-in file up to 256 MiB"
    );
    let mut hasher = Sha256::new();
    let mut buf = [0; 65536];
    let mut total = 0u64;
    loop {
        let n = input.read(&mut buf)?;
        if n == 0 {
            break;
        }
        total += n as u64;
        ensure!(total <= MAX_BINARY, "Plug-in file too large");
        hasher.update(&buf[..n]);
        out.write_all(&buf[..n])?;
    }
    Ok(format!("{:x}", hasher.finalize()))
}

impl Candidate {
    pub fn format(&self) -> Format {
        if self.path.extension().is_some_and(|s| s == "clap") {
            Format::Clap
        } else {
            Format::Vst3
        }
    }

    fn identity(&self, id: &str) -> String {
        let mut hash = Sha256::new();
        if self.format() == Format::Vst3 {
            hash.update(b"vst3\0");
        }
        format!(
            "{:x}",
            hash.chain_update(&self.sha256).chain_update(id).finalize()
        )
    }

    pub fn inspect(path: &Path) -> Result<Self> {
        let mut path = path.canonicalize()?;
        ensure!(
            is_plugin(&path)
                && path
                    .to_str()
                    .is_some_and(|p| !p.chars().any(char::is_control)),
            "Drop a .clap file or .vst3 bundle with a readable path"
        );
        if path.extension().is_some_and(|s| s == "vst3") && path.is_dir() {
            path = module_path(&path);
            let resolved = path
                .canonicalize()
                .with_context(|| format!("Missing Linux module: {}", path.display()))?;
            ensure!(
                resolved == path,
                "Use a .vst3 bundle without internal links"
            );
        }
        let sha256 = digest(&path, &mut std::io::sink())?;
        Ok(Self { path, sha256 })
    }

    pub fn approve(&self) -> Result<usize> {
        let descriptors = crate::probe(self)?;
        let n = descriptors.len();
        ensure!(n > 0, "No compatible instruments or effects");
        update(|entries| {
            entries.retain(|e| e.binary.sha256 != self.sha256 && e.binary.path != self.path);
            for descriptor in descriptors {
                entries.push(Arc::new(Approved {
                    id: self.identity(&descriptor.class_id),
                    binary: self.clone(),
                    descriptor,
                }));
            }
        })?;
        Ok(n)
    }
}

#[derive(Default)]
struct Library {
    file: PathBuf,
    entries: Vec<Arc<Approved>>,
    generation: u64,
}

static SHELF: OnceLock<RwLock<Library>> = OnceLock::new();

fn validate(entries: &[Arc<Approved>]) -> Result<()> {
    let mut ids = HashSet::new();
    for entry in entries {
        let b = &entry.binary;
        ensure!(
            b.path.is_absolute()
                && is_module(&b.path)
                && b.sha256.len() == 64
                && b.sha256.bytes().all(|c| c.is_ascii_hexdigit())
                && entry.id == b.identity(&entry.descriptor.class_id)
                && ids.insert(&entry.id),
            "Invalid plug-in shelf"
        );
        entry.descriptor.validate()?;
    }
    Ok(())
}

pub fn configure(root: &Path) -> Result<()> {
    let file = root.join("approved-clap.json");
    let entries = match file.try_exists()? {
        true => {
            let meta = file.symlink_metadata()?;
            ensure!(
                meta.is_file() && meta.len() <= MAX_LIBRARY,
                "Invalid plug-in shelf file"
            );
            let entries: Vec<_> = serde_json::from_reader(File::open(&file)?.take(MAX_LIBRARY))?;
            validate(&entries)?;
            entries
        }
        false => Vec::new(),
    };
    SHELF
        .set(RwLock::new(Library {
            file,
            entries,
            generation: 1,
        }))
        .ok();
    Ok(())
}

pub fn approved() -> Vec<Arc<Approved>> {
    SHELF
        .get()
        .and_then(|s| s.read().ok())
        .map(|s| s.entries.clone())
        .unwrap_or_default()
}

pub fn generation() -> u64 {
    SHELF
        .get()
        .and_then(|s| s.read().ok())
        .map_or(0, |s| s.generation)
}

pub fn lookup(id: &str) -> Option<Arc<Approved>> {
    SHELF
        .get()?
        .read()
        .ok()?
        .entries
        .iter()
        .find(|e| e.id == id)
        .cloned()
}

fn update(f: impl FnOnce(&mut Vec<Arc<Approved>>)) -> Result<()> {
    let shelf = SHELF.get().context("Plug-in shelf unavailable")?;
    let (file, mut entries, generation) = {
        let s = shelf.read().ok().context("Plug-in shelf unavailable")?;
        (s.file.clone(), s.entries.clone(), s.generation)
    };
    f(&mut entries);
    validate(&entries)?;
    let parent = file.parent().context("No plug-in folder")?;
    fs::create_dir_all(parent)?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    serde_json::to_writer(&mut tmp, &entries)?;
    ensure!(
        tmp.as_file().metadata()?.len() <= MAX_LIBRARY,
        "Plug-in shelf too large"
    );
    tmp.as_file().sync_all()?;
    let mut s = shelf.write().ok().context("Plug-in shelf unavailable")?;
    ensure!(
        s.generation == generation,
        "Plug-in shelf changed, please try again"
    );
    tmp.persist(file)?;
    s.entries = entries;
    s.generation += 1;
    Ok(())
}

pub fn forget(id: &str) -> Result<()> {
    let approval = lookup(id).context("Not a trusted plug-in")?;
    update(|items| items.retain(|e| e.binary.sha256 != approval.binary.sha256))
}

pub fn check(slots: &[Plugin]) -> Result<()> {
    cadence_core::validate_plugins(slots)?;
    for slot in slots.iter().filter(|s| !s.bypass) {
        lookup(&slot.id)
            .with_context(|| format!("{} is not approved here", slot.name))?
            .descriptor
            .check(slot)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approval_pins_only_the_named_linux_image() -> Result<()> {
        let root = tempfile::tempdir()?;
        let bundle = root.path().join("Echo.2.vst3");
        let image = bundle.join("Contents/x86_64-linux/Echo.2.so");
        fs::create_dir_all(image.parent().unwrap())?;
        fs::write(image.with_file_name("another.so"), b"ignore")?;
        assert!(Candidate::inspect(&bundle).is_err());
        fs::write(&image, b"data, not code")?;
        assert!(Candidate::inspect(&image).is_err());
        let candidate = Candidate::inspect(&bundle)?;
        assert_eq!(candidate.format(), Format::Vst3);
        assert_eq!(candidate.path, image.canonicalize()?);
        assert!(is_module(&candidate.path));
        assert!(!is_module(&image.with_file_name("another.so")));
        fs::write(bundle.join("Contents/moduleinfo.json"), b"ignored")?;
        assert_eq!(Candidate::inspect(&bundle)?.sha256, candidate.sha256);
        fs::write(&image, b"different build")?;
        assert_ne!(Candidate::inspect(&bundle)?.sha256, candidate.sha256);
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn internal_bundle_symlinks_cannot_redirect_review() -> Result<()> {
        let root = tempfile::tempdir()?;
        let bundle = root.path().join("Synth.vst3");
        let image = module_path(&bundle);
        fs::create_dir_all(image.parent().unwrap())?;
        let file = root.path().join("different.so");
        fs::write(&file, b"other")?;
        std::os::unix::fs::symlink(file, image)?;
        assert!(Candidate::inspect(&bundle).is_err());
        Ok(())
    }

    #[test]
    fn existing_clap_shelves_and_format_specific_identities() -> Result<()> {
        let entry: Approved = serde_json::from_value(serde_json::json!({
            "binary": {"path":"/rack/Old.clap", "sha256":"6789abcdef0123456789abcdef0123456789abcdef0123456789abcdef012345"},
            "descriptor":{"clap_id":"org.test.device","name":"Old","vendor":"Demo","version":"1","kind":"effect","params":[]},
            "id":"c4cfd6a9885a21271ab1821f9a98328ddbd97c968ffcca729f3e81015241530f"
        }))?;
        let key = &entry.descriptor.class_id;
        assert_eq!(entry.id, entry.binary.identity(key));
        let mut other = entry.binary.clone();
        other.path.set_extension("vst3");
        assert_ne!(entry.id, other.identity(key));
        assert_ne!(other.identity(key), other.identity("other"));
        assert_eq!(
            serde_json::to_value(&entry)?["descriptor"]["clap_id"],
            key.as_str()
        );
        Ok(())
    }
}
