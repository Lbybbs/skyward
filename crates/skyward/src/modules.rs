//! KernelSU and Magisk modules, as the recovery can list them and turn them
//! off before the system starts.
//!
//! A module is a folder under `/data/adb/modules` named by its id, holding a
//! `module.prop` and, once turned off, a `disable` file; one marked with a
//! `remove` file is taken away by the next start. The recovery writes those
//! two files rather than touching what the module runs, so a module that
//! keeps the system from starting is turned off from here and the system
//! starts with the module inert.

use anyhow::{Context, Result, ensure};
use std::fs;
use std::path::{Path, PathBuf};

/// Where both KernelSU and Magisk keep their modules.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub const MODULES: &str = "/data/adb/modules";

/// The file whose presence turns a module off.
const DISABLE: &str = "disable";
/// The file whose presence has the next start remove the module.
const REMOVE: &str = "remove";
/// The file whose presence marks a module as updated by the next start.
const UPDATE: &str = "update";

/// One module, as its folder and `module.prop` name it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Module {
    /// The folder's name, which is the module's id.
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    /// Turned off: the system starts with the module inert.
    pub disabled: bool,
    /// Marked: the next start removes it.
    pub removing: bool,
    /// Marked as updated: the next start finishes an update.
    pub updated: bool,
}

impl Module {
    /// One folder, read where it holds a `module.prop`; none where it is not
    /// a module.
    fn read(dir: &Path) -> Result<Option<Module>> {
        let id = dir.file_name().context("a module folder has a name")?.to_string_lossy().into_owned();
        let prop = dir.join("module.prop");
        if !prop.is_file() {
            return Ok(None);
        }
        let text = fs::read_to_string(&prop).with_context(|| format!("read {}", prop.display()))?;
        let mut module = Module {
            id: id.clone(),
            name: id,
            version: String::new(),
            author: String::new(),
            description: String::new(),
            disabled: dir.join(DISABLE).exists(),
            removing: dir.join(REMOVE).exists(),
            updated: dir.join(UPDATE).exists(),
        };
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else { continue };
            let value = value.trim().to_string();
            match key.trim() {
                "name" if !value.is_empty() => module.name = value,
                "version" => module.version = value,
                "author" => module.author = value,
                "description" => module.description = value,
                _ => {}
            }
        }
        Ok(Some(module))
    }

    fn folder(&self, root: &Path) -> PathBuf {
        root.join(&self.id)
    }
}

/// Every module under `root`, by the name they show.
pub fn list(root: &Path) -> Result<Vec<Module>> {
    let mut modules = Vec::new();
    let entries = match fs::read_dir(root) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(modules),
        Err(e) => return Err(e).with_context(|| format!("read {}", root.display())),
    };
    for entry in entries {
        let entry = entry.with_context(|| format!("read {}", root.display()))?;
        if !entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            continue;
        }
        if let Some(module) = Module::read(&entry.path())? {
            modules.push(module);
        }
    }
    modules.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.id.cmp(&b.id)));
    Ok(modules)
}

/// Write or take away `marker` in the module's folder.
fn mark(root: &Path, module: &Module, marker: &str, present: bool) -> Result<()> {
    let folder = module.folder(root);
    ensure!(folder.is_dir(), "{} is not in {}", module.id, root.display());
    let path = folder.join(marker);
    if present {
        fs::write(&path, b"").with_context(|| format!("write {}", path.display()))?;
    } else if path.exists() {
        fs::remove_file(&path).with_context(|| format!("remove {}", path.display()))?;
    }
    Ok(())
}

/// Turn the module off, or back on.
pub fn set_disabled(root: &Path, module: &Module, disabled: bool) -> Result<()> {
    mark(root, module, DISABLE, disabled)
}

/// Mark the module for removal by the next start, or take the mark back.
pub fn set_removing(root: &Path, module: &Module, removing: bool) -> Result<()> {
    mark(root, module, REMOVE, removing)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        for (id, name, disable) in [("busybox", "Busybox", false), ("zygisk_lsposed", "LSPosed", true)] {
            let dir = root.path().join(id);
            fs::create_dir_all(&dir).unwrap();
            fs::write(
                dir.join("module.prop"),
                format!("id={id}\nname={name}\nversion=v1.0\nauthor=someone\ndescription=a module\n"),
            )
            .unwrap();
            if disable {
                fs::write(dir.join(DISABLE), b"").unwrap();
            }
        }
        fs::create_dir_all(root.path().join("not-a-module")).unwrap();
        root
    }

    #[test]
    fn the_modules_are_those_with_a_module_prop() {
        let root = fixture();
        let modules = list(root.path()).unwrap();
        let names: Vec<&str> = modules.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, ["Busybox", "LSPosed"]);
        assert!(!modules[0].disabled);
        assert!(modules[1].disabled);
        assert_eq!(modules[0].version, "v1.0");
        assert_eq!(modules[0].author, "someone");
    }

    #[test]
    fn turning_one_off_and_back_on_writes_and_takes_away_the_marker() {
        let root = fixture();
        let module = list(root.path()).unwrap().remove(0);
        let disable = root.path().join(&module.id).join(DISABLE);
        set_disabled(root.path(), &module, true).unwrap();
        assert!(disable.exists());
        assert!(list(root.path()).unwrap()[0].disabled);
        set_disabled(root.path(), &module, false).unwrap();
        assert!(!disable.exists());
        assert!(!list(root.path()).unwrap()[0].disabled);
    }

    #[test]
    fn removing_is_a_mark_that_can_be_taken_back() {
        let root = fixture();
        let module = list(root.path()).unwrap().remove(0);
        set_removing(root.path(), &module, true).unwrap();
        assert!(root.path().join(&module.id).join(REMOVE).exists());
        set_removing(root.path(), &module, false).unwrap();
        assert!(!root.path().join(&module.id).join(REMOVE).exists());
        assert!(root.path().join(&module.id).is_dir(), "the folder stays");
    }

    #[test]
    fn a_folder_that_is_not_there_is_refused() {
        let root = fixture();
        let mut module = list(root.path()).unwrap().remove(0);
        module.id = "gone".into();
        assert!(set_disabled(root.path(), &module, true).is_err());
    }

    #[test]
    fn an_empty_root_lists_nothing() {
        let root = tempfile::tempdir().unwrap();
        assert!(list(&root.path().join("none")).unwrap().is_empty());
    }
}
