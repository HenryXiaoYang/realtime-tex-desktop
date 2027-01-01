// The blocks of TeX saved by name to use in any project, with the packages they need, as they are on
// disk: the content library keeps them, and the + menu of the pages offers them.
use std::path::{Path, PathBuf};
use std::{fs, io};

#[derive(serde::Serialize, serde::Deserialize, Clone)]
pub struct Block {
    pub name: String,
    pub tex: String,
    pub packages: Vec<String>,
}
pub fn library_path() -> PathBuf {
    crate::engine::app_dir().join("blocks.json")
}
pub fn read(path: &Path) -> io::Result<Vec<Block>> {
    match fs::read(path) {
        Ok(data) => Ok(serde_json::from_slice(&data)?),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(vec![]),
        Err(e) => Err(e),
    }
}
/// The user's saved blocks: name, source and packages. (A library that cannot be read is told of
/// where it is opened.)
pub fn saved_blocks() -> Vec<(String, String, Vec<String>)> {
    let blocks = read(&library_path()).unwrap_or_default();
    let parts = |b: Block| (b.name, b.tex, b.packages);
    blocks.into_iter().map(parts).collect()
}
pub fn save(path: &Path, block: Block) -> io::Result<()> {
    let mut blocks = read(path)?;
    if blocks.iter().any(|b| b.name == block.name) {
        return Err(io::Error::other("That name is already in use"));
    }
    blocks.push(block);
    blocks.sort_by_key(|b| b.name.to_lowercase());
    fs::create_dir_all(path.parent().unwrap())?;
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, serde_json::to_vec_pretty(&blocks)?)?;
    fs::rename(tmp, path)
}

#[cfg(test)]
mod tests {
    use super::{Block, read, save};
    #[test]
    fn saves_tex_and_packages_without_overwriting_a_name() {
        let path = std::env::temp_dir().join(format!("rtd-library-{}.json", std::process::id()));
        let b = Block {
            name: "Diagram".into(),
            tex: r"\draw (0,0) -- (1,1);".into(),
            packages: vec!["tikz".into()],
        };
        save(&path, b.clone()).unwrap();
        assert!(save(&path, b.clone()).is_err());
        let got = read(&path).unwrap();
        assert_eq!(got[0].tex, b.tex);
        assert_eq!(got[0].packages, b.packages);
        std::fs::remove_file(path).unwrap();
    }

    /// A library cut short (by a file sync) keeps what it has: a new block is refused.
    #[test]
    fn a_damaged_library_is_not_written_over() {
        let path = std::env::temp_dir().join(format!("rtd-damaged-{}.json", std::process::id()));
        let damaged = r#"[{"name":"Old","tex":"x","packages":[]}"#;
        std::fs::write(&path, damaged).unwrap();
        let new = Block {
            name: "New".into(),
            tex: "y".into(),
            packages: vec![],
        };
        assert!(save(&path, new).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), damaged);
        std::fs::remove_file(path).unwrap();
    }
}
