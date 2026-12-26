//! Keeps a few numbers in a small text file, so they are still there after a restart.

use anyhow::Context;
use std::path::Path;

pub fn save(path: &Path, numbers: &[f32]) -> anyhow::Result<()> {
    let words: Vec<_> = numbers.iter().map(f32::to_string).collect();
    std::fs::write(path, words.join(" "))
        .with_context(|| format!("could not write {}", path.display()))
}

/// The saved numbers, or `None` if there are none yet.
pub fn load<const N: usize>(path: &Path) -> anyhow::Result<Option<[f32; N]>> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error).context(format!("could not read {}", path.display())),
    };
    let numbers: Option<Vec<f32>> = text
        .split_whitespace()
        .map(|word| word.parse().ok().filter(|n: &f32| n.is_finite()))
        .collect();
    let numbers = numbers.and_then(|numbers| numbers.try_into().ok());
    let numbers = numbers
        .with_context(|| format!("{} is damaged: delete it to start afresh", path.display()))?;
    Ok(Some(numbers))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_numbers_come_back() {
        let path = std::env::temp_dir().join(format!("doreenos-vr-{}", std::process::id()));
        assert_eq!(load::<3>(&path).unwrap(), None);
        save(&path, &[0.02, -0.01, 1e-9]).unwrap();
        assert_eq!(load(&path).unwrap(), Some([0.02, -0.01, 1e-9]));
        assert!(load::<2>(&path).is_err());
        std::fs::remove_file(&path).unwrap();
    }
}
