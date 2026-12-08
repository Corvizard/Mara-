//! Moving the data folder (plan 0023). The admin page asks for a move; it happens at the
//! next start, before anything opens the folder: copy everything, check it arrived, leave
//! a pointer (`moved-to.txt`) in the old folder, then delete the old contents. Whoever
//! still names the old folder (the Windows launcher, a service, `--data OLD`) follows the
//! pointer.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The file left in a moved-out folder; it holds the new folder's path.
pub const POINTER: &str = "moved-to.txt";
const TEST_FILE: &str = ".mara-write-test";

/// The folder to use for `given`: itself, or where it moved to (one hop only).
pub fn resolve(given: &Path) -> Result<PathBuf, String> {
    let pointer = given.join(POINTER);
    let Ok(text) = fs::read_to_string(&pointer) else {
        return Ok(given.to_path_buf());
    };
    let to = PathBuf::from(text.trim());
    if !to.is_absolute() {
        return Err(format!("{} doesn't hold a full path", pointer.display()));
    }
    if to.join(POINTER).exists() {
        return Err(format!(
            "{} points to {}, which was moved again: start with --data and the current folder",
            given.display(),
            to.display()
        ));
    }
    if !to.join("users").is_dir() {
        return Err(format!(
            "the data folder was moved to {}, which isn't there now (a drive not connected?). \
             Connect it, or start with --data and the folder's place",
            to.display()
        ));
    }
    Ok(to)
}

/// Whether `target` can take the data now in `current`; returns its full path. Creates
/// `target` if missing and checks that this user can write there.
pub fn check_target(current: &Path, target: &str) -> Result<PathBuf, String> {
    let target = Path::new(target.trim());
    if !target.is_absolute() {
        return Err("give the full path of the new folder".into());
    }
    let current = current.canonicalize().map_err(|e| e.to_string())?;
    fs::create_dir_all(target).map_err(|e| format!("can't create {}: {e}", target.display()))?;
    let target = target.canonicalize().map_err(|e| e.to_string())?;
    if target.starts_with(&current) || current.starts_with(&target) {
        return Err("the new folder can't be inside the current one, or contain it".into());
    }
    let mut entries = fs::read_dir(&target).map_err(|e| e.to_string())?;
    if entries.next().is_some() {
        return Err(format!(
            "{} isn't empty: choose an empty or new folder",
            target.display()
        ));
    }
    let test = target.join(TEST_FILE);
    fs::write(&test, b"ok").map_err(|e| format!("can't write in {}: {e}", target.display()))?;
    fs::remove_file(&test).map_err(|e| e.to_string())?;
    Ok(target)
}

/// Copy `from` into `to` (empty), check every file arrived whole, point `from` at `to`,
/// then delete what `from` held. On failure the copy is removed and `from` stays as it was.
/// `progress` gets the number of files copied so far, every 1 000.
pub fn move_data(from: &Path, to: &Path, mut progress: impl FnMut(usize)) -> Result<(), String> {
    let to = check_target(from, &to.to_string_lossy())?;
    let mut copied = Vec::new();
    let result = copy_tree(from, &to, &mut copied, &mut progress);
    let result = result.and_then(|()| {
        for (path, len) in &copied {
            let got = fs::metadata(path)
                .map(|m| m.len())
                .map_err(|e| e.to_string())?;
            if got != *len {
                return Err(format!("{} arrived incomplete", path.display()));
            }
        }
        Ok(())
    });
    if let Err(e) = result {
        clear(&to);
        return Err(e);
    }
    // From here the new folder is complete: point to it first, so an interruption while
    // deleting leaves a working setup (plus leftovers).
    fs::write(from.join(POINTER), to.to_string_lossy().as_bytes()).map_err(|e| {
        clear(&to);
        format!("can't leave a pointer in {}: {e}", from.display())
    })?;
    for entry in fs::read_dir(from).map_err(|e| e.to_string())?.flatten() {
        if entry.file_name() == POINTER {
            continue;
        }
        let p = entry.path();
        let gone = if p.is_dir() {
            fs::remove_dir_all(&p)
        } else {
            fs::remove_file(&p)
        };
        if let Err(e) = gone {
            eprintln!(
                "mara-server: couldn't delete {} after the move: {e}",
                p.display()
            );
        }
    }
    Ok(())
}

fn copy_tree(
    from: &Path,
    to: &Path,
    copied: &mut Vec<(PathBuf, u64)>,
    progress: &mut impl FnMut(usize),
) -> Result<(), String> {
    for entry in fs::read_dir(from).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name();
        if name == POINTER {
            continue;
        }
        let meta = fs::symlink_metadata(entry.path()).map_err(|e| e.to_string())?;
        let dest = to.join(&name);
        if meta.is_dir() {
            fs::create_dir(&dest).map_err(|e| format!("{}: {e}", dest.display()))?;
            fs::set_permissions(&dest, meta.permissions()).map_err(|e| e.to_string())?;
            copy_tree(&entry.path(), &dest, copied, progress)?;
        } else if meta.is_file() {
            // fs::copy keeps the permission bits (owner-only files stay owner-only).
            fs::copy(entry.path(), &dest).map_err(|e| format!("{}: {e}", dest.display()))?;
            copied.push((dest, meta.len()));
            if copied.len().is_multiple_of(1000) {
                progress(copied.len());
            }
        } else {
            return Err(format!(
                "{} is a link or special file: move it by hand",
                entry.path().display()
            ));
        }
    }
    #[cfg(unix)]
    {
        let meta = fs::metadata(from).map_err(|e| e.to_string())?;
        fs::set_permissions(to, meta.permissions()).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Empty `dir`, keeping the folder itself.
fn clear(dir: &Path) {
    if let Ok(entries) = fs::read_dir(dir) {
        for e in entries.flatten() {
            let p = e.path();
            let _: io::Result<()> = if p.is_dir() {
                fs::remove_dir_all(&p)
            } else {
                fs::remove_file(&p)
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("mara-datadir-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn sample(dir: &Path) {
        fs::create_dir_all(dir.join("users")).unwrap();
        fs::create_dir_all(dir.join("notes/ann/n1")).unwrap();
        fs::write(dir.join("users/ann.json"), b"{\"salt\":\"00\"}").unwrap();
        fs::write(dir.join("notes/ann/n1/records"), vec![7u8; 5000]).unwrap();
        fs::write(dir.join("config.json"), b"{}").unwrap();
    }

    #[test]
    fn moves_everything_and_leaves_a_pointer() {
        let root = temp("move");
        let (old, new) = (root.join("old"), root.join("new"));
        sample(&old);
        move_data(&old, &new, |_| {}).unwrap();
        let new = new.canonicalize().unwrap();
        assert_eq!(
            fs::read(new.join("notes/ann/n1/records")).unwrap(),
            vec![7u8; 5000]
        );
        assert!(new.join("users/ann.json").exists());
        let left: Vec<_> = fs::read_dir(&old)
            .unwrap()
            .flatten()
            .map(|e| e.file_name())
            .collect();
        assert_eq!(
            left,
            vec![std::ffi::OsString::from(POINTER)],
            "only the pointer stays"
        );
        assert_eq!(resolve(&old).unwrap(), new);
        assert_eq!(resolve(&new).unwrap(), new, "the new folder is used as is");
    }

    #[test]
    fn refuses_bad_targets_and_keeps_the_old_folder() {
        let root = temp("refuse");
        let old = root.join("old");
        sample(&old);
        assert!(check_target(&old, "relative/path").is_err());
        assert!(check_target(&old, &old.join("inside").to_string_lossy()).is_err());
        assert!(
            check_target(&old, &root.to_string_lossy()).is_err(),
            "contains it"
        );
        let full = root.join("full");
        fs::create_dir_all(&full).unwrap();
        fs::write(full.join("x"), b"x").unwrap();
        assert!(move_data(&old, &full, |_| {}).is_err());
        assert!(old.join("notes/ann/n1/records").exists() && !old.join(POINTER).exists());
    }

    #[test]
    fn a_failed_copy_removes_the_partial_copy() {
        let root = temp("fail");
        let (old, new) = (root.join("old"), root.join("new"));
        sample(&old);
        // A link can't be moved: the copy stops part way and is cleaned up.
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("/etc/hostname", old.join("zz-link")).unwrap();
            assert!(move_data(&old, &new, |_| {}).is_err());
            assert_eq!(fs::read_dir(&new).unwrap().count(), 0);
            assert!(old.join("users/ann.json").exists());
        }
    }

    #[test]
    fn a_pointer_to_a_missing_folder_or_to_another_pointer_stops() {
        let root = temp("pointer");
        let (a, b) = (root.join("a"), root.join("b"));
        fs::create_dir_all(&a).unwrap();
        fs::write(
            a.join(POINTER),
            root.join("gone").to_string_lossy().as_bytes(),
        )
        .unwrap();
        assert!(resolve(&a).unwrap_err().contains("isn't there"));
        fs::create_dir_all(&b).unwrap();
        fs::write(b.join(POINTER), b"/somewhere").unwrap();
        fs::write(a.join(POINTER), b.to_string_lossy().as_bytes()).unwrap();
        assert!(resolve(&a).unwrap_err().contains("moved again"));
    }
}
