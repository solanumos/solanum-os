use os_core::qr;

const LIGHT: char = '█';

pub fn squares(text: &str) -> Option<Vec<Vec<bool>>> {
    let lines = qr::lines(text, true)?;
    let dark = |line: String| line.chars().step_by(2).map(|each| each != LIGHT).collect();
    Some(lines.into_iter().map(dark).collect())
}
